// Shared helpers for the KC-7 / KC-8 live tests (T-0104). Node >= 20, no dependencies.
// Talks only to the test stack on 127.0.0.1 (compose.yml). Never prints a password or token.
import { existsSync, readFileSync } from 'node:fs';
import { createHmac, randomBytes } from 'node:crypto';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

export const HERE = dirname(fileURLToPath(import.meta.url));
export const REPO = join(HERE, '..', '..');
export const REALMS_DIR = join(REPO, 'infra', 'keycloak', 'realms');
export const COMPOSE_FILE = join(HERE, 'compose.yml');
export const ENV_FILE = join(HERE, '.env');

export function readEnvFile(path = ENV_FILE) {
  const out = {};
  for (const line of readFileSync(path, 'utf8').split(/\r?\n/)) {
    const m = /^([A-Z0-9_]+)=(.*)$/.exec(line);
    if (m) out[m[1]] = m[2];
  }
  return out;
}

// Stack knobs (project name, host ports). Same names and defaults as compose.yml, so parallel runs (CI, reviewers)
// can pick their own: process env first, then the gitignored .env (which compose also reads via --env-file).
const fileEnv = existsSync(ENV_FILE) ? readEnvFile() : {};
export const knob = (name, dflt) => process.env[name] ?? fileEnv[name] ?? dflt;
export const STACK = {
  project: knob('KCT_PROJECT', 'datropix-kc-config-test'),
  kcPort: knob('KCT_KC_PORT', '58181'),
  mailpitPort: knob('KCT_MAILPIT_PORT', '58182'),
  receiverPort: knob('KCT_RECEIVER_PORT', '58183'),
};
export const KC = process.env.KCT_URL ?? `http://localhost:${STACK.kcPort}`;
export const MAILPIT = process.env.KCT_MAILPIT_URL ?? `http://localhost:${STACK.mailpitPort}`;
export const TENANT = 'datropix';
export const PLATFORM = 'datropix-platform';

// The per-environment values the stack substitutes into the realm files (compose.yml keycloak.environment).
export const TEST_ENV = {
  DATROPIX_API_REDIRECT_URI: 'http://localhost:5173/auth/callback',
  DATROPIX_WEB_ORIGIN: 'http://localhost:5173',
  DATROPIX_BACKCHANNEL_LOGOUT_URL: `http://host.docker.internal:${STACK.receiverPort}/v1/auth/backchannel-logout`,
  DATROPIX_PLATFORM_REDIRECT_URI: 'http://localhost:5174/platform/auth/callback',
  DATROPIX_PLATFORM_WEB_ORIGIN: 'http://localhost:5174',
  DATROPIX_SMTP_HOST: 'mailpit',
  DATROPIX_SMTP_PORT: '1025',
  DATROPIX_SMTP_FROM: 'no-reply@kct.datropix.invalid',
  // Mail transport security is per environment: the test sink speaks plain SMTP; staging/production MUST set
  // STARTTLS (or SSL) and AUTH to "true" (README "Per-environment values").
  DATROPIX_SMTP_SSL: 'false',
  DATROPIX_SMTP_STARTTLS: 'false',
  DATROPIX_SMTP_AUTH: 'false',
};

// compose.yml text with every `${NAME:-default}` replaced the way compose would (knob value, else the default).
export function composeText(path = COMPOSE_FILE) {
  return readFileSync(path, 'utf8').replace(/\$\{([A-Z0-9_]+):-([^}]*)\}/g, (all, k, d) => knob(k, d));
}

export function loadRealmFile(name) {
  return JSON.parse(readFileSync(join(REALMS_DIR, `${name}-realm.json`), 'utf8'));
}

// Same substitution Keycloak applies at import: ${VAR} -> value (only the documented per-environment names).
export function resolvePlaceholders(value, env = TEST_ENV) {
  if (typeof value === 'string') {
    return value.replace(/\$\{([A-Z0-9_]+)\}/g, (all, k) => (k in env ? env[k] : all));
  }
  if (Array.isArray(value)) return value.map((v) => resolvePlaceholders(v, env));
  if (value && typeof value === 'object') {
    return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, resolvePlaceholders(v, env)]));
  }
  return value;
}

let adminToken;
let adminTokenAt = 0;
export async function admin() {
  if (adminToken && Date.now() - adminTokenAt < 30_000) return adminToken;
  const { KCT_ADMIN_PASSWORD } = readEnvFile();
  const res = await fetch(`${KC}/realms/master/protocol/openid-connect/token`, {
    method: 'POST',
    headers: { 'content-type': 'application/x-www-form-urlencoded' },
    body: new URLSearchParams({
      grant_type: 'password',
      client_id: 'admin-cli',
      username: 'kct-admin',
      password: KCT_ADMIN_PASSWORD,
    }),
  });
  if (!res.ok) throw new Error(`master admin token: HTTP ${res.status}`);
  adminToken = (await res.json()).access_token;
  adminTokenAt = Date.now();
  return adminToken;
}

export async function api(method, path, body, { token, raw = false } = {}) {
  const t = token ?? (await admin());
  const res = await fetch(`${KC}/admin${path}`, {
    method,
    headers: {
      authorization: `Bearer ${t}`,
      ...(body !== undefined ? { 'content-type': 'application/json' } : {}),
    },
    body: body !== undefined ? JSON.stringify(body) : undefined,
  });
  if (raw) return res;
  const text = await res.text();
  if (!res.ok) throw new Error(`${method} ${path}: HTTP ${res.status} ${text.slice(0, 200)}`);
  return text ? JSON.parse(text) : null;
}

export const strongPassword = () => `Kct-${randomBytes(12).toString('base64url')}-9a`;

// Create a synthetic user (e-mail on a reserved .invalid domain) with a password; returns { id, username, password }.
// Keycloak's blacklist is a Bloom filter: it refuses about 1 in 2,200 random passwords that are not on the list (card
// T-0292). Only that refusal draws a new password; every returned password is one the filter accepts.
export async function createUser(realm, { prefix = 'kct', emailVerified = true, requiredActions = [] } = {}) {
  const username = `${prefix}-${randomBytes(4).toString('hex')}`;
  for (let draw = 1; ; draw += 1) {
    const password = strongPassword();
    const res = await api('POST', `/realms/${realm}/users`, {
      username,
      email: `${username}@kct.datropix.invalid`,
      firstName: 'Test',
      lastName: 'User',
      enabled: true,
      emailVerified,
      requiredActions,
      credentials: [{ type: 'password', value: password, temporary: false }],
    }, { raw: true });
    if (res.status === 201) return { id: res.headers.get('location').split('/').pop(), username, password };
    const text = await res.text();
    if (draw === 5 || res.status !== 400 || !text.includes('invalidPasswordBlacklistedMessage')) {
      throw new Error(`create user: HTTP ${res.status} ${text.slice(0, 200)}`);
    }
  }
}

// ---- Minimal browser: cookie jar + form parsing, enough to drive Keycloak's login pages. ----
export class Browser {
  constructor() { this.cookies = new Map(); }
  cookieHeader() { return [...this.cookies].map(([k, v]) => `${k}=${v}`).join('; '); }
  store(res) {
    for (const c of res.headers.getSetCookie?.() ?? []) {
      const [pair] = c.split(';');
      const i = pair.indexOf('=');
      const name = pair.slice(0, i).trim();
      const value = pair.slice(i + 1).trim();
      if (/max-age=0/i.test(c) || value === '') this.cookies.delete(name); else this.cookies.set(name, value);
    }
  }
  async req(url, { method = 'GET', form, headers = {} } = {}) {
    const res = await fetch(url, {
      method,
      redirect: 'manual',
      headers: {
        cookie: this.cookieHeader(),
        ...(form ? { 'content-type': 'application/x-www-form-urlencoded' } : {}),
        ...headers,
      },
      body: form ? new URLSearchParams(form) : undefined,
    });
    this.store(res);
    const body = await res.text();
    return { status: res.status, location: res.headers.get('location'), headers: res.headers, body };
  }
  // Follow redirects that stay on Keycloak; stop at the first redirect to the client (returns it).
  // `stopAt`: a redirect URI that is itself on the Keycloak host (account console) also ends the walk.
  async go(url, opts = {}) {
    const { stopAt, ...reqOpts } = opts;
    const follow = (loc) => loc?.startsWith(KC) && !(stopAt && loc.startsWith(stopAt));
    let r = await this.req(url, reqOpts);
    for (let i = 0; i < 10 && r.status >= 300 && r.status < 400 && follow(r.location); i++) {
      r = await this.req(r.location);
    }
    return r;
  }
}

export function formAction(html) {
  const m = /<form[^>]*\saction="([^"]+)"/i.exec(html);
  return m ? m[1].replace(/&amp;/g, '&') : null;
}

export function pageKind(html) {
  if (/name="otp"|id="otp"/.test(html)) return 'otp';
  if (/name="password-new"/.test(html)) return 'update-password';
  if (/name="totpSecret"|id="totp"|name="totp"/.test(html)) return 'configure-totp';
  if (/name="password"/.test(html) && /name="username"/.test(html)) return 'login';
  if (/name="password"/.test(html)) return 'password';
  if (/name="username"/.test(html)) return 'username';
  return 'other';
}

export function errorText(html) {
  const m = /id="input-error[^"]*"[^>]*>([\s\S]*?)<\/span>/i.exec(html)
    ?? /class="[^"]*(?:pf-m-danger|alert-error|kc-feedback-text)[^"]*"[^>]*>([\s\S]*?)<\//i.exec(html);
  return m ? m[1].replace(/<[^>]+>/g, '').replace(/\s+/g, ' ').trim() : '';
}

// Every <input> of the first form: name -> value (hidden inputs keep their value; checkboxes -> 'on').
export function formFields(html) {
  const out = {};
  const form = /<form[\s\S]*?<\/form>/i.exec(html)?.[0] ?? html;
  for (const [tag] of form.matchAll(/<input\b[^>]*>/gi)) {
    const name = /\sname="([^"]+)"/.exec(tag)?.[1];
    if (!name) continue;
    const type = /\stype="([^"]+)"/.exec(tag)?.[1] ?? 'text';
    const value = (/\svalue="([^"]*)"/.exec(tag)?.[1] ?? '').replace(/&amp;/g, '&').replace(/&quot;/g, '"');
    if (type === 'checkbox') out[name] = 'on'; else if (type !== 'submit') out[name] = value;
  }
  return out;
}

// RFC 6238 TOTP (HmacSHA1, 6 digits, 30 s). Keycloak's key = the raw `totpSecret` string as UTF-8 bytes.
export function totp(rawSecret, at = Date.now(), step = 30) {
  const bytes = Buffer.from(rawSecret, 'utf8');
  const counter = Buffer.alloc(8);
  counter.writeBigUInt64BE(BigInt(Math.floor(at / 1000 / step)));
  const h = createHmac('sha1', bytes).update(counter).digest();
  const o = h[h.length - 1] & 0xf;
  const code = ((h.readUInt32BE(o) & 0x7fffffff) % 1_000_000).toString().padStart(6, '0');
  return code;
}

export function authUrl(realm, clientId, redirectUri, extra = {}) {
  const p = new URLSearchParams({
    client_id: clientId,
    redirect_uri: redirectUri,
    response_type: 'code',
    scope: 'openid',
    state: randomBytes(8).toString('hex'),
    nonce: randomBytes(8).toString('hex'),
    code_challenge: 'E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM',
    code_challenge_method: 'S256',
    ...extra,
  });
  return `${KC}/realms/${realm}/protocol/openid-connect/auth?${p}`;
}

export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// Wait until at least `minLeftMs` of the current 30 s TOTP window remain (start of a window, + 1 s clock slack).
export async function freshTotpWindow(minLeftMs = 20_000, step = 30_000) {
  const left = step - (Date.now() % step);
  if (left < minLeftMs) await sleep(left + 1_000);
}
