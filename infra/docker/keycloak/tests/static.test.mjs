// Static checks for the local Keycloak dev stack (T-0102 spike, T-0103; ADR-0017). No Docker needed.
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

test('D4.2: e-mail editable by admin only, verification on, no self-service account changes', () => {
  assert.equal(realm.verifyEmail, true);
  assert.equal(realm.editUsernameAllowed, false);
  assert.equal(realm.duplicateEmailsAllowed, false);
  assert.equal(realm.resetPasswordAllowed, false);
  const ups = realm.components?.['org.keycloak.userprofile.UserProfileProvider'];
  assert.equal(ups?.length, 1, 'exactly one user-profile component');
  const cfg = JSON.parse(ups[0].config['kc.user.profile.config'][0]);
  const attr = (n) => cfg.attributes.find((a) => a.name === n);
  assert.deepEqual(attr('email').permissions.edit, ['admin']);
  assert.deepEqual(attr('username').permissions.edit, ['admin']);
  assert.equal(cfg.unmanagedAttributePolicy, undefined, 'unmanaged attributes stay disabled');
  // No UPDATE_EMAIL required action is configured (it stays off; feature not enabled).
  assert.ok(!(realm.requiredActions ?? []).some((a) => a.alias === 'UPDATE_EMAIL' && a.enabled));
  for (const u of realm.users) assert.equal(u.emailVerified, true, `${u.username} seeded as verified (no SMTP)`);
});

test('compose: impersonation disabled, fixed hostname', () => {
  assert.match(compose, /\n\s+KC_FEATURES_DISABLED: [^\n]*\bimpersonation\b/);
  assert.match(compose, /\n\s+KC_HOSTNAME: http:\/\/localhost:\$\{KC_DEV_PORT:-58080\}\s*\n/);
  assert.doesNotMatch(compose, /KC_FEATURES:[^\n]*update-email/);
});

test('images pinned by digest; Keycloak >= 26.8.2', () => {
  const images = lines.filter((l) => /^\s*image:/.test(l));
  assert.equal(images.length, 3);
  for (const l of images) assert.match(l, /:[\w.-]+@sha256:[0-9a-f]{64}\s*$/, l);
  const kc = images.find((l) => l.includes('keycloak'));
  const [maj, min, pat] = /keycloak:(\d+)\.(\d+)\.(\d+)@/.exec(kc).slice(1).map(Number);
  assert.ok(maj > 26 || (maj === 26 && (min > 8 || (min === 8 && pat >= 2))), kc);
});

test('only loopback ports; Postgres + SMTP not published; DB and mail networks internal', () => {
  const ports = lines.filter((l) => /^\s*-\s*"[^"]*:\d+"\s*$/.test(l) && !l.includes('/'));
  assert.deepEqual(ports.map((l) => l.trim()), [
    '- "127.0.0.1:${KC_DEV_MAIL_PORT:-58025}:8025"',
    '- "127.0.0.1:${KC_DEV_PORT:-58080}:8080"',
  ]);
  const pg = compose.split(/\n  mail:\n/)[0];
  assert.doesNotMatch(pg, /\n\s+ports:/);
  assert.match(compose, /kc-db:\n\s+internal: true/);
  assert.match(compose, /kc-mail:\n\s+internal: true/);
  assert.doesNotMatch(compose, /:1025"/, 'SMTP port never published');
});

test('#199 note: admin-cli password grant OFF in the tenant realm; only the dev test client has it', () => {
  const byId = Object.fromEntries((realm.clients ?? []).map((c) => [c.clientId, c]));
  assert.equal(byId['admin-cli']?.directAccessGrantsEnabled, false, 'admin-cli must be declared with ROPC off');
  assert.equal(byId['admin-cli'].publicClient, true);
  const ropc = (realm.clients ?? []).filter((c) => c.directAccessGrantsEnabled !== false);
  assert.deepEqual(ropc.map((c) => c.clientId), ['datropix-dev-test']);
  const t = byId['datropix-dev-test'];
  assert.equal(t.publicClient, false, 'test client is confidential');
  assert.equal(t.secret, '${KC_DEV_TEST_CLIENT_SECRET}', 'test client secret is an env placeholder');
  assert.equal(t.standardFlowEnabled, false);
  assert.equal(t.serviceAccountsEnabled, false, 'no service account (no admin API rights)');
  assert.match(t.name, /DEV ONLY/);
});

test('#199 note: SMTP = local mail catcher only (mail:1025, sender on .invalid, never relayed)', () => {
  const m = realm.smtpServer;
  assert.equal(m.host, 'mail');
  assert.equal(m.port, '1025');
  assert.match(m.from, /@demo\.datropix\.invalid$/);
  assert.equal(m.auth, 'false');
  assert.equal(m.password, undefined, 'no SMTP password in the realm');
  const mail = lines.join('\n').split(/\n  mail:\n/)[1].split(/\n  keycloak:\n/)[0];
  assert.match(mail, /image: ghcr\.io\/axllent\/mailpit:/);
  assert.doesNotMatch(mail, /MP_SMTP_RELAY/, 'the catcher must never relay mail onward');
});

test('event retention: login + admin events kept >= 1 day (event-feed poll 60 s + replay window)', () => {
  assert.ok(realm.eventsExpiration >= 86400, `eventsExpiration ${realm.eventsExpiration}`);
  assert.ok(Number(realm.attributes?.adminEventsExpiration) >= 86400, 'adminEventsExpiration >= 1 day');
});

test('no default password: every *PASSWORD / *SECRET comes from .env with :? (fail if missing)', () => {
  const pw = lines.filter((l) => /(PASSWORD|SECRET):/.test(l));
  assert.ok(pw.length >= 6);
  for (const l of pw) assert.match(l, /\$\{KC_[A-Z_]+:\?[^}]*\}/, l);
});

test('.env is gitignored, .env.example is tracked and has no values', () => {
  const ignored = execFileSync('git', ['-C', dir, 'check-ignore', '-q', join(dir, '.env')], { stdio: 'pipe' });
  assert.ok(ignored !== undefined); // throws (exit 1) if not ignored
  const ex = readFileSync(join(dir, '.env.example'), 'utf8');
  for (const l of ex.split('\n')) {
    if (/(PASSWORD|SECRET)=/.test(l)) assert.match(l, /(PASSWORD|SECRET)=$/, l);
  }
});
