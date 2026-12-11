#!/usr/bin/env node
// Browser smoke test of the running local demo (T-0115). LOCAL ONLY, synthetic users. Never prints a password.
//
//   npm ci --prefix tests/e2e && npx --prefix tests/e2e playwright install chromium     # once
//   node infra/docker/demo/smoke-login.mjs [--shots <dir>] [--playwright <path of the playwright package>]
//
// Signs in as tenant.admin through the REAL chain: web origin → api BFF (/v1/auth/login) → Keycloak realm datropix
// (Arabic login page, datropix theme) → password → MFA step-up (TOTP set-up on first run, OTP afterwards) →
// web callback → api /v1/auth/callback → session cookie → company screen with the seeded legal entities.
//
// Until the web app has its sign-in wiring (401 → /v1/auth/login, /auth/callback route — claude-web, T-0096), this
// script plays the web's part with fetch() calls made FROM the web page (same origin, same cookies, same CSRF header).
// Screens with a secret (TOTP set-up QR/secret, recovery codes) are never screenshotted.
import { mkdirSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { freshTotpWindow, readEnvFile, totp } from '../../../tests/keycloak-config/lib.mjs';

const here = import.meta.dirname;
const repo = resolve(here, '..', '..', '..');
const args = process.argv.slice(2);
const opt = (name, dflt) => (args.includes(name) ? args[args.indexOf(name) + 1] : dflt);
const env = readEnvFile(join(here, '.env'));
const knob = (name, dflt) => process.env[name] ?? env[name] ?? dflt;
const web = `http://localhost:${knob('DEMO_WEB_PORT', '5180')}`;
const kc = `http://localhost:${knob('DEMO_KC_PORT', '58280')}`;
const shots = opt('--shots', join(here, '.state', 'screens'));
const pwPath = opt('--playwright', join(repo, 'tests', 'e2e', 'node_modules', 'playwright'));
const playwright = await import(pathToFileURL(createRequire(join(pwPath, 'x')).resolve(pwPath)).href);
const chromium = playwright.chromium ?? playwright.default.chromium;

mkdirSync(shots, { recursive: true });
let n = 0;
const shot = async (page, name) => {
  n += 1;
  await page.screenshot({ path: join(shots, `${String(n).padStart(2, '0')}-${name}.jpg`), quality: 70, fullPage: true });
};
const step = (text) => console.log(`- ${text}`);

// Re-runnable: remove tenant.admin's OTP + recovery codes on the LOCAL demo realm (master admin from .env), so every
// run enrols a fresh TOTP whose secret it knows. Never run against anything but the local demo.
async function resetTenantAdminMfa() {
  const tokenResponse = await fetch(`${kc}/realms/master/protocol/openid-connect/token`, {
    method: 'POST',
    body: new URLSearchParams({ grant_type: 'password', client_id: 'admin-cli', username: 'demo-admin', password: env.DEMO_KC_ADMIN_PASSWORD }),
  });
  if (!tokenResponse.ok) throw new Error(`demo admin sign-in: HTTP ${tokenResponse.status}`);
  const auth = { authorization: `Bearer ${(await tokenResponse.json()).access_token}` };
  const admin = `${kc}/admin/realms/datropix`;
  const [user] = await (await fetch(`${admin}/users?exact=true&username=tenant.admin`, { headers: auth })).json();
  if (!user) throw new Error('tenant.admin not found: run scripts/demo-up.sh first');
  const credentials = await (await fetch(`${admin}/users/${user.id}/credentials`, { headers: auth })).json();
  for (const credential of credentials.filter((c) => c.type !== 'password')) {
    await fetch(`${admin}/users/${user.id}/credentials/${credential.id}`, { method: 'DELETE', headers: auth });
  }
}
await resetTenantAdminMfa();

const browser = await chromium.launch();
try {
  const page = await (await browser.newContext({ locale: 'ar-SA', viewport: { width: 1280, height: 860 } })).newPage();
  if (args.includes('--debug')) {
    page.on('console', (m) => console.log(`  [console.${m.type()}] ${m.text().replace(/\?[^' ]*/g, '?…').slice(0, 400)}`));
    page.on('requestfailed', (r) => console.log(`  [requestfailed] ${r.method()} ${r.url().split('?')[0]} ${r.failure()?.errorText}`));
  }

  await page.goto(`${web}/admin/company`);
  await page.waitForLoadState('networkidle');
  await shot(page, 'web-before-sign-in');
  step(`web app answers at ${web}`);

  const api = (path, body, csrf) =>
    page.evaluate(
      async ({ path, body, csrf }) => {
        const r = await fetch(path, {
          method: body ? 'POST' : 'GET',
          headers: { ...(body ? { 'content-type': 'application/json' } : {}), ...(csrf ? { 'x-csrf-token': csrf } : {}) },
          body: body ? JSON.stringify(body) : undefined,
        });
        return { status: r.status, json: await r.json().catch(() => null) };
      },
      { path, body, csrf },
    );

  let start = await api('/v1/auth/login', { purpose: 'LOGIN' });
  if (start.status !== 200) throw new Error(`/v1/auth/login: HTTP ${start.status}`);
  let csrf = start.json.csrf_token;
  await page.goto(start.json.authorize_url);
  if (!page.url().startsWith(`${kc}/realms/datropix/`)) throw new Error('not redirected to Keycloak realm datropix');
  const lang = await page.getAttribute('html', 'lang');
  const dir = await page.getAttribute('html', 'dir');
  step(`Keycloak login page: lang=${lang} dir=${dir}`);
  if (lang !== 'ar' || dir !== 'rtl') throw new Error('login page is not Arabic RTL');
  await shot(page, 'keycloak-login-ar');

  let otpSecret = null;
  let signedIn = null;
  for (let round = 0; round < 12 && !signedIn; round += 1) {
    const url = page.url();
    if (url.startsWith(`${web}/auth/callback`)) {
      const query = new URL(url).searchParams;
      if (query.get('error')) throw new Error(`Keycloak returned error=${query.get('error')}`);
      const result = await api('/v1/auth/callback', { code: query.get('code'), state: query.get('state') }, csrf);
      if (result.status !== 200) throw new Error(`/v1/auth/callback: HTTP ${result.status} ${result.json?.error?.code ?? ''}`);
      if (result.json.result === 'SIGNED_IN') {
        signedIn = result.json.session;
        break;
      }
      step('api asked for another Keycloak round (MFA step-up / fresh login)');
      csrf = result.json.csrf_token;
      await page.goto(result.json.authorize_url);
      continue;
    }
    if (await page.locator('input[name="totpSecret"]').count()) {
      otpSecret = await page.inputValue('input[name="totpSecret"]');
      await freshTotpWindow();
      await page.fill('input[name="totp"]', totp(otpSecret));
      step('TOTP set-up page (Arabic): enrolled (no screenshot: it shows the secret)');
    } else if (await page.locator('#kcRecoveryCodesConfirmationCheck').count()) {
      await page.check('#kcRecoveryCodesConfirmationCheck');
      step('recovery codes page: confirmed (no screenshot: it shows the codes)');
    } else if (await page.locator('input[name="otp"]').count()) {
      if (!otpSecret) throw new Error('OTP asked but no secret known (run demo-down + demo-up for a fresh user)');
      await freshTotpWindow();
      await page.fill('input[name="otp"]', totp(otpSecret));
      step('OTP page: code entered');
    } else if (await page.locator('input[name="password"]').count()) {
      const alert = (await page.locator('[id^="input-error"], .dtx-alert').allInnerTexts()).join(' ').trim();
      if (alert) {
        await shot(page, 'keycloak-error');
        throw new Error(`Keycloak refused the sign-in: ${alert}`);
      }
      if (await page.locator('input[name="username"]:not([readonly])').count()) {
        await page.fill('input[name="username"]', 'tenant.admin');
      }
      await page.fill('input[name="password"]', env.DEMO_TENANT_ADMIN_PASSWORD);
      step('password page: tenant.admin');
    } else if (await page.locator('input[name="username"]').count()) {
      await page.fill('input[name="username"]', 'tenant.admin');
    } else {
      await shot(page, 'unexpected-page');
      throw new Error(`unexpected page at ${url.split('?')[0]}`);
    }
    // The form's own submit (not the language menu or "try another way" buttons, not a cancel).
    await page.locator('form.dtx-form button[type="submit"]:not([name="cancel-aia"]), #kc-login').first().click();
    // Every Keycloak form posts to a new URL (login-actions/…) or redirects to the web callback: wait for the URL to
    // change (Argon2 + redirects take a few seconds on a laptop), then for the new page to load.
    for (let waited = 0; page.url() === url && waited < 60_000; waited += 250) await page.waitForTimeout(250);
    await page.waitForLoadState('load').catch(() => {});
    if (args.includes('--debug')) {
      console.log(`  after submit: ${page.url().split('?')[0]} — ${await page.title()}`);
      await shot(page, `debug-round-${round}`);
    }
  }
  if (!signedIn) throw new Error('no session after 12 rounds');
  step(`signed in: session ok (${(await api('/v1/auth/session')).status})`);

  await page.goto(`${web}/admin/company`);
  await page.locator('input[value="داتروبكس التجريبية"], :text("داتروبكس التجريبية")').first().waitFor({ timeout: 20_000 });
  await shot(page, 'company-profile');
  step('company profile tab shows the seeded company name');
  await page.getByRole('tab').nth(1).click();
  await page.getByText('داتروبكس التجريبية - الرياض').first().waitFor({ timeout: 20_000 });
  await page.getByText('داتروبكس التجريبية - جدة').first().waitFor({ timeout: 20_000 });
  await shot(page, 'company-legal-entities');
  step('legal entities tab shows both seeded legal entities');
  for (const path of ['/admin/settings', '/admin/audit']) {
    await page.goto(`${web}${path}`);
    await page.waitForLoadState('networkidle');
    await shot(page, path.slice(1).replace('/', '-'));
  }
  step('settings + audit screens rendered');
  console.log(`PASS — screenshots in ${shots}`);
} finally {
  await browser.close();
}
