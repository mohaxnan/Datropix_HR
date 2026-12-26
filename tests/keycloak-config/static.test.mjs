// Offline checks of the versioned realm config (T-0104, ADR-0017 D5/D6/D8). No Docker needed.
//   node --test tests/keycloak-config/static.test.mjs
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { loadRealmFile, REALMS_DIR, HERE, TEST_ENV, composeText, resolvePlaceholders } from './lib.mjs';

const tenant = loadRealmFile('datropix');
const platform = loadRealmFile('datropix-platform');
const realms = [tenant, platform];
// Keycloak built-ins: when a realm file declares one of these, it must be the disabled variant.
const BUILTIN_DISABLED = new Set(['admin-cli', 'security-admin-console', 'account-console', 'account']);
// Tenant-realm client named in the invite action e-mail (ADR-0017 D4.5); the only client with a prefix redirect.
const INVITE_CLIENT = 'datropix-invite';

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

// Keycloak stores these realm-file fields in fixed-width columns (JPA changelogs of the pinned 26.8.2): a longer
// value makes `--import-realm` fail at boot ("value too long for type character varying(255)"). Values inside
// `attributes` / `config` maps are TEXT columns and are not limited here.
const COLUMN_LIMITS = {
  description: 255, name: 255, alias: 255, displayName: 255, flowAlias: 255, clientId: 255, rootUrl: 255,
  baseUrl: 255, adminUrl: 255, protocol: 255, protocolMapper: 255, authenticatorConfig: 255, loginTheme: 255,
  accountTheme: 255, adminTheme: 255, emailTheme: 255, sslRequired: 255, browserFlow: 255, directGrantFlow: 255,
  resetCredentialsFlow: 255, firstBrokerLoginFlow: 255, registrationFlow: 255, clientAuthenticationFlow: 255,
  dockerAuthenticationFlow: 255, passwordPolicy: 2550,
};
const LIST_LIMITS = { redirectUris: 255, webOrigins: 255 }; // one row per entry
function columnLengthViolations(realm) {
  const out = [];
  const check = (path, value, max) => {
    for (const v of new Set([value, resolvePlaceholders(value)])) {
      if (typeof v === 'string' && v.length > max) out.push(`${path}: ${v.length} > ${max}`);
    }
  };
  const walk = (node, path, parentKey) => {
    if (Array.isArray(node)) { node.forEach((v, i) => walk(v, `${path}[${i}]`, parentKey)); return; }
    if (!node || typeof node !== 'object') return;
    for (const [k, v] of Object.entries(node)) {
      const p = `${path}.${k}`;
      if (k === 'attributes' || k === 'config') continue; // TEXT columns
      if (k === 'smtpServer') { for (const [sk, sv] of Object.entries(v)) check(`${p}.${sk}`, sv, 255); continue; }
      if (k in LIST_LIMITS && Array.isArray(v)) { v.forEach((x, i) => check(`${p}[${i}]`, x, LIST_LIMITS[k])); continue; }
      // Flow provider ids and execution authenticators are varchar(36).
      if (k === 'providerId') { check(p, v, parentKey === 'authenticationFlows' ? 36 : 255); continue; }
      if (k === 'authenticator') { check(p, v, 36); continue; }
      if (k in COLUMN_LIMITS && typeof v === 'string') { check(p, v, COLUMN_LIMITS[k]); continue; }
      walk(v, p, k);
    }
  };
  walk(realm, realm.realm, '');
  return out;
}

test('realm files fit the Keycloak database column sizes (import would fail at boot)', () => {
  // The check itself catches an over-long value (proof it is not vacuous).
  const probe = { realm: 'probe', authenticationFlows: [{ alias: 'x', description: 'd'.repeat(256), providerId: 'basic-flow', authenticationExecutions: [{ authenticator: 'a'.repeat(37) }] }], clients: [{ clientId: 'c', redirectUris: ['u'.repeat(256)] }] };
  assert.equal(columnLengthViolations(probe).length, 3, columnLengthViolations(probe).join('; '));
  for (const r of realms) assert.deepEqual(columnLengthViolations(r), [], `${r.realm}: value longer than its column`);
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
      // The one prefix redirect is the invite-link client's, pinned in its own test below.
      if (!(r === tenant && c.clientId === INVITE_CLIENT)) {
        for (const u of c.redirectUris ?? []) assert.doesNotMatch(u, /\*/, `${where}: wildcard redirect`);
      }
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

// ADR-0017 D4.5 / issue 2026-12-26 (invite redirect): Keycloak checks the redirect_uri of execute-actions-email
// against the client named in client_id. The invite link carries a per-invite query (?token=…), which only a
// trailing-`*` entry matches, so it lives on a client that can never receive a code or a token; the login client
// keeps its one exact redirect URI (D2.1).
test('invite-link client: every flow off, one redirect = the invite page prefix on the app origin, nothing else', () => {
  const invites = tenant.clients.filter((c) => c.clientId === INVITE_CLIENT);
  assert.equal(invites.length, 1);
  const [c] = invites;
  assert.equal(c.enabled, true);
  assert.equal(c.protocol, 'openid-connect');
  assert.equal(c.publicClient, false, 'confidential: the token endpoint refuses it without a secret nobody holds');
  for (const flag of ['standardFlowEnabled', 'implicitFlowEnabled', 'directAccessGrantsEnabled', 'serviceAccountsEnabled',
    'authorizationServicesEnabled', 'frontchannelLogout', 'consentRequired', 'fullScopeAllowed', 'bearerOnly']) {
    assert.equal(c[flag], false, `${INVITE_CLIENT}.${flag}`);
  }
  assert.deepEqual(c.redirectUris, ['${DATROPIX_WEB_ORIGIN}/invite/accept*']);
  assert.deepEqual(c.webOrigins, []);
  assert.deepEqual(c.defaultClientScopes, [], 'no scope: nothing could ever be put in a token');
  assert.deepEqual(c.optionalClientScopes, []);
  assert.equal(c.protocolMappers, undefined);
  assert.equal(c.rootUrl, undefined);
  assert.equal(c.baseUrl, undefined);
  // '-' on purpose: a missing or blank value is imported as '+' (= the redirect URIs), seen live on 26.8.2; '-' matches
  // no URL, so logout never redirects for this client (live test).
  assert.equal(c.attributes['post.logout.redirect.uris'], '-', 'no post-logout redirect');
  for (const k of ['oauth2.device.authorization.grant.enabled', 'oidc.ciba.grant.enabled', 'standard.token.exchange.enabled']) {
    assert.equal(c.attributes[k], 'false', `${INVITE_CLIENT}: ${k}`);
  }
  assert.ok(!(tenant.users ?? []).some((u) => u.serviceAccountClientId === INVITE_CLIENT), 'no service-account user');
  assert.ok(!platform.clients.some((x) => x.clientId === INVITE_CLIENT), 'tenant realm only');
  // Resolved: path prefix on the exact app origin (same origin as the login callback), never a wildcard origin.
  const resolved = resolvePlaceholders(c.redirectUris[0]);
  assert.equal(resolved, `${TEST_ENV.DATROPIX_WEB_ORIGIN}/invite/accept*`);
  assert.equal(new URL(resolved.slice(0, -1)).origin, new URL(TEST_ENV.DATROPIX_API_REDIRECT_URI).origin);
  assert.equal(resolved.indexOf('*'), resolved.length - 1, 'the only * is the trailing one');
  assert.doesNotMatch(resolved, /\?/, 'no query in the entry (Keycloak would then compare it exactly)');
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
  assert.deepEqual(JSON.parse(tenant.attributes['acr.loa.map']), { loa1: 1, loa2: 2, 'loa2-required': 3 });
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
  // allow-access-authenticator: always the LAST step, only in the two second-factor levels (after something that
  // proves a second factor in THIS authentication) and as the closing step of 'datropix browser forms' (T-0139):
  //  - 'datropix browser forms': after ALL level sub-flows. It sets no level (only a level sub-flow's own condition
  //    does), so the acr stays the level reached; it only stops a request whose levels were all skipped (existing
  //    session asking a level its user cannot reach in that request) from failing with HTTP 400. With no session,
  //    level 1 is never skipped, so the password always runs before it;
  //  - 'datropix loa2' (level 2): only after BOTH conditions "level 2 requested" and "datropix user otp
  //    EXECUTED" (that sub-flow succeeds only when the user's own OTP or recovery code was accepted);
  //  - 'datropix loa2 required' (level 3): only after the conditional OTP sub-flow whose only condition is
  //    "datropix user otp NOT executed" (OTP form REQUIRED → a user without OTP must enrol).
  const cfgOf = (r, alias) => r.authenticatorConfig.find((c) => c.alias === alias)?.config;
  const allowFlows = [];
  for (const r of realms) {
    for (const f of r.authenticationFlows) {
      if (!f.authenticationExecutions.some((e) => e.authenticator === 'allow-access-authenticator')) continue;
      allowFlows.push(`${r.realm}/${f.alias}`);
      const ex = [...f.authenticationExecutions].sort((a, b) => a.priority - b.priority);
      assert.equal(ex.at(-1).authenticator, 'allow-access-authenticator', `${f.alias}: allow-access is the last step`);
      assert.equal(ex.filter((e) => e.authenticator === 'allow-access-authenticator').length, 1, `${f.alias}: one allow-access`);
      if (f.alias === 'datropix loa2') {
        assert.deepEqual(ex.map((e) => [e.authenticator ?? e.flowAlias, e.requirement, e.authenticatorConfig]), [
          ['conditional-level-of-authentication', 'REQUIRED', 'datropix-loa2'],
          ['conditional-sub-flow-executed', 'REQUIRED', 'datropix-user-otp-executed'],
          ['allow-access-authenticator', 'REQUIRED', undefined],
        ]);
        assert.deepEqual(cfgOf(r, 'datropix-user-otp-executed'), { flow_to_check: 'datropix user otp', check_result: 'executed' });
        // Never reused from an earlier login: max age 0 keeps level 2 out of the SSO session's level map.
        assert.deepEqual(cfgOf(r, 'datropix-loa2'), { 'loa-condition-level': '2', 'loa-max-age': '0' });
      } else if (f.alias === 'datropix loa2 required') {
        assert.deepEqual(ex.map((e) => [e.authenticator ?? e.flowAlias, e.requirement]), [
          ['conditional-level-of-authentication', 'REQUIRED'],
          ['datropix loa2 otp', 'CONDITIONAL'],
          ['allow-access-authenticator', 'REQUIRED'],
        ]);
        const otp = flows(r)['datropix loa2 otp'].authenticationExecutions;
        assert.deepEqual(otp.map((e) => [e.authenticator, e.requirement]), [['conditional-sub-flow-executed', 'REQUIRED'], ['auth-otp-form', 'REQUIRED']]);
        assert.deepEqual(cfgOf(r, otp[0].authenticatorConfig), { flow_to_check: 'datropix user otp', check_result: 'not-executed' });
      } else if (f.alias === 'datropix browser forms') {
        // Every step before it is a level sub-flow (CONDITIONAL, gated by its own level condition); nothing else.
        assert.ok(ex.slice(0, -1).every((e) => e.authenticatorFlow && e.requirement === 'CONDITIONAL'), 'only level sub-flows before allow-access');
        assert.equal(ex[0].flowAlias, 'datropix loa1', 'level 1 (password) is the first step');
      }
    }
  }
  assert.deepEqual(allowFlows.sort(), ['datropix/datropix browser forms', 'datropix/datropix loa2', 'datropix/datropix loa2 required'], 'allow-access only where pinned');
  // The browser flow's forms are the only path to a user besides the SSO cookie (and the IdP redirector).
  assert.deepEqual(flows(tenant)['datropix browser'].authenticationExecutions.map((e) => e.authenticator ?? e.flowAlias), ['auth-cookie', 'identity-provider-redirector', 'datropix browser forms']);
  // The sub-flow the second-factor levels trust: user-has-a-second-factor condition, then ONLY real factors
  // (OTP or recovery code), and it sits inside level 1 after the password, so "executed" means password + factor.
  const userOtp = flows(tenant)['datropix user otp'].authenticationExecutions;
  assert.deepEqual([...userOtp].sort((a, b) => a.priority - b.priority).map((e) => [e.authenticator, e.requirement]), [
    ['conditional-user-configured', 'REQUIRED'], ['auth-otp-form', 'ALTERNATIVE'], ['auth-recovery-authn-code-form', 'ALTERNATIVE'],
  ]);
  const loa1 = [...flows(tenant)['datropix loa1'].authenticationExecutions].sort((a, b) => a.priority - b.priority);
  assert.deepEqual(loa1.map((e) => e.authenticator ?? e.flowAlias), ['conditional-level-of-authentication', 'auth-username-password-form', 'datropix user otp']);
  // Exactly one place may run 'datropix user otp' (else "executed" could mean another path).
  const userOtpRefs = tenant.authenticationFlows.flatMap((f) => f.authenticationExecutions).filter((e) => e.flowAlias === 'datropix user otp');
  assert.equal(userOtpRefs.length, 1);
  // Levels in ascending order in the browser forms; each level sub-flow is gated by its own level condition.
  const forms = [...flows(tenant)['datropix browser forms'].authenticationExecutions].sort((a, b) => a.priority - b.priority)
    .filter((e) => e.authenticatorFlow);
  const levelOf = (alias) => Number(cfgOf(tenant, flows(tenant)[alias].authenticationExecutions.find((e) => e.authenticator === 'conditional-level-of-authentication').authenticatorConfig)['loa-condition-level']);
  assert.deepEqual(forms.map((e) => [e.flowAlias, levelOf(e.flowAlias)]), [['datropix loa1', 1], ['datropix loa2', 2], ['datropix loa2 required', 3]]);
  // Every level of the map has exactly one level condition, and the reachable acr values are exactly the map's.
  assert.deepEqual(Object.values(JSON.parse(tenant.attributes['acr.loa.map'])).sort(), forms.map((e) => levelOf(e.flowAlias)));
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

test('test stack: same pinned images (tag + digest) as the dev stack, loopback only, impersonation off', () => {
  const mine = composeText(); // ${KCT_*:-default} resolved like compose does
  const dev = readFileSync(join(HERE, '..', '..', 'infra', 'docker', 'keycloak', 'docker-compose.yml'), 'utf8');
  const pins = (t) => [...t.matchAll(/image:\s*(\S+@sha256:[0-9a-f]{64})/g)].map((m) => m[1]);
  for (const p of pins(dev)) assert.ok(mine.includes(p), `test stack must use the dev pin ${p}`);
  // Every image of the test stack is pinned by digest, and every repo the dev stack also uses has the dev's pin.
  const devByRepo = new Map(pins(dev).map((p) => [p.split(':')[0], p]));
  const myImages = [...mine.matchAll(/image:\s*(\S+)/g)].map((m) => m[1]);
  assert.ok(myImages.length >= 3);
  for (const img of myImages) {
    assert.match(img, /@sha256:[0-9a-f]{64}$/, `${img} pinned by digest`);
    const d = devByRepo.get(img.split(':')[0]);
    if (d) assert.equal(img, d, `${img} differs from the dev stack pin`);
  }
  assert.match(mine, /quay\.io\/keycloak\/keycloak:26\.8\.\d+@sha256:/);
  const ports = [...mine.matchAll(/-\s*"([^":]+):\d+:\d+"/g)];
  assert.equal(ports.length, 2, 'exactly the Keycloak and Mailpit host ports');
  for (const [, host] of ports) assert.equal(host, '127.0.0.1');
  assert.match(mine, /KC_FEATURES_DISABLED:\s*impersonation/);
  for (const [k, v] of Object.entries(TEST_ENV)) {
    const esc = v.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    assert.match(mine, new RegExp(`\\b${k}: "?${esc}"?\\s*$`, 'm'), `compose sets ${k}`);
  }
  // The R5 fact test reads the DB through compose, never through a hard-coded container name.
  assert.doesNotMatch(readFileSync(join(HERE, 'live.test.mjs'), 'utf8'), /datropix-kc-config-test-postgres-1/);
});

// Chromium applies form-action to the 302 that follows the login POST (issue 2026-12-13_1500, claude-web): the
// realm header must allow exactly the app callback origin of that realm, nothing wider.
function formActionSources(csp) {
  const d = csp.split(';').map((s) => s.trim()).filter((s) => s.startsWith('form-action '));
  assert.equal(d.length, 1, 'exactly one form-action directive');
  return d[0].split(/\s+/).slice(1);
}

test('CSP form-action: self + the exact app callback origin per realm (placeholder), no wildcard or scheme source', () => {
  const cases = [
    [tenant, 'DATROPIX_WEB_ORIGIN', 'DATROPIX_API_REDIRECT_URI'],
    [platform, 'DATROPIX_PLATFORM_WEB_ORIGIN', 'DATROPIX_PLATFORM_REDIRECT_URI'],
  ];
  for (const [r, originVar, redirectVar] of cases) {
    const csp = r.browserSecurityHeaders.contentSecurityPolicy;
    assert.deepEqual(formActionSources(csp), ["'self'", `\${${originVar}}`], `${r.realm}: form-action`);
    // The rest of the policy stays as strict as before.
    for (const d of ["frame-src 'self'", "object-src 'none'", "base-uri 'self'"]) assert.ok(csp.includes(`${d};`), `${r.realm}: ${d}`);
    assert.doesNotMatch(csp, /\*|'unsafe-|\bhttps?:(?!\/\/)|\bdata:/, `${r.realm}: no wildcard / unsafe / scheme source`);
    // The test value is a bare origin and equals the origin of the client's one redirect URI.
    const origin = TEST_ENV[originVar];
    assert.equal(origin, new URL(origin).origin, `${originVar} is a bare origin (no path, no trailing slash)`);
    assert.equal(origin, new URL(TEST_ENV[redirectVar]).origin, `${originVar} = origin of ${redirectVar}`);
  }
});

// ---- F2 / F5 (claude-qa review of #232): documented values pinned exactly, not only bounded. ----

test('pinned values: TLS required for external, no FGAP v2, access token 5 min, session limits per realm', () => {
  for (const r of realms) {
    assert.equal(r.sslRequired, 'external', `${r.realm}: sslRequired`);
    assert.equal(r.adminPermissionsEnabled, false, `${r.realm}: fine-grained admin permissions v2 stay off`);
    assert.equal(r.accessTokenLifespan, 300, `${r.realm}: access token 5 min`);
    assert.equal(r.accessCodeLifespan, 60);
    assert.equal(r.accessCodeLifespanUserAction, 300);
    assert.equal(r.refreshTokenMaxReuse, 0);
    assert.equal(r.groups, undefined, `${r.realm}: no groups in the baseline`);
    assert.deepEqual(r.roles.realm.map((x) => x.name).sort(), ['offline_access', 'uma_authorization', r.defaultRole.name].sort(), `${r.realm}: realm roles`);
    assert.equal(r.roles.client, undefined, `${r.realm}: no custom client roles`);
  }
  assert.deepEqual([tenant.ssoSessionIdleTimeout, tenant.ssoSessionMaxLifespan, tenant.actionTokenGeneratedByUserLifespan], [3600, 86400, 1800]);
  assert.deepEqual([platform.ssoSessionIdleTimeout, platform.ssoSessionMaxLifespan, platform.actionTokenGeneratedByUserLifespan], [1800, 36000, 900]);
});

test('pinned values: no refresh tokens on any client; required actions and their re-auth age', () => {
  for (const r of realms) {
    for (const c of r.clients.filter((x) => x.enabled)) assert.equal(c.attributes?.['use.refresh.tokens'], 'false', `${r.realm}/${c.clientId}`);
  }
  const ra = (r) => Object.fromEntries(r.requiredActions.map((a) => [a.alias, a]));
  const t = ra(tenant);
  for (const alias of ['CONFIGURE_TOTP', 'UPDATE_PASSWORD', 'delete_credential', 'CONFIGURE_RECOVERY_AUTHN_CODES']) {
    assert.equal(t[alias].enabled, true, `tenant ${alias} enabled`);
    assert.ok(Number(t[alias].config.max_auth_age) <= 300, `tenant ${alias} max_auth_age <= 300`);
  }
  const p = ra(platform);
  assert.equal(p.CONFIGURE_TOTP.enabled, true);
  assert.equal(p.CONFIGURE_TOTP.defaultAction, true, 'platform: every new admin must enrol OTP');
  assert.ok(Number(p.UPDATE_PASSWORD.config.max_auth_age) <= 300);
  for (const alias of ['delete_credential', 'CONFIGURE_RECOVERY_AUTHN_CODES', 'UPDATE_PROFILE', 'VERIFY_EMAIL']) {
    assert.equal(p[alias].enabled, false, `platform ${alias} off`);
  }
});

test('pinned values: platform user profile admin-only, clickjacking headers per realm, SMTP transport per environment', () => {
  const up = (r) => JSON.parse(r.components['org.keycloak.userprofile.UserProfileProvider'][0].config['kc.user.profile.config'][0]);
  for (const a of up(platform).attributes) assert.deepEqual(a.permissions.edit, ['admin'], `platform: ${a.name} admin-only`);
  assert.deepEqual(up(platform).attributes.map((a) => a.name), ['username', 'email', 'firstName', 'lastName']);
  assert.deepEqual(up(tenant).attributes.map((a) => a.name), ['username', 'email', 'firstName', 'lastName']);
  assert.match(platform.browserSecurityHeaders.contentSecurityPolicy, /frame-ancestors 'none'/);
  assert.equal(platform.browserSecurityHeaders.xFrameOptions, 'DENY');
  assert.match(tenant.browserSecurityHeaders.contentSecurityPolicy, /frame-ancestors 'self'/);
  assert.equal(tenant.browserSecurityHeaders.xFrameOptions, 'SAMEORIGIN');
  // Never a hard-coded plain-text transport: the environment decides (production sets STARTTLS/SSL + AUTH true).
  assert.equal(tenant.smtpServer.ssl, '${DATROPIX_SMTP_SSL}');
  assert.equal(tenant.smtpServer.starttls, '${DATROPIX_SMTP_STARTTLS}');
  assert.equal(tenant.smtpServer.auth, '${DATROPIX_SMTP_AUTH}');
  assert.equal(platform.smtpServer, undefined, 'platform realm sends no mail (no reset, no verify)');
});

// Exact shape of every flow: [authenticator | sub-flow alias, requirement, authenticatorConfig?] by priority.
// Any added, removed, reordered or re-required step fails here (KC-8 checks the same against the live realm).
const FLOWS = {
  datropix: {
    bindings: { browserFlow: 'datropix browser', directGrantFlow: 'datropix direct grant deny', resetCredentialsFlow: 'datropix reset credentials', firstBrokerLoginFlow: 'datropix first broker login', registrationFlow: 'registration', clientAuthenticationFlow: 'clients', dockerAuthenticationFlow: 'docker auth' },
    flows: {
      'datropix browser': [['auth-cookie', 'ALTERNATIVE'], ['identity-provider-redirector', 'ALTERNATIVE'], ['datropix browser forms', 'ALTERNATIVE']],
      'datropix browser forms': [['datropix loa1', 'CONDITIONAL'], ['datropix loa2', 'CONDITIONAL'], ['datropix loa2 required', 'CONDITIONAL'], ['allow-access-authenticator', 'REQUIRED']],
      'datropix loa1': [['conditional-level-of-authentication', 'REQUIRED', 'datropix-loa1'], ['auth-username-password-form', 'REQUIRED'], ['datropix user otp', 'CONDITIONAL']],
      'datropix user otp': [['conditional-user-configured', 'REQUIRED'], ['auth-otp-form', 'ALTERNATIVE'], ['auth-recovery-authn-code-form', 'ALTERNATIVE']],
      'datropix loa2': [['conditional-level-of-authentication', 'REQUIRED', 'datropix-loa2'], ['conditional-sub-flow-executed', 'REQUIRED', 'datropix-user-otp-executed'], ['allow-access-authenticator', 'REQUIRED']],
      'datropix loa2 required': [['conditional-level-of-authentication', 'REQUIRED', 'datropix-loa2-required'], ['datropix loa2 otp', 'CONDITIONAL'], ['allow-access-authenticator', 'REQUIRED']],
      'datropix loa2 otp': [['conditional-sub-flow-executed', 'REQUIRED', 'datropix-user-otp-not-executed'], ['auth-otp-form', 'REQUIRED']],
      'datropix direct grant deny': [['deny-access-authenticator', 'REQUIRED']],
      'datropix reset credentials': [['reset-credentials-choose-user', 'REQUIRED'], ['reset-credential-email', 'REQUIRED'], ['reset-password', 'REQUIRED']],
      'datropix first broker login': [['idp-detect-existing-broker-user', 'REQUIRED'], ['idp-confirm-link', 'REQUIRED'], ['datropix broker reauth', 'REQUIRED']],
      'datropix broker reauth': [['idp-username-password-form', 'REQUIRED'], ['auth-otp-form', 'REQUIRED']],
    },
    configs: {
      'datropix-loa1': { 'loa-condition-level': '1', 'loa-max-age': '36000' },
      'datropix-loa2': { 'loa-condition-level': '2', 'loa-max-age': '0' },
      'datropix-loa2-required': { 'loa-condition-level': '3', 'loa-max-age': '36000' },
      'datropix-user-otp-executed': { flow_to_check: 'datropix user otp', check_result: 'executed' },
      'datropix-user-otp-not-executed': { flow_to_check: 'datropix user otp', check_result: 'not-executed' },
    },
  },
  'datropix-platform': {
    bindings: { browserFlow: 'platform browser', directGrantFlow: 'platform direct grant deny', resetCredentialsFlow: 'platform reset credentials deny', firstBrokerLoginFlow: 'platform first broker login deny', registrationFlow: 'registration', clientAuthenticationFlow: 'clients', dockerAuthenticationFlow: 'docker auth' },
    flows: {
      'platform browser': [['auth-cookie', 'ALTERNATIVE'], ['platform browser forms', 'ALTERNATIVE']],
      'platform browser forms': [['auth-username-password-form', 'REQUIRED'], ['auth-otp-form', 'REQUIRED']],
      'platform direct grant deny': [['deny-access-authenticator', 'REQUIRED']],
      'platform reset credentials deny': [['deny-access-authenticator', 'REQUIRED']],
      'platform first broker login deny': [['deny-access-authenticator', 'REQUIRED']],
    },
    configs: {},
  },
};

test('flows: exact shape of every flow, its bindings and its configs (both realms)', () => {
  for (const r of realms) {
    const want = FLOWS[r.realm];
    for (const [k, v] of Object.entries(want.bindings)) assert.equal(r[k], v, `${r.realm}.${k}`);
    assert.deepEqual(r.authenticationFlows.map((f) => f.alias).sort(), Object.keys(want.flows).sort(), `${r.realm}: flow set`);
    for (const f of r.authenticationFlows) {
      const shape = [...f.authenticationExecutions].sort((a, b) => a.priority - b.priority)
        .map((e) => [e.authenticatorFlow ? e.flowAlias : e.authenticator, e.requirement, ...(e.authenticatorConfig ? [e.authenticatorConfig] : [])]);
      assert.deepEqual(shape, want.flows[f.alias], `${r.realm}/${f.alias}`);
      assert.equal(f.topLevel, Object.values(want.bindings).includes(f.alias), `${r.realm}/${f.alias}: top level iff bound`);
    }
    assert.deepEqual(Object.fromEntries(r.authenticatorConfig.map((c) => [c.alias, c.config])), want.configs, `${r.realm}: authenticator configs`);
    for (const c of r.clients) assert.equal(c.authenticationFlowBindingOverrides, undefined, `${r.realm}/${c.clientId}: no per-client flow override`);
  }
});

test('protocol mappers: only the identity_provider mapper on datropix-api, none on any other client in the files', () => {
  for (const r of realms) {
    for (const c of r.clients) {
      const names = (c.protocolMappers ?? []).map((m) => m.name);
      assert.deepEqual(names, r.realm === 'datropix' && c.clientId === 'datropix-api' ? ['identity_provider'] : [], `${r.realm}/${c.clientId}`);
    }
    assert.equal(r.clientScopes, undefined, `${r.realm}: client scopes are Keycloak's (KC-8 pins their mappers live)`);
  }
});
