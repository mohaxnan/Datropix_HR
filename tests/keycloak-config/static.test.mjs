// Offline checks of the versioned realm config (T-0104, ADR-0017 D5/D6/D8). No Docker needed.
//   node --test tests/keycloak-config/static.test.mjs
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { loadRealmFile, REALMS_DIR, HERE, TEST_ENV } from './lib.mjs';

const tenant = loadRealmFile('datropix');
const platform = loadRealmFile('datropix-platform');
const realms = [tenant, platform];
// Keycloak built-ins: when a realm file declares one of these, it must be the disabled variant.
const BUILTIN_DISABLED = new Set(['admin-cli', 'security-admin-console', 'account-console', 'account']);

test('exactly the two realm files exist, named after their realm', () => {
  const files = readdirSync(REALMS_DIR).filter((f) => f.endsWith('.json')).sort();
  assert.deepEqual(files, ['datropix-platform-realm.json', 'datropix-realm.json']);
  assert.equal(tenant.realm, 'datropix');
  assert.equal(platform.realm, 'datropix-platform');
});

test('no secret, credential value or user password in any realm file', () => {
  for (const f of readdirSync(REALMS_DIR).filter((x) => x.endsWith('.json'))) {
    const text = readFileSync(join(REALMS_DIR, f), 'utf8');
    assert.doesNotMatch(text, /"secret"\s*:/, `${f}: client secret`);
    assert.doesNotMatch(text, /"(value|hashedSaltedValue|secretData|password)"\s*:/, `${f}: credential value`);
    assert.doesNotMatch(text, /"clientSecret"\s*:/, `${f}: IdP client secret`);
  }
  for (const r of realms) {
    for (const u of r.users ?? []) {
      assert.ok(u.serviceAccountClientId, `${r.realm}: only service-account users may be in the file (${u.username})`);
      assert.equal(u.credentials, undefined);
    }
  }
});

test('only documented per-environment placeholders are used', () => {
  for (const f of readdirSync(REALMS_DIR).filter((x) => x.endsWith('.json'))) {
    const text = readFileSync(join(REALMS_DIR, f), 'utf8');
    for (const [, name] of text.matchAll(/\$\{([A-Za-z0-9_.-]+)\}/g)) {
      // ${username}, ${client_admin-cli} ... are Keycloak message keys, not env placeholders.
      if (/^[A-Z0-9_]+$/.test(name)) assert.ok(name in TEST_ENV, `${f}: undocumented placeholder ${name}`);
    }
  }
});

test('password policy: >= 12, <= 64 chars (<= 256 bytes), not username/e-mail, history, blacklist, Argon2', () => {
  for (const r of realms) {
    const p = r.passwordPolicy;
    assert.match(p, /\blength\(12\)/);
    assert.match(p, /\bmaxLength\(64\)/); // 64 chars * 4 bytes (UTF-8 max) = 256 bytes
    assert.match(p, /\bnotUsername\b/);
    assert.match(p, /\bnotEmail\b/);
    assert.match(p, /\bpasswordHistory\(\d+\)/);
    assert.match(p, /\bpasswordBlacklist\(datropix-v1\.txt\)/);
    assert.match(p, /\bhashAlgorithm\(argon2\)/);
    assert.doesNotMatch(p, /hashIterations/, 'Argon2 parameters come from the provider defaults (asserted live)');
  }
  const list = readFileSync(join(REALMS_DIR, 'password-blacklists', 'datropix-v1.txt'), 'utf8').trim().split(/\r?\n/);
  assert.ok(list.length >= 20);
  for (const w of list) assert.equal(w, w.toLowerCase(), 'blacklist entries are lower case (Keycloak lower-cases input)');
});

test('brute force: temporary lockout 5 failures -> 15 min, never permanent', () => {
  for (const r of realms) {
    assert.equal(r.bruteForceProtected, true);
    assert.equal(r.permanentLockout, false);
    assert.equal(r.failureFactor, 5);
    assert.equal(r.waitIncrementSeconds, 900);
    assert.equal(r.maxFailureWaitSeconds, 900);
  }
});

test('OTP: TOTP 6 digits / 30 s / look-around 1, a used code is refused', () => {
  for (const r of realms) {
    assert.equal(r.otpPolicyType, 'totp');
    assert.equal(r.otpPolicyDigits, 6);
    assert.equal(r.otpPolicyPeriod, 30);
    assert.equal(r.otpPolicyLookAheadWindow, 1);
    assert.equal(r.otpPolicyCodeReusable, false);
  }
});

test('self-service off: registration, username edit, e-mail edit (user profile), UPDATE_EMAIL, delete account', () => {
  for (const r of realms) {
    assert.equal(r.registrationAllowed, false);
    assert.equal(r.editUsernameAllowed, false);
    assert.equal(r.duplicateEmailsAllowed, false);
    assert.equal(r.rememberMe, false);
    const up = JSON.parse(r.components['org.keycloak.userprofile.UserProfileProvider'][0].config['kc.user.profile.config'][0]);
    for (const name of ['username', 'email']) {
      const a = up.attributes.find((x) => x.name === name);
      assert.deepEqual(a.permissions.edit, ['admin'], `${r.realm}: ${name} editable by admins only`);
    }
    assert.equal(up.unmanagedAttributePolicy, undefined, 'unmanaged attributes stay disabled');
    const ra = Object.fromEntries(r.requiredActions.map((a) => [a.alias, a]));
    assert.equal(ra.UPDATE_EMAIL.enabled, false);
    assert.equal(ra.delete_account.enabled, false);
  }
  assert.equal(tenant.verifyEmail, true);
});

test('tenant realm: Organizations on; platform realm: off, no brokering', () => {
  assert.equal(tenant.organizationsEnabled, true);
  assert.equal(platform.organizationsEnabled, false);
  assert.deepEqual(platform.identityProviders, []);
});

test('every IdP in the files: trust e-mail off, our first-broker-login flow, never FORCE sync', () => {
  for (const r of realms) {
    for (const idp of r.identityProviders ?? []) {
      assert.equal(idp.trustEmail, false, `${r.realm}/${idp.alias}`);
      assert.equal(idp.firstBrokerLoginFlowAlias, r.firstBrokerLoginFlow);
      assert.notEqual(idp.config?.syncMode, 'FORCE');
    }
  }
});

test('clients: no implicit, no ROPC, no device/CIBA/token exchange; one confidential code+PKCE login client per realm', () => {
  for (const r of realms) {
    const login = [];
    for (const c of r.clients) {
      const where = `${r.realm}/${c.clientId}`;
      assert.equal(c.implicitFlowEnabled, false, where);
      assert.equal(c.directAccessGrantsEnabled, false, where);
      assert.notEqual(c.attributes?.['oauth2.device.authorization.grant.enabled'], 'true', where);
      assert.notEqual(c.attributes?.['oidc.ciba.grant.enabled'], 'true', where);
      assert.notEqual(c.attributes?.['standard.token.exchange.enabled'], 'true', where);
      assert.equal(c.fullScopeAllowed, false, where);
      for (const u of c.redirectUris ?? []) assert.doesNotMatch(u, /\*/, `${where}: wildcard redirect`);
      if (BUILTIN_DISABLED.has(c.clientId)) assert.equal(c.enabled, false, `${where} must be disabled`);
      if (c.enabled && c.standardFlowEnabled) login.push(c);
    }
    assert.equal(login.length, 1, `${r.realm}: exactly one login client`);
    const [c] = login;
    assert.equal(c.publicClient, false);
    assert.equal(c.serviceAccountsEnabled, false);
    assert.equal(c.attributes['pkce.code.challenge.method'], 'S256');
    assert.equal(c.redirectUris.length, 1);
    assert.deepEqual(c.webOrigins, []);
    assert.ok(!(c.defaultClientScopes ?? []).includes('kc-admin-api'), 'login client never gets the Admin API audience');
    assert.ok(!(c.defaultClientScopes ?? []).includes('offline_access'));
  }
});

test('tenant login client: back-channel logout on with session required; identity_provider mapper in the ID token', () => {
  const c = tenant.clients.find((x) => x.clientId === 'datropix-api');
  assert.equal(c.attributes['backchannel.logout.session.required'], 'true');
  assert.match(c.attributes['backchannel.logout.url'], /^\$\{DATROPIX_BACKCHANNEL_LOGOUT_URL\}$/);
  assert.equal(c.frontchannelLogout, false);
  const m = c.protocolMappers.find((x) => x.name === 'identity_provider');
  assert.equal(m.protocolMapper, 'oidc-usersessionmodel-note-mapper');
  assert.equal(m.config['user.session.note'], 'identity_provider');
  assert.equal(m.config['id.token.claim'], 'true');
});

test('service accounts: provisioning = user roles only; events reader = view-events only', () => {
  const roles = Object.fromEntries(tenant.users.map((u) => [u.serviceAccountClientId, u.clientRoles]));
  assert.deepEqual(roles['datropix-provisioning'], { 'realm-management': ['manage-users', 'view-users', 'query-users'] });
  assert.deepEqual(roles['datropix-events-reader'], { 'realm-management': ['view-events'] });
  assert.equal(platform.users, undefined, 'no service account in the platform realm');
  // fullScopeAllowed is false everywhere, so a service-account token carries only scope-mapped roles: the
  // scope mappings must be exactly the granted roles (no more, and none missing or the Admin API answers 403).
  const maps = Object.fromEntries(tenant.clientScopeMappings['realm-management'].map((m) => [m.client, [...m.roles].sort()]));
  for (const [cid, r] of Object.entries(roles)) assert.deepEqual(maps[cid], [...r['realm-management']].sort(), cid);
  assert.deepEqual(Object.keys(tenant.clientScopeMappings), ['realm-management']);
  assert.equal(tenant.scopeMappings, undefined, 'no realm-role scope mappings');
  assert.equal(platform.clientScopeMappings, undefined);
});

test('default roles: only what Keycloak forces at realm creation (+ account console in the tenant realm)', () => {
  const comp = (r) => r.roles.realm.find((x) => x.name === r.defaultRole.name).composites;
  assert.deepEqual(comp(tenant), { realm: ['offline_access', 'uma_authorization'], client: { account: ['view-profile', 'manage-account'] } });
  assert.deepEqual(comp(platform), { realm: ['offline_access', 'uma_authorization'] });
  for (const r of realms) {
    for (const c of r.clients) {
      assert.ok(!(c.defaultClientScopes ?? []).includes('offline_access'), `${r.realm}/${c.clientId}`);
      assert.ok(!(c.optionalClientScopes ?? []).includes('offline_access'), `${r.realm}/${c.clientId}`);
    }
  }
});

test('flows: LoA mapping pinned; reset never removes OTP; first broker login never creates users; ROPC denied', () => {
  assert.deepEqual(JSON.parse(tenant.attributes['acr.loa.map']), { loa1: 1, loa2: 2 });
  const flows = (r) => Object.fromEntries(r.authenticationFlows.map((f) => [f.alias, f]));
  const providers = (r, alias) => {
    const all = flows(r);
    const out = [];
    const walk = (a) => {
      for (const e of all[a].authenticationExecutions) {
        if (e.authenticatorFlow) walk(e.flowAlias); else out.push([e.authenticator, e.requirement]);
      }
    };
    walk(alias);
    return out;
  };
  for (const r of realms) {
    const reset = providers(r, r.resetCredentialsFlow).map(([p]) => p);
    assert.ok(!reset.includes('reset-otp'), `${r.realm}: reset flow must not reset OTP`);
    const fbl = providers(r, r.firstBrokerLoginFlow).map(([p]) => p);
    assert.ok(!fbl.includes('idp-create-user-if-unique'), `${r.realm}: first broker login must not create users`);
    assert.ok(!fbl.includes('idp-auto-link'), `${r.realm}: no auto-link`);
    assert.ok(!fbl.includes('idp-email-verification'), `${r.realm}: no link-by-e-mail-only`);
    assert.deepEqual(providers(r, r.directGrantFlow), [['deny-access-authenticator', 'REQUIRED']]);
  }
  // allow-access-authenticator: exactly once in both files, as the LAST step of 'datropix loa2', after the
  // conditional OTP sub-flow whose only condition is "datropix user otp not executed".
  for (const r of realms) {
    for (const f of r.authenticationFlows) {
      const idx = f.authenticationExecutions.findIndex((e) => e.authenticator === 'allow-access-authenticator');
      if (idx === -1) continue;
      assert.equal(`${r.realm}/${f.alias}`, 'datropix/datropix loa2', 'allow-access only in the LoA 2 sub-flow');
      const ex = [...f.authenticationExecutions].sort((a, b) => a.priority - b.priority);
      assert.deepEqual(ex.map((e) => e.authenticator ?? e.flowAlias), ['conditional-level-of-authentication', 'datropix loa2 otp', 'allow-access-authenticator']);
      assert.deepEqual(ex.map((e) => e.requirement), ['REQUIRED', 'CONDITIONAL', 'REQUIRED']);
      const otp = flows(r)['datropix loa2 otp'].authenticationExecutions;
      assert.deepEqual(otp.map((e) => [e.authenticator, e.requirement]), [['conditional-sub-flow-executed', 'REQUIRED'], ['auth-otp-form', 'REQUIRED']]);
      const cfg = r.authenticatorConfig.find((c) => c.alias === otp[0].authenticatorConfig).config;
      assert.deepEqual(cfg, { flow_to_check: 'datropix user otp', check_result: 'not-executed' });
    }
  }
  const allowCount = realms.flatMap((r) => r.authenticationFlows.flatMap((f) => f.authenticationExecutions)).filter((e) => e.authenticator === 'allow-access-authenticator').length;
  assert.equal(allowCount, 1);
  const tfbl = providers(tenant, tenant.firstBrokerLoginFlow);
  assert.ok(tfbl.some(([p, q]) => p === 'idp-username-password-form' && q === 'REQUIRED'));
  assert.ok(tfbl.some(([p, q]) => p === 'auth-otp-form' && q === 'REQUIRED'), 'link needs the account OTP');
  const pb = providers(platform, platform.browserFlow);
  assert.ok(pb.some(([p, q]) => p === 'auth-otp-form' && q === 'REQUIRED'), 'platform: OTP always');
  assert.ok(!pb.some(([p]) => p === 'identity-provider-redirector'), 'platform: no brokering');
  assert.equal(platform.resetPasswordAllowed, false);
});

test('tokens and sessions: reset link <= 30 min, SSO idle <= 60 min, SSO max <= 24 h', () => {
  for (const r of realms) {
    assert.ok(r.actionTokenGeneratedByUserLifespan <= 1800);
    assert.ok(r.ssoSessionIdleTimeout <= 3600);
    assert.ok(r.ssoSessionMaxLifespan <= 86400);
    assert.equal(r.revokeRefreshToken, true);
  }
});

test('events: user + admin events on, admin events without representations, kept >= 7 days', () => {
  for (const r of realms) {
    assert.equal(r.eventsEnabled, true);
    assert.ok(r.eventsExpiration >= 604800);
    assert.equal(r.adminEventsEnabled, true);
    assert.equal(r.adminEventsDetailsEnabled, false);
  }
});

test('security headers: Referrer-Policy no-referrer, CSP frame-ancestors, nosniff, HSTS', () => {
  for (const r of realms) {
    const h = r.browserSecurityHeaders;
    assert.equal(h.referrerPolicy, 'no-referrer');
    assert.match(h.contentSecurityPolicy, /frame-ancestors '(self|none)'/);
    assert.match(h.contentSecurityPolicy, /object-src 'none'/);
    assert.equal(h.xContentTypeOptions, 'nosniff');
    assert.match(h.strictTransportSecurity, /max-age=\d{8,}/);
  }
});

test('test stack: same pinned Keycloak + Postgres digests as the dev stack, loopback only, impersonation off', () => {
  const mine = readFileSync(join(HERE, 'compose.yml'), 'utf8');
  const dev = readFileSync(join(HERE, '..', '..', 'infra', 'docker', 'keycloak', 'docker-compose.yml'), 'utf8');
  const pins = (t) => [...t.matchAll(/image:\s*(\S+@sha256:[0-9a-f]{64})/g)].map((m) => m[1]);
  for (const p of pins(dev)) assert.ok(mine.includes(p), `test stack must use the dev pin ${p}`);
  assert.match(mine, /quay\.io\/keycloak\/keycloak:26\.8\.\d+@sha256:/);
  for (const [, host] of mine.matchAll(/-\s*"([^"]+):\d+:\d+"/g)) assert.equal(host, '127.0.0.1');
  assert.match(mine, /KC_FEATURES_DISABLED:\s*impersonation/);
  for (const [k, v] of Object.entries(TEST_ENV)) assert.ok(mine.includes(`${k}: ${/^\d+$/.test(v) ? `"${v}"` : v}`), `compose sets ${k}`);
});
