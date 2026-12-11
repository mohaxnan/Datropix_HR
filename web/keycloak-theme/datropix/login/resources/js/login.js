// Datropix login theme behaviour (T-0095, ADR-0017 R8). Loaded as an external module from template.ftl: the theme has
// NO inline script and no on*= attributes, so the page works under CSP `script-src 'self'`. Every feature is a
// progressive enhancement: without JavaScript the forms still post and the recovery codes stay selectable.
// Strings come from data-* attributes rendered by the templates (already HTML-escaped there); this file only ever
// writes them with textContent, never innerHTML.

/** Resolved against this module's URL, i.e. /resources/<version>/login/datropix/js/ (served from the parent theme). */
const AUTH_CHECKER = './authChecker.js';

/**
 * Keycloak's own session checks (the base template starts them from an inline script; we start them here).
 * authChecker.js is Keycloak's file from the parent `base` theme (theme resources resolve through the parent).
 */
function startKeycloakSessionChecks(body) {
  const ssoUrl = body.dataset.ssoUrl;
  const hash = body.dataset.authSessionHash;
  if (!ssoUrl && !hash) return;
  import(/* @vite-ignore */ AUTH_CHECKER)
    .then(({ checkAuthSession, startSessionPolling }) => {
      if (ssoUrl) startSessionPolling(ssoUrl);
      if (hash) checkAuthSession(hash);
    })
    .catch(() => {
      // Not fatal: without it a login finished in another tab is only noticed on the next submit.
    });
}

/**
 * After a form POST Keycloak injects an inline `<SCRIPT>history.replaceState(...)</SCRIPT>` that removes the one-time
 * `session_code` from the address bar (so a reload does not re-use it). Our CSP blocks that inline script (by design),
 * so we do the same thing here: same URL, minus `session_code`.
 */
export function urlWithoutSessionCode(href) {
  const url = new URL(href);
  if (!url.searchParams.has('session_code')) return null;
  url.searchParams.delete('session_code');
  return url.toString();
}

function dropSessionCodeFromAddressBar() {
  const clean = urlWithoutSessionCode(window.location.href);
  if (clean && typeof window.history.replaceState === 'function') window.history.replaceState({}, '', clean);
}

/** Show/hide password buttons: hidden in the HTML, revealed here so they never appear without JS. */
function setUpPasswordToggles(root) {
  for (const button of root.querySelectorAll('[data-dtx-password-toggle]')) {
    const input = root.getElementById(button.dataset.dtxPasswordToggle);
    if (!input) continue;
    button.hidden = false;
    button.addEventListener('click', () => {
      const show = input.type === 'password';
      input.type = show ? 'text' : 'password';
      button.setAttribute('aria-pressed', String(show));
      button.setAttribute('aria-label', show ? button.dataset.labelHide : button.dataset.labelShow);
    });
  }
}

/**
 * Submit once: the first submit marks the clicked button busy; a second submit (double click / Enter) is dropped.
 * The button is NOT disabled — a disabled submitter drops its name/value (e.g. `cancel-aia`) from the post.
 */
function setUpSubmitOnce(root) {
  for (const form of root.forms) {
    form.addEventListener('submit', (event) => {
      if (form.dataset.dtxSubmitted === 'true') {
        event.preventDefault();
        return;
      }
      form.dataset.dtxSubmitted = 'true';
      const button = event.submitter;
      if (button instanceof HTMLButtonElement && button.dataset.dtxBusyLabel) {
        button.setAttribute('aria-busy', 'true');
        const label = button.querySelector('.dtx-button-label');
        if (label) label.textContent = button.dataset.dtxBusyLabel;
      }
    });
  }
  // Back/forward cache: a page restored after navigation must be submittable again.
  window.addEventListener('pageshow', (event) => {
    if (!event.persisted) return;
    for (const form of root.forms) delete form.dataset.dtxSubmitted;
  });
}

/** The language menu (<details>) closes on Escape and when focus or a click leaves it. */
function setUpLanguageMenu(root) {
  const menu = root.getElementById('dtx-lang');
  if (!menu) return;
  menu.addEventListener('keydown', (event) => {
    if (event.key === 'Escape' && menu.open) {
      menu.open = false;
      menu.querySelector('summary')?.focus();
    }
  });
  root.addEventListener('click', (event) => {
    if (menu.open && !menu.contains(event.target)) menu.open = false;
  });
  menu.addEventListener('focusout', (event) => {
    if (menu.open && !menu.contains(event.relatedTarget)) menu.open = false;
  });
}

/** Text of the generated codes, one per line, exactly as shown ("1. XXXX-XXXX-XXXX"). */
export function recoveryCodesText(list) {
  return Array.from(list.querySelectorAll('li'), (item) => item.textContent.replace(/\s+/g, ' ').trim()).join('\n');
}

/** Body of the downloaded .txt file. */
export function recoveryCodesFile(box, list, now = new Date()) {
  const { fileHeader, fileDescription, fileDate } = box.dataset;
  const date = new Intl.DateTimeFormat(document.documentElement.lang || undefined, {
    dateStyle: 'long',
    timeStyle: 'short',
  }).format(now);
  return `${fileHeader}\n\n${recoveryCodesText(list)}\n\n${fileDescription}\n\n${fileDate} ${date}\n`;
}

async function copyText(text) {
  if (navigator.clipboard?.writeText) {
    await navigator.clipboard.writeText(text);
    return;
  }
  throw new Error('clipboard unavailable');
}

/** Recovery codes: copy / download / print (the base theme does this in an inline script). */
function setUpRecoveryCodes(root) {
  const box = root.getElementById('dtx-recovery-codes');
  const list = root.getElementById('kc-recovery-codes-list');
  if (!box || !list) return;
  const status = root.getElementById('dtx-codes-status');
  const say = (text) => {
    if (!status) return;
    status.textContent = '';
    // Re-set on the next frame so screen readers announce the same text twice in a row.
    requestAnimationFrame(() => {
      status.textContent = text;
    });
  };

  for (const element of box.querySelectorAll('[data-dtx-requires-js]')) element.hidden = false;

  root.getElementById('copyRecoveryCodes')?.addEventListener('click', async () => {
    try {
      await copyText(recoveryCodesText(list));
      say(box.dataset.copied);
    } catch {
      const range = document.createRange();
      range.selectNodeContents(list);
      const selection = window.getSelection();
      selection?.removeAllRanges();
      selection?.addRange(range);
      say(box.dataset.copyFailed);
    }
  });

  root.getElementById('downloadRecoveryCodes')?.addEventListener('click', () => {
    const blob = new Blob([recoveryCodesFile(box, list)], { type: 'text/plain;charset=utf-8' });
    const url = URL.createObjectURL(blob);
    const link = document.createElement('a');
    link.href = url;
    link.download = box.dataset.fileName || 'recovery-codes.txt';
    link.hidden = true;
    document.body.append(link);
    link.click();
    link.remove();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
    say(box.dataset.downloaded);
  });

  // Print uses the page itself with the print stylesheet (login.css @media print), no document.write.
  root.getElementById('printRecoveryCodes')?.addEventListener('click', () => window.print());
}

/** Front-channel logout: continue once every logout frame has loaded (the link works without JS). */
function setUpFrontChannelLogout(root) {
  const link = root.querySelector('[data-dtx-redirect-when-loaded]');
  if (!link) return;
  const go = () => window.location.replace(link.href);
  if (document.readyState === 'complete') go();
  else window.addEventListener('load', go, { once: true });
}

export function init(root = document) {
  dropSessionCodeFromAddressBar();
  startKeycloakSessionChecks(root.body);
  setUpPasswordToggles(root);
  setUpSubmitOnce(root);
  setUpLanguageMenu(root);
  setUpRecoveryCodes(root);
  setUpFrontChannelLogout(root);
}

if (typeof document !== 'undefined' && document.body?.classList.contains('dtx-body')) {
  init(document);
}
