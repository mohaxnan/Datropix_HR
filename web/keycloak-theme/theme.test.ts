// Datropix Keycloak login theme guards (T-0095, ADR-0017 R8). Offline: reads the theme files as text.
// Live rendering is checked against the dev stack (screenshots in the PR); these tests keep the security rules true
// on every later change: no inline script / handler / style, strict CSP meta, only kcSanitize'd HTML, ar/en parity,
// generated files in sync with the design tokens and fonts.
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { dirname, join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
// @ts-expect-error -- plain JS build script without type declarations
import { driftedThemeFiles } from '../scripts/build-keycloak-theme.js';

const themeDir = join(dirname(fileURLToPath(import.meta.url)), 'datropix');
const loginDir = join(themeDir, 'login');
const repoRoot = join(themeDir, '..', '..', '..');

function walk(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    return statSync(path).isDirectory() ? walk(path) : [path];
  });
}

const read = (path: string) => readFileSync(path, 'utf8');
const ftlFiles = readdirSync(loginDir).filter((name) => name.endsWith('.ftl'));
const ftl = Object.fromEntries(ftlFiles.map((name) => [name, read(join(loginDir, name))]));
/** Template text without FreeMarker comments (comments may describe the forbidden patterns). */
const code = (name: string) => ftl[name].replace(/<#--[\s\S]*?-->/g, '');

function parseProperties(text: string): Map<string, string> {
  const map = new Map<string, string>();
  for (const line of text.split(/\r?\n/)) {
    if (!line.trim() || line.trimStart().startsWith('#')) continue;
    const at = line.indexOf('=');
    if (at < 0) throw new Error(`not a key=value line: ${line}`);
    const key = line.slice(0, at).trim();
    if (map.has(key)) throw new Error(`duplicate key ${key}`);
    map.set(key, line.slice(at + 1));
  }
  return map;
}

const messages = {
  ar: parseProperties(read(join(loginDir, 'messages', 'messages_ar.properties'))),
  en: parseProperties(read(join(loginDir, 'messages', 'messages_en.properties'))),
};

describe('templates: no inline script, no inline style (CSP script-src/style-src self)', () => {
  it.each(ftlFiles)('%s has no inline <script>, on*= handler, style= attribute or javascript: URL', (name) => {
    const text = code(name);
    for (const tag of text.match(/<script\b[^>]*>/gi) ?? []) {
      expect(tag, `${name}: inline script`).toMatch(/\ssrc="/);
    }
    expect(text, `${name}: <style>`).not.toMatch(/<style\b/i);
    expect(text, `${name}: event handler`).not.toMatch(/\son[a-z]+\s*=/i);
    expect(text, `${name}: style attribute`).not.toMatch(/\sstyle\s*=/i);
    expect(text, `${name}: javascript: URL`).not.toMatch(/javascript:/i);
  });

  it.each(ftlFiles)('%s only bypasses escaping for kcSanitize(...) output', (name) => {
    const text = code(name);
    const noEsc = text.match(/\$\{[^}]*\?no_esc\}/g) ?? [];
    for (const use of noEsc) expect(use, `${name}: ${use}`).toMatch(/^\$\{kcSanitize\(/);
  });

  it('never renders the realm displayNameHtml (HTML from config)', () => {
    for (const name of ftlFiles) expect(code(name), name).not.toContain('displayNameHtml');
  });

  it('the layout loads exactly one script, from the theme resources, as a module', () => {
    const scripts = code('template.ftl').match(/<script\b[^>]*>/g) ?? [];
    expect(scripts).toEqual(['<script type="module" src="${url.resourcesPath}/js/login.js">']);
  });

  it('the layout sets a strict CSP meta: no unsafe-inline / unsafe-eval, self-only scripts and styles', () => {
    const meta = code('template.ftl').match(/<meta http-equiv="Content-Security-Policy" content="([^"]+)">/);
    expect(meta).not.toBeNull();
    const policy = meta![1];
    expect(policy).toContain("default-src 'none'");
    expect(policy).toContain("script-src 'self'");
    expect(policy).toContain("style-src 'self'");
    expect(policy).toContain("img-src 'self' data:");
    expect(policy).toContain("object-src 'none'");
    expect(policy).toContain("base-uri 'none'");
    expect(policy).not.toMatch(/unsafe-|\*|https?:/);
  });
});

/**
 * Keycloak 26.8.2 `base` login templates that contain inline script, on*= handlers or style= attributes
 * (from the keycloak-themes-26.8.2 jar). Each must be overridden here, or be unreachable with our realm config
 * (feature off) — then it is listed with the reason. Re-check this list on every Keycloak upgrade.
 */
const BASE_PAGES_WITH_INLINE_CODE: Record<string, string> = {
  'template.ftl': 'override',
  'login.ftl': 'override',
  'login-password.ftl': 'override',
  'login-username.ftl': 'override',
  'login-otp.ftl': 'override',
  'login-update-password.ftl': 'override',
  'login-recovery-authn-code-config.ftl': 'override',
  'login-recovery-authn-code-input.ftl': 'override',
  'logout-confirm.ftl': 'override',
  'frontchannel-logout.ftl': 'override',
  'register.ftl': 'unreachable: registrationAllowed=false in every realm',
  'saml-post-form.ftl': 'unreachable: no SAML clients (ADR-0017: OIDC only)',
  'passkeys.ftl': 'unreachable: passkeys / WebAuthn required actions disabled',
  'login-passkeys-conditional-authenticate.ftl': 'unreachable: passkeys disabled',
  'webauthn-authenticate.ftl': 'unreachable: WebAuthn not in any flow',
  'webauthn-register.ftl': 'unreachable: webauthn-register required actions disabled',
  'webauthn-error.ftl': 'unreachable: WebAuthn not in any flow',
};

describe('every Keycloak base page with inline code is overridden or unreachable', () => {
  it.each(Object.entries(BASE_PAGES_WITH_INLINE_CODE))('%s: %s', (name, how) => {
    if (how === 'override') expect(ftlFiles).toContain(name);
    else expect(ftlFiles).not.toContain(name);
  });

  it('the realms keep the features off that make the listed base pages unreachable', () => {
    for (const file of [
      'infra/keycloak/realms/datropix-realm.json',
      'infra/keycloak/realms/datropix-platform-realm.json',
      'infra/docker/keycloak/realm/datropix-demo-realm.json',
    ]) {
      const realm = JSON.parse(read(join(repoRoot, file)));
      expect(realm.registrationAllowed, file).toBe(false);
      for (const action of realm.requiredActions ?? []) {
        if (String(action.alias).startsWith('webauthn')) expect(action.enabled, `${file} ${action.alias}`).toBe(false);
      }
    }
  });
});

describe('realm wiring (theme name only)', () => {
  it.each([
    'infra/keycloak/realms/datropix-realm.json',
    'infra/keycloak/realms/datropix-platform-realm.json',
    'infra/docker/keycloak/realm/datropix-demo-realm.json',
  ])('%s uses the datropix login theme, Arabic default', (file) => {
    const realm = JSON.parse(read(join(repoRoot, file)));
    expect(realm.loginTheme).toBe('datropix');
    expect(realm.defaultLocale).toBe('ar');
  });

  it('the dev stack mounts the theme read-only', () => {
    const compose = read(join(repoRoot, 'infra/docker/keycloak/docker-compose.yml'));
    expect(compose).toContain('../../../web/keycloak-theme/datropix:/opt/keycloak/themes/datropix:ro');
  });

  it('theme.properties: parent base, Arabic and English', () => {
    const props = parseProperties(read(join(loginDir, 'theme.properties')));
    expect(props.get('parent')).toBe('base');
    expect(props.get('locales')).toBe('ar,en');
  });
});

describe('messages (ar default + en)', () => {
  it('Arabic and English define the same keys', () => {
    expect([...messages.ar.keys()].sort()).toEqual([...messages.en.keys()].sort());
  });

  it('no empty values; same {n} parameters in both languages', () => {
    for (const [key, ar] of messages.ar) {
      const en = messages.en.get(key)!;
      expect(ar.trim(), key).not.toBe('');
      expect(en.trim(), key).not.toBe('');
      const params = (s: string) => (s.match(/\{\d+\}/g) ?? []).sort();
      expect(params(ar), key).toEqual(params(en));
    }
  });

  it('no lone apostrophe (MessageFormat would swallow text) and no HTML in our copy', () => {
    for (const [lang, map] of Object.entries(messages)) {
      for (const [key, value] of map) {
        expect(value.replace(/''/g, ''), `${lang} ${key}`).not.toContain("'");
        expect(value, `${lang} ${key}`).not.toMatch(/<[a-z/]/i);
      }
    }
  });

  it('every literal msg("key") in the templates is defined in both languages', () => {
    const keys = new Set<string>();
    for (const name of ftlFiles) {
      for (const match of code(name).matchAll(/msg\(\s*["']([A-Za-z0-9_.-]+)["']\s*[,)]/g)) keys.add(match[1]);
    }
    expect(keys.size).toBeGreaterThan(40);
    const missing = [...keys].filter((key) => !messages.ar.has(key) || !messages.en.has(key));
    expect(missing).toEqual([]);
  });

  it('dynamic keys used by the templates are defined (choice list, OTP type, required actions)', () => {
    const dynamic = [
      'otp-display-name',
      'otp-help-text',
      'recovery-authn-codes-display-name',
      'recovery-authn-codes-help-text',
      'loginTotp.totp',
      'loginTotp.hotp',
      'totpAppFreeOTPName',
      'totpAppGoogleName',
      'totpAppMicrosoftAuthenticatorName',
      'requiredAction.CONFIGURE_TOTP',
      'requiredAction.CONFIGURE_RECOVERY_AUTHN_CODES',
      'requiredAction.UPDATE_PASSWORD',
      'requiredAction.VERIFY_EMAIL',
    ];
    for (const key of dynamic) {
      expect(messages.ar.has(key), key).toBe(true);
      expect(messages.en.has(key), key).toBe(true);
    }
  });

  it('the lockout copy does not reveal whether the user exists or is locked (same text as a wrong password)', () => {
    for (const map of Object.values(messages)) {
      expect(map.get('accountTemporarilyDisabledMessage')).toBe(map.get('invalidUserMessage'));
    }
  });
});

describe('styles', () => {
  const cssFiles = walk(join(loginDir, 'resources', 'css'));

  it('generated tokens.css, fonts.css and font files are in sync with their sources', () => {
    expect(driftedThemeFiles()).toEqual([]);
  });

  it('hand-written CSS uses tokens only (no literal colors) and no @import / url() to another origin', () => {
    const login = read(join(loginDir, 'resources', 'css', 'login.css'));
    expect(login).not.toMatch(/#[0-9a-f]{3,8}\b/i);
    expect(login).not.toMatch(/\brgba?\(|\bhsla?\(/);
    for (const file of cssFiles) {
      const text = read(file);
      expect(text, relative(loginDir, file)).not.toMatch(/@import|url\(\s*['"]?(https?:)?\/\//);
    }
  });
});

describe('login.js behaviour', () => {
  let mod: { urlWithoutSessionCode: (href: string) => string | null; init: (root?: Document) => void; recoveryCodesText: (list: Element) => string; recoveryCodesFile: (box: HTMLElement, list: Element, now?: Date) => string };

  beforeAll(async () => {
    // @ts-expect-error -- plain JS theme module
    mod = await import('./datropix/login/resources/js/login.js');
  });

  afterEach(() => {
    document.body.innerHTML = '';
    vi.restoreAllMocks();
  });

  it('password toggle is hidden without JS and switches type + label + pressed state', () => {
    document.body.innerHTML = `
      <div class="dtx-input-group"><input id="password" type="password">
      <button type="button" data-dtx-password-toggle="password" hidden aria-label="Show" aria-pressed="false"
        data-label-show="Show" data-label-hide="Hide"></button></div>`;
    mod.init(document);
    const button = document.querySelector('button')!;
    const input = document.querySelector('input')!;
    expect(button.hidden).toBe(false);
    button.click();
    expect(input.type).toBe('text');
    expect(button.getAttribute('aria-pressed')).toBe('true');
    expect(button.getAttribute('aria-label')).toBe('Hide');
    button.click();
    expect(input.type).toBe('password');
    expect(button.getAttribute('aria-label')).toBe('Show');
  });

  it('submit once: marks the submitter busy (not disabled) and drops a second submit', () => {
    document.body.innerHTML = `
      <form><button type="submit" name="cancel-aia" value="true" data-dtx-busy-label="Checking">
      <span class="dtx-button-label">Go</span></button></form>`;
    mod.init(document);
    const form = document.querySelector('form')!;
    const button = document.querySelector('button')!;
    const first = new SubmitEvent('submit', { cancelable: true, submitter: button });
    form.dispatchEvent(first);
    expect(first.defaultPrevented).toBe(false);
    expect(button.disabled).toBe(false);
    expect(button.getAttribute('aria-busy')).toBe('true');
    expect(button.textContent?.trim()).toBe('Checking');
    const second = new SubmitEvent('submit', { cancelable: true, submitter: button });
    form.dispatchEvent(second);
    expect(second.defaultPrevented).toBe(true);
  });

  it('recovery codes: text and download file contain every code once, in order', () => {
    document.body.innerHTML = `
      <div id="dtx-recovery-codes" data-file-header="Keep safe." data-file-description="One use each." data-file-date="Created:">
        <ol id="kc-recovery-codes-list">
          <li><span>1.</span> <span>AAAA-BBBB-CCCC</span></li>
          <li><span>2.</span> <span>DDDD-EEEE-FFFF</span></li>
        </ol>
      </div>`;
    const box = document.getElementById('dtx-recovery-codes')!;
    const list = document.getElementById('kc-recovery-codes-list')!;
    expect(mod.recoveryCodesText(list)).toBe('1. AAAA-BBBB-CCCC\n2. DDDD-EEEE-FFFF');
    const file = mod.recoveryCodesFile(box, list, new Date(Date.UTC(2026, 11, 11, 9, 0)));
    expect(file.startsWith('Keep safe.\n\n1. AAAA-BBBB-CCCC\n2. DDDD-EEEE-FFFF\n\nOne use each.\n\nCreated: ')).toBe(true);
  });

  it('recovery codes: actions appear only with JS; copy writes the codes and announces it', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    vi.stubGlobal('navigator', { ...navigator, clipboard: { writeText } });
    vi.stubGlobal('requestAnimationFrame', (cb: FrameRequestCallback) => {
      cb(0);
      return 0;
    });
    document.body.innerHTML = `
      <div id="dtx-recovery-codes" data-copied="Copied.">
        <ol id="kc-recovery-codes-list"><li><span>1.</span> <span>AAAA-BBBB-CCCC</span></li></ol>
        <div data-dtx-requires-js hidden><button type="button" id="copyRecoveryCodes">Copy</button></div>
        <p id="dtx-codes-status" role="status"></p>
      </div>`;
    mod.init(document);
    expect((document.querySelector('[data-dtx-requires-js]') as HTMLElement).hidden).toBe(false);
    document.getElementById('copyRecoveryCodes')!.click();
    await vi.waitFor(() => expect(document.getElementById('dtx-codes-status')!.textContent).toBe('Copied.'));
    expect(writeText).toHaveBeenCalledWith('1. AAAA-BBBB-CCCC');
    vi.unstubAllGlobals();
  });

  it('removes only session_code from the address (replaces Keycloak’s CSP-blocked inline replaceState)', () => {
    const base = 'http://localhost:58195/realms/datropix/login-actions/authenticate';
    expect(mod.urlWithoutSessionCode(`${base}?session_code=abc&execution=e1&client_id=datropix-api&tab_id=t1`)).toBe(
      `${base}?execution=e1&client_id=datropix-api&tab_id=t1`,
    );
    expect(mod.urlWithoutSessionCode(`${base}?execution=e1`)).toBeNull();
  });

  it('language menu closes on Escape', () => {
    document.body.innerHTML = `<details id="dtx-lang" open><summary>AR</summary><a href="#">English</a></details>`;
    mod.init(document);
    const menu = document.getElementById('dtx-lang') as HTMLDetailsElement;
    menu.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    expect(menu.open).toBe(false);
  });

  it('never writes HTML: no innerHTML / insertAdjacentHTML / document.write / eval', () => {
    const source = read(join(loginDir, 'resources', 'js', 'login.js'))
      .replace(/\/\*[\s\S]*?\*\//g, '')
      .replace(/^\s*\/\/.*$/gm, '')
      .replace(/\s\/\/ .*$/gm, '');
    expect(source).not.toMatch(/innerHTML|outerHTML|insertAdjacentHTML|document\.write|\beval\(|new Function/);
  });
});
