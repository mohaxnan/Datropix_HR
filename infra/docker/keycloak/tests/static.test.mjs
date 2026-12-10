// Static checks for the local Keycloak spike (T-0102, ADR-0017). No Docker needed.
//   node --test infra/docker/keycloak/tests/static.test.mjs
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const dir = join(dirname(fileURLToPath(import.meta.url)), '..');
const realm = JSON.parse(readFileSync(join(dir, 'realm', 'datropix-demo-realm.json'), 'utf8'));
const compose = readFileSync(join(dir, 'docker-compose.yml'), 'utf8');
const lines = compose.split('\n').filter((l) => !l.trim().startsWith('#'));

test('password policy: >= 12, <= 64 chars (<= 256 bytes UTF-8), not username/e-mail', () => {
  const p = realm.passwordPolicy;
  assert.match(p, /\blength\(12\)/);
  const max = Number(/maxLength\((\d+)\)/.exec(p)?.[1]);
  assert.ok(max >= 12 && max * 4 <= 256, `maxLength ${max}`);
  assert.match(p, /\bnotUsername\b/);
  assert.match(p, /\bnotEmail\b/);
});

test('brute force: 5 failures -> 15 min temporary lockout, never permanent', () => {
  assert.equal(realm.bruteForceProtected, true);
  assert.equal(realm.permanentLockout, false);
  assert.equal(realm.failureFactor, 5);
  assert.equal(realm.waitIncrementSeconds, 900);
  assert.equal(realm.maxFailureWaitSeconds, 900);
});

test('TOTP: RFC 6238, 30 s, look-around 1, used code refused; tenant admin must enrol', () => {
  assert.equal(realm.otpPolicyType, 'totp');
  assert.equal(realm.otpPolicyPeriod, 30);
  assert.equal(realm.otpPolicyLookAheadWindow, 1);
  assert.equal(realm.otpPolicyCodeReusable, false);
  const admin = realm.users.find((u) => u.username === 'tenant.admin');
  assert.deepEqual(admin.requiredActions, ['CONFIGURE_TOTP']);
});

test('Arabic default + English, RTL display name', () => {
  assert.equal(realm.internationalizationEnabled, true);
  assert.equal(realm.defaultLocale, 'ar');
  assert.deepEqual([...realm.supportedLocales].sort(), ['ar', 'en']);
  assert.match(realm.displayNameHtml, /dir="rtl"/);
});

test('events on, admin events without representations (no personal data copy)', () => {
  assert.equal(realm.eventsEnabled, true);
  assert.equal(realm.adminEventsEnabled, true);
  assert.equal(realm.adminEventsDetailsEnabled, false);
});

test('synthetic users only, no literal password in the realm', () => {
  for (const u of realm.users) {
    assert.match(u.email, /@demo\.datropix\.invalid$/);
    for (const c of u.credentials ?? []) {
      assert.match(c.value, /^\$\{KC_[A-Z_]+\}$/, `${u.username} credential must be an env placeholder`);
    }
  }
  assert.equal(realm.registrationAllowed, false);
});

test('images pinned by digest; Keycloak >= 26.8.2', () => {
  const images = lines.filter((l) => /^\s*image:/.test(l));
  assert.equal(images.length, 2);
  for (const l of images) assert.match(l, /:[\w.-]+@sha256:[0-9a-f]{64}\s*$/, l);
  const kc = images.find((l) => l.includes('keycloak'));
  const [maj, min, pat] = /keycloak:(\d+)\.(\d+)\.(\d+)@/.exec(kc).slice(1).map(Number);
  assert.ok(maj > 26 || (maj === 26 && (min > 8 || (min === 8 && pat >= 2))), kc);
});

test('only loopback ports; Postgres not published; DB network internal', () => {
  const ports = lines.filter((l) => /^\s*-\s*"[^"]*:\d+"\s*$/.test(l) && !l.includes('/'));
  assert.deepEqual(ports.map((l) => l.trim()), ['- "127.0.0.1:58080:8080"']);
  const pg = compose.split(/\n  keycloak:\n/)[0];
  assert.doesNotMatch(pg, /\n\s+ports:/);
  assert.match(compose, /kc-db:\n\s+internal: true/);
});

test('no default password: every *PASSWORD comes from .env with :? (fail if missing)', () => {
  const pw = lines.filter((l) => /PASSWORD:/.test(l));
  assert.ok(pw.length >= 5);
  for (const l of pw) assert.match(l, /\$\{KC_[A-Z_]+:\?[^}]*\}/, l);
});

test('.env is gitignored, .env.example is tracked and has no values', () => {
  const ignored = execFileSync('git', ['-C', dir, 'check-ignore', '-q', join(dir, '.env')], { stdio: 'pipe' });
  assert.ok(ignored !== undefined); // throws (exit 1) if not ignored
  const ex = readFileSync(join(dir, '.env.example'), 'utf8');
  for (const l of ex.split('\n')) {
    if (/PASSWORD=/.test(l)) assert.match(l, /PASSWORD=$/, l);
  }
});
