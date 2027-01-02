// KC-7 / KC-8 live config tests against the pinned Keycloak (T-0104, ADR-0017 D8).
// Needs the test stack: `bash tests/keycloak-config/run.sh` (or KCT_KEEP=1 to keep it up).
// Synthetic users on *.invalid domains only; every user a test creates is deleted at the end.
import { test, after } from 'node:test';
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { execFileSync } from 'node:child_process';
import {
  KC, MAILPIT, TENANT, PLATFORM, STACK, COMPOSE_FILE, ENV_FILE, api, createUser, Browser, formAction, formFields,
  pageKind, errorText, totp, authUrl, loadRealmFile, resolvePlaceholders, sleep, freshTotpWindow,
} from './lib.mjs';

const API_REDIRECT = 'http://localhost:5173/auth/callback';
const PLATFORM_REDIRECT = 'http://localhost:5174/platform/auth/callback';
const VERIFIER = 'dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk'; // RFC 7636 appendix B pair (challenge in lib.authUrl)
const created = []; // [realm, userId]
const facts = {}; // recorded "to verify" facts, printed at the end

after(async () => {
  for (const [realm, id] of created) await api('DELETE', `/realms/${realm}/users/${id}`).catch(() => {});
  console.log(`\nKCT-FACTS ${JSON.stringify(facts, null, 2)}`);
});

async function user(realm, opts) {
  const u = await createUser(realm, opts);
  created.push([realm, u.id]);
  return u;
}

// A new password the blacklist filter is known to accept (createUser draws until it does).
const acceptedPassword = async () => (await user(TENANT)).password;

async function clientId(realm, cid) {
  return (await api('GET', `/realms/${realm}/clients?clientId=${encodeURIComponent(cid)}`))[0];
}
async function clientSecret(realm, cid) {
  const c = await clientId(realm, cid);
  return (await api('GET', `/realms/${realm}/clients/${c.id}/client-secret`)).value;
}

// Drive a browser login. Returns { pages: [...kinds], final, browser, otpSecret, otpCodes, recoveryCodes }.
// `otpCode` replays a fixed code on the OTP page instead of computing the current one (reuse test).
// `recovery`: on the OTP page choose "try another way" → recovery code, and enter this code.
async function login(realm, client, redirect, u, { acr, otpSecret, otpCode, browser = new Browser(), extra = {}, password, recovery } = {}) {
  const pages = [];
  const otpCodes = [];
  let recoveryCodes;
  let r = await browser.go(authUrl(realm, client, redirect, { ...(acr ? { acr_values: acr } : {}), ...extra }), { stopAt: redirect });
  let secret = otpSecret;
  for (let i = 0; i < 10 && r.status === 200; i++) {
    let kind = pageKind(r.body);
    if (/name="recoveryCodeInput"/.test(r.body)) kind = 'recovery-input';
    else if (kind === 'other' && /name="authenticationExecution"/.test(r.body)) kind = 'select-authenticator';
    pages.push(kind);
    let action = formAction(r.body);
    if (!action) break;
    let f = formFields(r.body);
    if (kind === 'login') Object.assign(f, { username: u.username, password: password ?? u.password });
    else if (kind === 'password') f.password = password ?? u.password;
    else if (kind === 'username') f.username = u.username;
    else if (kind === 'otp' && recovery) {
      const m = /<form[^>]*action="([^"]+)"[^>]*>(?:(?!<\/form>)[\s\S])*name="tryAnotherWay"/i.exec(r.body);
      assert.ok(m, 'the OTP page offers another way');
      action = m[1].replace(/&amp;/g, '&');
      f = { tryAnotherWay: 'on' };
    } else if (kind === 'otp') { f.otp = otpCode ?? totp(secret); otpCodes.push(f.otp); }
    else if (kind === 'select-authenticator') {
      // One form per option; the current (OTP) execution is the one named in the form action. Take the other one.
      f = {};
      for (const fm of [...r.body.matchAll(/<form[\s\S]*?<\/form>/gi)].map((x) => x[0])) {
        const cur = /execution=([0-9a-f-]+)/.exec(formAction(fm) ?? '')?.[1];
        const values = [...fm.matchAll(/name="authenticationExecution"[^>]*?value="([^"]+)"|value="([^"]+)"[^>]*?name="authenticationExecution"/g)]
          .map((m) => m[1] ?? m[2]);
        for (const v of values) if (v !== cur) { f = { authenticationExecution: v }; action = formAction(fm); }
      }
      assert.ok(f.authenticationExecution, 'a recovery-code option is offered');
    } else if (kind === 'recovery-input') f.recoveryCodeInput = recovery;
    else if (kind === 'configure-totp') {
      secret = f.totpSecret;
      Object.assign(f, { totp: totp(secret), userLabel: 'kct' });
    } else if (kind === 'other' && /generatedRecoveryAuthnCodes/.test(r.body)) {
      pages[pages.length - 1] = 'recovery-codes';
      recoveryCodes = (f.generatedRecoveryAuthnCodes ?? '').split(',').filter(Boolean);
    } else break;
    const prev = r.body;
    r = await browser.go(action, { method: 'POST', form: f, stopAt: redirect });
    if (r.status === 200 && pageKind(r.body) === kind && kind !== 'other' && errorText(r.body)) {
      pages.push(`${kind}-error`);
      return { pages, final: r, browser, otpSecret: secret, otpCodes, recoveryCodes, error: errorText(r.body), prev };
    }
  }
  return { pages, final: r, browser, otpSecret: secret, otpCodes, recoveryCodes };
}

async function exchange(realm, client, redirect, location, secret) {
  const code = new URL(location).searchParams.get('code');
  const res = await fetch(`${KC}/realms/${realm}/protocol/openid-connect/token`, {
    method: 'POST',
    body: new URLSearchParams({ grant_type: 'authorization_code', client_id: client, client_secret: secret, code, redirect_uri: redirect, code_verifier: VERIFIER }),
  });
  return { status: res.status, body: await res.json() };
}
const claims = (jwt) => JSON.parse(Buffer.from(jwt.split('.')[1], 'base64url'));

async function enrolOtp(realm = TENANT) {
  const u = await user(realm, { requiredActions: ['CONFIGURE_TOTP'] });
  const client = realm === TENANT ? 'datropix-api' : 'datropix-platform-api';
  const redirect = realm === TENANT ? API_REDIRECT : PLATFORM_REDIRECT;
  const r = await login(realm, client, redirect, u);
  assert.ok(r.final.location?.startsWith(redirect), `enrolment ended at ${r.pages.join('>')}`);
  await sleep(31_000 - (Date.now() % 30_000)); // next TOTP window, so the next login's code is fresh
  return { ...u, otpSecret: r.otpSecret, recoveryCodes: r.recoveryCodes ?? [] };
}

// ---------------------------------------------------------------- KC-8 drift ----------------------------------

// Flow executions have no alias/name: they are keyed by their authenticator or their sub-flow alias.
const keyOf = (o) => o?.clientId ?? o?.alias ?? o?.name ?? o?.username ?? o?.providerId ?? o?.authenticator ?? o?.flowAlias
  ?? o?.client ?? JSON.stringify(o);
function subsetDiff(want, have, path, out) {
  if (Array.isArray(want)) {
    if (!Array.isArray(have)) { out.push(`${path}: expected array`); return; }
    if (want.every((x) => x === null || typeof x !== 'object')) {
      const a = [...want].sort(); const b = [...have].sort();
      if (JSON.stringify(a) !== JSON.stringify(b)) out.push(`${path}: ${JSON.stringify(b)} != ${JSON.stringify(a)}`);
      return;
    }
    for (const w of want) {
      const h = have.find((x) => keyOf(x) === keyOf(w));
      if (!h) out.push(`${path}[${keyOf(w)}]: missing`); else subsetDiff(w, h, `${path}[${keyOf(w)}]`, out);
    }
    return;
  }
  if (want && typeof want === 'object') {
    if (!have || typeof have !== 'object') { out.push(`${path}: missing object`); return; }
    for (const [k, v] of Object.entries(want)) subsetDiff(v, have[k], `${path}.${k}`, out);
    return;
  }
  if (String(want) !== String(have ?? (typeof want === 'boolean' ? false : ''))) {
    out.push(`${path}: live ${JSON.stringify(have)} != file ${JSON.stringify(want)}`);
  }
}

const sorted = (a) => [...a].sort();
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
// [authenticator | sub-flow alias, requirement, config alias?] by priority — the same shape the static test pins.
const flowShape = (f) => [...(f?.authenticationExecutions ?? [])].sort((a, b) => a.priority - b.priority)
  .map((e) => [e.authenticatorFlow ? e.flowAlias : e.authenticator, e.requirement, ...(e.authenticatorConfig ? [e.authenticatorConfig] : [])]);

// Keycloak built-ins that are not in the files but kept on purpose. Their content is pinned too (closed world):
// clients, their protocol mappers, the mappers of the client scopes our clients use, and the realm-management
// role graph. Values = Keycloak 26.8.2 defaults after importing these files (re-check on every Keycloak bump).
const KEPT_CLIENTS = { [TENANT]: ['account', 'account-console', 'broker', 'realm-management'], [PLATFORM]: ['account', 'broker', 'realm-management'] };
// Mappers Keycloak adds itself to a client (kept built-ins, and the disabled security-admin-console of the files).
const KEPT_CLIENT_MAPPERS = {
  [TENANT]: { 'account-console': ['audience resolve'], 'security-admin-console': ['locale'] },
  [PLATFORM]: { 'security-admin-console': ['locale'] }, // account-console is declared (disabled) in the file: no mapper
};
const SCOPE_MAPPERS = {
  acr: ['acr loa level'],
  basic: ['auth_time', 'sub'],
  email: ['email', 'email verified'],
  'kc-admin-api': ['admin-api-audience'],
  roles: ['audience resolve', 'client roles', 'realm roles'],
};

// Everything KC-8 finds wrong, as a list of strings (empty = no drift). Shared by KC-8 and its negative tests.
async function driftReport(name) {
  const file = resolvePlaceholders(loadRealmFile(name));
  const live = await api('POST', `/realms/${name}/partial-export?exportClients=true&exportGroupsAndRoles=true`);
  const { users, components, authenticationFlows, authenticatorConfig, roles, defaultRole, smtpServer, clientScopeMappings, ...rest } = file;
  const diff = [];
  subsetDiff(rest, live, name, diff);

  // Flows: every flow of the file has EXACTLY the file's steps (extra, missing, re-ordered, re-required = drift);
  // no custom flow exists live that is not in the file; bindings are scalars in `rest` (compared above).
  const liveFlows = Object.fromEntries(live.authenticationFlows.map((f) => [f.alias, f]));
  for (const f of authenticationFlows) {
    if (!same(flowShape(liveFlows[f.alias]), flowShape(f))) diff.push(`${name}.flows[${f.alias}]: live ${JSON.stringify(flowShape(liveFlows[f.alias]))} != file ${JSON.stringify(flowShape(f))}`);
    if (liveFlows[f.alias] && liveFlows[f.alias].topLevel !== f.topLevel) diff.push(`${name}.flows[${f.alias}].topLevel`);
  }
  const fileFlowAliases = new Set(authenticationFlows.map((f) => f.alias));
  for (const f of live.authenticationFlows) if (!f.builtIn && !fileFlowAliases.has(f.alias)) diff.push(`${name}.flows[${f.alias}]: extra custom flow`);
  // Keycloak keeps configs of its built-in flows too: compare ours by alias, ignore the built-ins.
  for (const c of authenticatorConfig ?? []) subsetDiff([c], live.authenticatorConfig, `${name}.authenticatorConfig`, diff);

  // Clients: closed world, no per-client flow override, protocol mappers exact by name.
  const keep = KEPT_CLIENTS[name];
  const fileClients = Object.fromEntries(file.clients.map((c) => [c.clientId, c]));
  for (const c of live.clients) {
    if (!fileClients[c.clientId] && !keep.includes(c.clientId)) { diff.push(`${name}: unexpected client ${c.clientId}`); continue; }
    if (Object.keys(c.authenticationFlowBindingOverrides ?? {}).length) diff.push(`${name}.clients[${c.clientId}]: flow binding override ${JSON.stringify(c.authenticationFlowBindingOverrides)}`);
    const want = sorted([...(fileClients[c.clientId]?.protocolMappers ?? []).map((m) => m.name), ...(KEPT_CLIENT_MAPPERS[name][c.clientId] ?? [])]);
    const have = sorted((c.protocolMappers ?? []).map((m) => m.name));
    if (!same(have, want)) diff.push(`${name}.clients[${c.clientId}].protocolMappers: live ${JSON.stringify(have)} != ${JSON.stringify(want)}`);
    if (keep.includes(c.clientId)) {
      if (c.implicitFlowEnabled) diff.push(`${name}.clients[${c.clientId}]: implicit`);
      if (c.directAccessGrantsEnabled) diff.push(`${name}.clients[${c.clientId}]: ROPC`);
      if (c.serviceAccountsEnabled) diff.push(`${name}.clients[${c.clientId}]: service account`);
    }
  }
  // Client scopes our clients get: their mappers end up in our tokens, so they are pinned by name too.
  const liveScopes = Object.fromEntries((live.clientScopes ?? []).map((s) => [s.name, s]));
  const usedScopes = new Set(file.clients.flatMap((c) => [...(c.defaultClientScopes ?? []), ...(c.optionalClientScopes ?? [])]));
  for (const s of usedScopes) {
    const have = sorted((liveScopes[s]?.protocolMappers ?? []).map((m) => m.name));
    if (!same(have, sorted(SCOPE_MAPPERS[s] ?? ['<not pinned>']))) diff.push(`${name}.clientScopes[${s}].protocolMappers: live ${JSON.stringify(have)}`);
  }

  for (const [owner, maps] of Object.entries(clientScopeMappings ?? {})) {
    const ownerClient = await clientId(name, owner);
    for (const m of maps) {
      const c = await clientId(name, m.client);
      const got = sorted((await api('GET', `/realms/${name}/clients/${c.id}/scope-mappings/clients/${ownerClient.id}`)).map((r) => r.name));
      if (!same(got, sorted(m.roles))) diff.push(`${name}.clientScopeMappings.${owner}[${m.client}]: live ${got} != file ${m.roles}`);
    }
  }

  // Roles and groups: realm roles exact, default-role composites exact, no groups at all.
  const liveRealmRoles = live.roles?.realm ?? [];
  if (!same(sorted(liveRealmRoles.map((r) => r.name)), sorted(roles.realm.map((r) => r.name)))) diff.push(`${name}.roles.realm: live ${JSON.stringify(sorted(liveRealmRoles.map((r) => r.name)))}`);
  subsetDiff(roles.realm, liveRealmRoles, `${name}.roles`, diff);
  const norm = (c) => JSON.stringify({ realm: sorted(c?.realm ?? []), client: Object.fromEntries(Object.entries(c?.client ?? {}).sort().map(([k, v]) => [k, sorted(v)])) });
  const wantDefault = roles.realm.find((r) => r.name === defaultRole.name);
  const haveDefault = liveRealmRoles.find((r) => r.name === defaultRole.name);
  if (norm(haveDefault?.composites) !== norm(wantDefault.composites)) diff.push(`${name}.defaultRole composites: live ${norm(haveDefault?.composites)}`);
  subsetDiff(defaultRole.name, live.defaultRole?.name, `${name}.defaultRole`, diff);
  if ((live.groups ?? []).length) diff.push(`${name}.groups: live ${JSON.stringify(live.groups.map((g) => g.name))} (the baseline has none)`);
  // No realm role other than the default role is composite; no client role outside realm-management reaches it.
  for (const r of liveRealmRoles) if (r.composite && r.name !== defaultRole.name) diff.push(`${name}.roles.realm[${r.name}]: composite`);
  for (const [cid, rs] of Object.entries(live.roles?.client ?? {})) {
    if (cid === 'realm-management') continue;
    for (const r of rs) if (r.composites?.client?.['realm-management']) diff.push(`${name}.roles.client[${cid}/${r.name}]: includes realm-management roles`);
  }

  // Who holds realm-management (Keycloak admin) roles: only the service accounts of the file, only their roles.
  const rm = await clientId(name, 'realm-management');
  const allowedHolders = Object.fromEntries((users ?? []).map((u) => [u.username, new Set(u.clientRoles['realm-management'])]));
  for (const role of await api('GET', `/realms/${name}/clients/${rm.id}/roles`)) {
    const path = `/realms/${name}/clients/${rm.id}/roles/${encodeURIComponent(role.name)}`;
    for (const h of await api('GET', `${path}/users?max=100`)) {
      if (!allowedHolders[h.username]?.has(role.name)) diff.push(`${name}: user ${h.username} holds realm-management/${role.name}`);
    }
    const groups = await api('GET', `${path}/groups?max=100`);
    if (groups.length) diff.push(`${name}: group(s) ${groups.map((g) => g.name)} hold realm-management/${role.name}`);
  }

  if (smtpServer) {
    const { password, ...s } = smtpServer; // never compared or printed
    subsetDiff(s, live.smtpServer, `${name}.smtpServer`, diff);
  }
  // User profile: compare the parsed declarative config (attributes exact by name).
  const wantUp = JSON.parse(components['org.keycloak.userprofile.UserProfileProvider'][0].config['kc.user.profile.config'][0]);
  const haveUp = await api('GET', `/realms/${name}/users/profile`);
  if (!same(haveUp.attributes.map((a) => a.name), wantUp.attributes.map((a) => a.name))) diff.push(`${name}.userProfile attributes: live ${haveUp.attributes.map((a) => a.name)}`);
  subsetDiff(wantUp.attributes, haveUp.attributes, `${name}.userProfile`, diff);
  if (haveUp.unmanagedAttributePolicy !== undefined) diff.push(`${name}.userProfile.unmanagedAttributePolicy: ${haveUp.unmanagedAttributePolicy}`);

  // Service-account role mappings (effective, so composite growth shows up).
  for (const u of users ?? []) {
    const c = await clientId(name, u.serviceAccountClientId);
    const sa = await api('GET', `/realms/${name}/clients/${c.id}/service-account-user`);
    const got = (await api('GET', `/realms/${name}/users/${sa.id}/role-mappings/clients/${rm.id}/composite`)).map((r) => r.name);
    const direct = await api('GET', `/realms/${name}/users/${sa.id}/role-mappings`);
    const realmRoles = (direct.realmMappings ?? []).map((r) => r.name).filter((r) => r !== defaultRole.name);
    if (realmRoles.length) diff.push(`${u.serviceAccountClientId}: realm roles ${realmRoles}`);
    const expected = new Set(u.clientRoles['realm-management']);
    // Composite expansion: view-users implies query-users/query-groups (Keycloak built-in).
    for (const r of got) if (!expected.has(r) && !['query-groups', 'query-users'].includes(r)) diff.push(`${u.serviceAccountClientId}: unexpected realm-management role ${r}`);
    const otherClients = Object.keys(direct.clientMappings ?? {}).filter((k) => k !== 'realm-management');
    if (otherClients.length) diff.push(`${u.serviceAccountClientId}: client roles outside realm-management ${otherClients}`);
  }

  if (!same((live.identityProviders ?? []).map((i) => i.alias), (file.identityProviders ?? []).map((i) => i.alias))) diff.push(`${name}.identityProviders: live ${(live.identityProviders ?? []).map((i) => i.alias)}`);
  const enabledActions = (r) => sorted(r.requiredActions.filter((a) => a.enabled).map((a) => a.alias));
  if (!same(enabledActions(live), enabledActions(file))) diff.push(`${name}: enabled required actions live ${enabledActions(live)}`);
  return diff;
}

for (const name of [TENANT, PLATFORM]) {
  test(`KC-8 ${name}: applied realm config equals the versioned file (closed world: clients, mappers, flows, roles, groups, IdPs, actions)`, async () => {
    const diff = await driftReport(name);
    assert.deepEqual(diff, [], `${name}: drift\n${diff.join('\n')}`);
  });
}

// Negative tests: each change a reviewer made live in the #232 review must be reported (then it is undone).
async function expectDrift(label, apply, undo, pattern) {
  await apply();
  let diff;
  try {
    diff = await driftReport(TENANT);
  } finally {
    await undo();
  }
  assert.ok(diff.some((d) => pattern.test(d)), `${label}: not reported\n${diff.join('\n')}`);
  assert.deepEqual(await driftReport(TENANT), [], `${label}: not restored`);
}

test('KC-8 detects drift: realm setting (OTP code reusable)', async () => {
  // Keycloak 26.8.2 only applies OTP policy fields when the whole policy (incl. otpPolicyType) is sent.
  const before = await api('GET', `/realms/${TENANT}`);
  await expectDrift('otpPolicyCodeReusable',
    () => api('PUT', `/realms/${TENANT}`, { ...before, otpPolicyCodeReusable: true }),
    () => api('PUT', `/realms/${TENANT}`, { ...before, otpPolicyCodeReusable: false }),
    /^datropix\.otpPolicyCodeReusable: live true != file false$/);
});

test('KC-8 detects drift: an extra REQUIRED reset-otp step in the reset flow (AC-R3)', async () => {
  const flow = encodeURIComponent('datropix reset credentials');
  const find = async () => (await api('GET', `/realms/${TENANT}/authentication/flows/${flow}/executions`)).filter((e) => e.providerId === 'reset-otp');
  await expectDrift('reset-otp step',
    async () => {
      await api('POST', `/realms/${TENANT}/authentication/flows/${flow}/executions/execution`, { provider: 'reset-otp' });
      const [e] = await find();
      await api('PUT', `/realms/${TENANT}/authentication/flows/${flow}/executions`, { ...e, requirement: 'REQUIRED' });
    },
    async () => { for (const e of await find()) await api('DELETE', `/realms/${TENANT}/authentication/executions/${e.id}`); },
    /^datropix\.flows\[datropix reset credentials\]: live .*reset-otp/);
});

test('KC-8 detects drift: an extra protocol mapper on datropix-api', async () => {
  const c = await clientId(TENANT, 'datropix-api');
  const base = `/realms/${TENANT}/clients/${c.id}/protocol-mappers/models`;
  await expectDrift('extra mapper',
    () => api('POST', base, { name: 'kct-drift', protocol: 'openid-connect', protocolMapper: 'oidc-hardcoded-claim-mapper', config: { 'claim.name': 'kct', 'claim.value': 'x', 'jsonType.label': 'String', 'id.token.claim': 'true', 'access.token.claim': 'true' } }),
    async () => { for (const m of (await api('GET', base)).filter((x) => x.name === 'kct-drift')) await api('DELETE', `${base}/${m.id}`); },
    /^datropix\.clients\[datropix-api\]\.protocolMappers: live .*kct-drift/);
});

test('KC-8 detects drift: a group holding realm-management/realm-admin', async () => {
  const rm = await clientId(TENANT, 'realm-management');
  const realmAdmin = await api('GET', `/realms/${TENANT}/clients/${rm.id}/roles/realm-admin`);
  const findGroup = async () => (await api('GET', `/realms/${TENANT}/groups?search=kct-drift&exact=true`)).filter((g) => g.name === 'kct-drift');
  await expectDrift('admin group',
    async () => {
      await api('POST', `/realms/${TENANT}/groups`, { name: 'kct-drift' });
      const [g] = await findGroup();
      await api('POST', `/realms/${TENANT}/groups/${g.id}/role-mappings/clients/${rm.id}`, [realmAdmin]);
    },
    async () => { for (const g of await findGroup()) await api('DELETE', `/realms/${TENANT}/groups/${g.id}`); },
    /group\(s\) kct-drift hold realm-management\/realm-admin/);
});

// ---------------------------------------------------------------- KC-7 config ---------------------------------

test('KC-7 password policy enforced live: < 12, > 64, blacklisted, = username are refused', async () => {
  const u = await user(TENANT);
  const set = (value) => api('PUT', `/realms/${TENANT}/users/${u.id}/reset-password`, { type: 'password', value, temporary: false }, { raw: true });
  assert.equal((await set('Short-pw-1')).status, 400);
  assert.equal((await set(`A${'b'.repeat(64)}`)).status, 400);
  assert.equal((await set('Password1234')).status, 400, 'blacklist is case-insensitive');
  assert.equal((await set(u.username)).status, 400);
  assert.equal((await set(await acceptedPassword())).status, 204);
});

test('KC-7 Argon2id with at least the OWASP minimum parameters', async () => {
  const u = await user(TENANT);
  const [cred] = (await api('GET', `/realms/${TENANT}/users/${u.id}/credentials`)).filter((c) => c.type === 'password');
  const data = JSON.parse(cred.credentialData);
  const p = Object.fromEntries(Object.entries(data.additionalParameters ?? {}).map(([k, v]) => [k, Number.isNaN(Number(v[0])) ? v[0] : Number(v[0])]));
  facts.argon2 = { algorithm: data.algorithm, hashIterations: data.hashIterations, ...p };
  assert.equal(data.algorithm, 'argon2');
  assert.equal(p.type, 'id');
  // OWASP Password Storage Cheat Sheet: m=7168 KiB/t=5 ... m=47104/t=1 (all p=1): memory x iterations >= 35840.
  assert.ok(p.memory * data.hashIterations >= 7168 * 5, `argon2 m*t too low: ${p.memory}*${data.hashIterations}`);
  assert.ok(p.memory >= 7168);
  assert.ok(p.hashLength >= 32);
});

test('KC-7 ROPC, implicit, client-credentials refused on the login clients; PKCE and exact redirect required', async () => {
  for (const [realm, cid] of [[TENANT, 'datropix-api'], [PLATFORM, 'datropix-platform-api']]) {
    const secret = await clientSecret(realm, cid);
    for (const grant of [{ grant_type: 'password', username: 'x', password: 'y' }, { grant_type: 'client_credentials' }]) {
      const res = await fetch(`${KC}/realms/${realm}/protocol/openid-connect/token`, { method: 'POST', body: new URLSearchParams({ client_id: cid, client_secret: secret, ...grant }) });
      assert.ok([400, 401].includes(res.status), `${realm}/${cid} ${grant.grant_type}: ${res.status}`);
      assert.match((await res.json()).error, /unauthorized_client|invalid_grant|invalid_client/);
    }
    const redirect = realm === TENANT ? API_REDIRECT : PLATFORM_REDIRECT;
    const b = new Browser();
    const implicit = await b.req(authUrl(realm, cid, redirect, { response_type: 'token' }));
    assert.match(implicit.location ?? '', /error=unsupported_response_type|error=unauthorized_client/, 'implicit refused');
    const noPkce = new URL(authUrl(realm, cid, redirect));
    noPkce.searchParams.delete('code_challenge'); noPkce.searchParams.delete('code_challenge_method');
    const r2 = await b.req(noPkce.href);
    assert.match(r2.location ?? '', /error=invalid_request/, 'PKCE required');
    const plain = await b.req(authUrl(realm, cid, redirect, { code_challenge_method: 'plain' }));
    assert.match(plain.location ?? '', /error=invalid_request/, 'PKCE S256 only');
    for (const bad of [`${redirect}/x`, `${redirect}?x=1`, 'http://evil.invalid/cb']) {
      const r3 = await b.req(authUrl(realm, cid, bad));
      assert.equal(r3.status, 400, `redirect ${bad} must be refused`);
    }
  }
});

test('KC-7 every client in both realms: no implicit, no ROPC (live)', async () => {
  for (const realm of [TENANT, PLATFORM]) {
    for (const c of await api('GET', `/realms/${realm}/clients`)) {
      assert.equal(c.implicitFlowEnabled, false, `${realm}/${c.clientId}`);
      assert.equal(c.directAccessGrantsEnabled, false, `${realm}/${c.clientId}`);
    }
  }
});

test('KC-7 self-registration off; anonymous client registration refused', async () => {
  for (const realm of [TENANT, PLATFORM]) {
    const b = new Browser();
    const reg = await b.req(`${KC}/realms/${realm}/protocol/openid-connect/registrations?client_id=account-console&response_type=code&redirect_uri=x`);
    assert.ok(!/name="password-confirm"/.test(reg.body), `${realm}: registration form shown`);
    const dyn = await fetch(`${KC}/realms/${realm}/clients-registrations/openid-connect`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ redirect_uris: ['http://evil.invalid/cb'] }) });
    assert.ok([401, 403].includes(dyn.status), `${realm}: anonymous DCR ${dyn.status}`);
  }
});

test('KC-7 impersonation off', async () => {
  const u = await user(TENANT);
  const r = await api('POST', `/realms/${TENANT}/users/${u.id}/impersonation`, undefined, { raw: true });
  assert.ok([403, 404, 501].includes(r.status), `impersonation answered ${r.status}`);
  const si = await api('GET', '/serverinfo');
  assert.equal(si.features.find((f) => f.name === 'IMPERSONATION').enabled, false);
});

test('KC-7 security headers on the login pages (CSP frame-ancestors, Referrer-Policy, nosniff)', async () => {
  for (const [realm, cid, redirect] of [[TENANT, 'datropix-api', API_REDIRECT], [PLATFORM, 'datropix-platform-api', PLATFORM_REDIRECT]]) {
    const r = await new Browser().go(authUrl(realm, cid, redirect));
    assert.equal(r.status, 200);
    assert.equal(r.headers.get('referrer-policy'), 'no-referrer');
    const csp = r.headers.get('content-security-policy') ?? '';
    assert.match(csp, /frame-ancestors '(self|none)'/);
    // The 302 after the login POST goes to the app callback: form-action must allow exactly that origin (Chromium).
    const formAction = csp.split(';').map((s) => s.trim()).filter((s) => s.startsWith('form-action '));
    assert.deepEqual(formAction, [`form-action 'self' ${new URL(redirect).origin}`], `${realm}: form-action`);
    assert.equal(r.headers.get('x-content-type-options'), 'nosniff');
    assert.match(r.headers.get('x-frame-options') ?? '', /SAMEORIGIN|DENY/);
  }
});

test('KC-7 generic login answer: unknown user and wrong password look the same (timing recorded)', async () => {
  const u = await user(TENANT);
  const attempt = async (username) => {
    const b = new Browser();
    const page = await b.go(authUrl(TENANT, 'datropix-api', API_REDIRECT));
    const t0 = performance.now();
    const r = await b.go(formAction(page.body), { method: 'POST', form: { username, password: 'Wrong-password-123' } });
    return { ms: performance.now() - t0, text: errorText(r.body), status: r.status };
  };
  const known = []; const unknown = [];
  for (let i = 0; i < 3; i++) { known.push(await attempt(u.username)); unknown.push(await attempt(`nobody-${i}-x`)); }
  await api('DELETE', `/realms/${TENANT}/attack-detection/brute-force/users/${u.id}`).catch(() => {});
  assert.equal(known[0].status, unknown[0].status);
  assert.equal(known[0].text, unknown[0].text, 'same error text');
  assert.ok(known[0].text.length > 0);
  const med = (a) => a.map((x) => x.ms).sort((x, y) => x - y)[1];
  facts.loginTimingMs = { knownMedian: Math.round(med(known)), unknownMedian: Math.round(med(unknown)) };
  assert.ok(Math.abs(med(known) - med(unknown)) < 500, `timing gap ${JSON.stringify(facts.loginTimingMs)}`);
});

test('KC-7 brute force: 5 failures lock the account temporarily (also for the right password), event recorded', async () => {
  const u = await user(TENANT);
  for (let i = 0; i < 5; i++) {
    const b = new Browser();
    const page = await b.go(authUrl(TENANT, 'datropix-api', API_REDIRECT));
    await b.go(formAction(page.body), { method: 'POST', form: { username: u.username, password: `Wrong-password-${i}xx` } });
    await sleep(1100); // slower than quickLoginCheck, so only the failure counter applies
  }
  const status = await api('GET', `/realms/${TENANT}/attack-detection/brute-force/users/${u.id}`);
  assert.equal(status.disabled, true, 'locked after 5 failures');
  const r = await login(TENANT, 'datropix-api', API_REDIRECT, u);
  assert.ok(!r.final.location?.startsWith(API_REDIRECT), 'right password refused while locked');
  const user1 = await api('GET', `/realms/${TENANT}/users/${u.id}`);
  assert.equal(user1.enabled, true, 'temporary lockout never disables the account permanently');
  const ev = await api('GET', `/realms/${TENANT}/events?user=${u.id}&max=50`);
  facts.lockoutEventTypes = [...new Set(ev.map((e) => e.type))].sort();
  await api('DELETE', `/realms/${TENANT}/attack-detection/brute-force/users/${u.id}`);
});

test('KC-7 e-mail and username cannot be changed by the user (account API)', async () => {
  const u = await user(TENANT);
  const b = new Browser();
  const r = await login(TENANT, 'account-console', `${KC}/realms/${TENANT}/account/`, u, { browser: b });
  assert.ok(r.final.location?.includes('code='), `account-console login: ${r.pages.join('>')}`);
  const code = new URL(r.final.location.replace('#', '?')).searchParams.get('code');
  const tok = await (await fetch(`${KC}/realms/${TENANT}/protocol/openid-connect/token`, { method: 'POST', body: new URLSearchParams({ grant_type: 'authorization_code', client_id: 'account-console', code, redirect_uri: `${KC}/realms/${TENANT}/account/`, code_verifier: VERIFIER }) })).json();
  assert.ok(tok.access_token, 'account token');
  const h = { authorization: `Bearer ${tok.access_token}`, 'content-type': 'application/json', accept: 'application/json' };
  const me = await (await fetch(`${KC}/realms/${TENANT}/account/`, { headers: h })).json();
  for (const change of [{ email: 'changed@kct.datropix.invalid' }, { username: 'changed-name' }]) {
    const res = await fetch(`${KC}/realms/${TENANT}/account/`, { method: 'POST', headers: h, body: JSON.stringify({ ...me, ...change }) });
    const after1 = await api('GET', `/realms/${TENANT}/users/${u.id}`);
    assert.equal(after1.email, `${u.username}@kct.datropix.invalid`, `email unchanged (HTTP ${res.status})`);
    assert.equal(after1.username, u.username, 'username unchanged');
  }
});

const endedAt = (r) => `${r.pages.join('>')} ${errorText(r.final.body) || (/<title>([^<]*)/.exec(r.final.body ?? '')?.[1] ?? '')}`;

test('KC-7 OTP (T-0139): one OTP prompt per sign-in and acr loa2 from it; a used code is refused; loa1 still asks OTP; re-auth asks fresh factors once', async () => {
  const u = await enrolOtp();
  const secret = await clientSecret(TENANT, 'datropix-api');
  // Start r1 early in a TOTP window, so r2 below is still inside the look-around window of r1's code.
  await freshTotpWindow();
  // What our API asks at every sign-in (T-0139): loa2. The OTP asked inside level 1 counts for level 2 of the SAME
  // authentication, so a company that needs MFA gets its level without a second round trip (finding L3).
  const r1 = await login(TENANT, 'datropix-api', API_REDIRECT, u, { otpSecret: u.otpSecret, acr: 'loa2' });
  assert.deepEqual(r1.pages.filter((p) => p !== 'other'), ['login', 'otp'], 'one OTP prompt for an enrolled user');
  assert.equal(r1.otpCodes.length, 1);
  assert.ok(r1.final.location?.startsWith(API_REDIRECT), `sign-in ended on a page: ${endedAt(r1)}`);
  const t1 = await exchange(TENANT, 'datropix-api', API_REDIRECT, r1.final.location, secret);
  assert.equal(t1.status, 200);
  assert.equal(claims(t1.body.id_token).acr, 'loa2', 'the OTP of this sign-in reaches loa2');
  assert.equal(t1.body.refresh_token, undefined, 'no refresh token for the BFF client');
  // The EXACT code r1 used, replayed in a fresh browser (never a recomputed one, which could be the next,
  // still unused code if r1 ran late in its window — the #232 flake): refused.
  const r2 = await login(TENANT, 'datropix-api', API_REDIRECT, u, { otpSecret: u.otpSecret, otpCode: r1.otpCodes[0], acr: 'loa2' });
  assert.ok(r2.pages.includes('otp-error'), `reused code must be refused: ${r2.pages.join('>')}`);
  assert.ok(!r2.final.location?.startsWith(API_REDIRECT), 'reused code must not log in');
  // Asking only loa1 (our API never does): the user's OTP is still asked (level 1 keeps it).
  await sleep(31_000 - (Date.now() % 30_000));
  const r3 = await login(TENANT, 'datropix-api', API_REDIRECT, u, { otpSecret: u.otpSecret, acr: 'loa1' });
  assert.deepEqual(r3.pages.filter((p) => p !== 'other'), ['login', 'otp'], 'loa1 still asks OTP of an enrolled user');
  const t3 = await exchange(TENANT, 'datropix-api', API_REDIRECT, r3.final.location, secret);
  facts.acrAtLoa1ForOtpUser = claims(t3.body.id_token).acr;
  // Re-auth for a company that needs MFA, in the SAME browser (live SSO session): prompt=login + max_age=0 asks
  // the password and the OTP again, the OTP once, and reaches loa2-required.
  await sleep(31_000 - (Date.now() % 30_000));
  const r4 = await login(TENANT, 'datropix-api', API_REDIRECT, u, {
    browser: r3.browser, otpSecret: u.otpSecret, acr: 'loa2-required', extra: { prompt: 'login', max_age: '0' },
  });
  const kinds = r4.pages.filter((p) => p !== 'other');
  assert.ok(['login', 'password'].includes(kinds[0]), `re-auth asks the password first: ${kinds.join('>')}`);
  assert.deepEqual(kinds.slice(1), ['otp'], `re-auth asks the OTP exactly once: ${kinds.join('>')}`);
  assert.ok(r4.final.location?.startsWith(API_REDIRECT), `re-auth ended on a page: ${endedAt(r4)}`);
  const t4 = await exchange(TENANT, 'datropix-api', API_REDIRECT, r4.final.location, secret);
  const idt = claims(t4.body.id_token);
  assert.equal(idt.acr, 'loa2-required');
  assert.ok(idt.auth_time && idt.sid, 'auth_time and sid present');
  facts.otpUserEvents = [...new Set((await api('GET', `/realms/${TENANT}/events?user=${u.id}&max=100`)).map((e) => e.type))].sort();
});

test('KC-7 LoA (T-0139): password-only user asking loa2 gets loa1 without OTP or enrolment; loa2-required forces enrolment', async () => {
  const u = await user(TENANT);
  const secret = await clientSecret(TENANT, 'datropix-api');
  const r1 = await login(TENANT, 'datropix-api', API_REDIRECT, u, { acr: 'loa2' });
  assert.deepEqual(r1.pages.filter((p) => p !== 'other'), ['login'], 'no OTP page, no enrolment at loa2');
  const t1 = await exchange(TENANT, 'datropix-api', API_REDIRECT, r1.final.location, secret);
  assert.equal(claims(t1.body.id_token).acr, 'loa1', 'loa2 is never granted without a second factor');
  // Step-up from the existing SSO session (company that needs MFA): OTP enrolment is required, then loa2-required.
  const r2 = await login(TENANT, 'datropix-api', API_REDIRECT, u, { browser: r1.browser, acr: 'loa2-required' });
  assert.ok(r2.pages.includes('configure-totp'), `loa2-required without OTP must enrol: ${r2.pages.join('>')}`);
  assert.ok(r2.final.location?.startsWith(API_REDIRECT), `enrolment ended on a page: ${endedAt(r2)}`);
  const t2 = await exchange(TENANT, 'datropix-api', API_REDIRECT, r2.final.location, secret);
  assert.equal(claims(t2.body.id_token).acr, 'loa2-required');
});

// ---- Levels with an existing Keycloak session (T-0139 regression checks R1–R8). Every request must end with a
// code (never an error page), and an MFA acr only ever follows a factor page of the same request (or level 3
// stored by the same session, R6).
const factorPages = ['otp', 'configure-totp', 'recovery-input'];
const kindsOf = (r) => r.pages.filter((p) => p !== 'other');
const MFA = ['loa2', 'loa2-required'];
async function acrOf(r) {
  assert.ok(r.final.location?.startsWith(API_REDIRECT), `request must end with a code: ${endedAt(r)} (HTTP ${r.final.status})`);
  const t = await exchange(TENANT, 'datropix-api', API_REDIRECT, r.final.location, await clientSecret(TENANT, 'datropix-api'));
  assert.equal(t.status, 200);
  return claims(t.body.id_token).acr;
}
const nextTotpWindow = () => sleep(31_000 - (Date.now() % 30_000));
let levelOneSession; // { browser, user } from R2, reused by R5/R6

test('KC-7 levels R1: loa2 again in the same browser after a fresh loa2 sign-in gives loa1, no page', async () => {
  const u = await enrolOtp();
  await freshTotpWindow();
  const r1 = await login(TENANT, 'datropix-api', API_REDIRECT, u, { otpSecret: u.otpSecret, acr: 'loa2', extra: { prompt: 'login', max_age: '0' } });
  assert.deepEqual(kindsOf(r1), ['login', 'otp']);
  assert.equal(await acrOf(r1), 'loa2');
  const r2 = await login(TENANT, 'datropix-api', API_REDIRECT, u, { browser: r1.browser, otpSecret: u.otpSecret, acr: 'loa2' });
  assert.deepEqual(kindsOf(r2), [], 'no page with the existing session');
  assert.equal(await acrOf(r2), 'loa1');
});

test('KC-7 levels R2: loa2 in the same browser after a loa1 sign-in gives loa1, no page', async () => {
  const u = await enrolOtp();
  await freshTotpWindow();
  const r1 = await login(TENANT, 'datropix-api', API_REDIRECT, u, { otpSecret: u.otpSecret, acr: 'loa1' });
  assert.deepEqual(kindsOf(r1), ['login', 'otp']);
  assert.equal(await acrOf(r1), 'loa1');
  const r2 = await login(TENANT, 'datropix-api', API_REDIRECT, u, { browser: r1.browser, otpSecret: u.otpSecret, acr: 'loa2' });
  assert.deepEqual(kindsOf(r2), [], 'no page with the existing session');
  assert.equal(await acrOf(r2), 'loa1');
  levelOneSession = { browser: r1.browser, user: u };
});

test('KC-7 levels R3: password-only user, loa2 and "loa2 loa2-required", fresh and with a session', async () => {
  const u = await user(TENANT);
  const r1 = await login(TENANT, 'datropix-api', API_REDIRECT, u, { acr: 'loa2', extra: { prompt: 'login' } });
  assert.deepEqual(kindsOf(r1), ['login'], 'no OTP page, no enrolment');
  assert.equal(await acrOf(r1), 'loa1');
  const u2 = await user(TENANT);
  const r2 = await login(TENANT, 'datropix-api', API_REDIRECT, u2, { acr: 'loa2 loa2-required', extra: { prompt: 'login' } });
  const r3 = await login(TENANT, 'datropix-api', API_REDIRECT, u, { browser: r1.browser, acr: 'loa2 loa2-required' });
  for (const [name, r] of [['fresh', r2], ['session', r3]]) {
    const acr = await acrOf(r);
    facts[`levelsR3_${name}`] = { pages: kindsOf(r), acr };
    if (MFA.includes(acr)) assert.ok(kindsOf(r).some((p) => factorPages.includes(p)), `${name}: ${acr} after ${kindsOf(r).join('>')}`);
  }
});

test('KC-7 levels R4: a recovery code at a loa2 sign-in gives loa2; the same code is refused the second time', async () => {
  const u = await enrolOtp();
  assert.ok(u.recoveryCodes.length > 0, 'recovery codes shown at enrolment');
  const r1 = await login(TENANT, 'datropix-api', API_REDIRECT, u, { acr: 'loa2', recovery: u.recoveryCodes[0] });
  assert.ok(kindsOf(r1).includes('recovery-input'), kindsOf(r1).join('>'));
  assert.equal(await acrOf(r1), 'loa2');
  const r2 = await login(TENANT, 'datropix-api', API_REDIRECT, u, { acr: 'loa2', recovery: u.recoveryCodes[0] });
  assert.ok(!r2.final.location?.startsWith(API_REDIRECT), `a used recovery code must not sign in: ${endedAt(r2)}`);
});

test('KC-7 levels R5 + R6: loa2-required from a level-1 session asks one OTP; loa2 afterwards ends with a code', async () => {
  if (!levelOneSession) {
    const u = await enrolOtp();
    await freshTotpWindow();
    const s = await login(TENANT, 'datropix-api', API_REDIRECT, u, { otpSecret: u.otpSecret, acr: 'loa1' });
    assert.equal(await acrOf(s), 'loa1');
    levelOneSession = { browser: s.browser, user: u };
  }
  const { browser, user: u } = levelOneSession;
  await nextTotpWindow();
  const r1 = await login(TENANT, 'datropix-api', API_REDIRECT, u, { browser, otpSecret: u.otpSecret, acr: 'loa2-required' });
  assert.deepEqual(kindsOf(r1), ['otp'], 'exactly one OTP page');
  assert.equal(await acrOf(r1), 'loa2-required');
  // R6: level 3 is kept by this session (max age 10 h), so loa2 is answered from it without a page (documented).
  const r2 = await login(TENANT, 'datropix-api', API_REDIRECT, u, { browser, otpSecret: u.otpSecret, acr: 'loa2' });
  facts.levelsR6 = { pages: kindsOf(r2), acr: await acrOf(r2) };
  // Password-only user with a session: loa2-required makes them enrol, then loa2-required.
  const p = await user(TENANT);
  const s = await login(TENANT, 'datropix-api', API_REDIRECT, p, { acr: 'loa2' });
  assert.equal(await acrOf(s), 'loa1');
  const pr = await login(TENANT, 'datropix-api', API_REDIRECT, p, { browser: s.browser, acr: 'loa2-required' });
  assert.ok(kindsOf(pr).includes('configure-totp'), kindsOf(pr).join('>'));
  assert.equal(await acrOf(pr), 'loa2-required');
});

test('KC-7 levels R7: 5 wrong OTPs at a loa2 sign-in lock the account temporarily', async () => {
  const u = await enrolOtp();
  const b = new Browser();
  let r = await b.go(authUrl(TENANT, 'datropix-api', API_REDIRECT, { acr_values: 'loa2' }), { stopAt: API_REDIRECT });
  r = await b.go(formAction(r.body), { method: 'POST', form: { ...formFields(r.body), username: u.username, password: u.password }, stopAt: API_REDIRECT });
  assert.equal(pageKind(r.body), 'otp');
  const wrong = String((Number(totp(u.otpSecret)) + 500_000) % 1_000_000).padStart(6, '0');
  for (let i = 0; i < 5 && r.status === 200 && formAction(r.body); i++) {
    r = await b.go(formAction(r.body), { method: 'POST', form: { ...formFields(r.body), otp: wrong }, stopAt: API_REDIRECT });
  }
  const status = await api('GET', `/realms/${TENANT}/attack-detection/brute-force/users/${u.id}`);
  assert.equal(status.disabled, true, 'temporarily locked');
  await nextTotpWindow();
  const r2 = await login(TENANT, 'datropix-api', API_REDIRECT, u, { otpSecret: u.otpSecret, acr: 'loa2' });
  assert.ok(!r2.final.location?.startsWith(API_REDIRECT), `locked user must not sign in: ${endedAt(r2)}`);
  await api('DELETE', `/realms/${TENANT}/attack-detection/brute-force/users/${u.id}`);
});

test('KC-7 levels R8: acr values outside the map never give an MFA acr without a factor page', async () => {
  for (const acr of ['loa3', 'gold']) {
    const p = await user(TENANT);
    const r1 = await login(TENANT, 'datropix-api', API_REDIRECT, p, { acr });
    const r2 = await login(TENANT, 'datropix-api', API_REDIRECT, p, { browser: r1.browser, acr });
    for (const r of [r1, r2]) {
      const got = await acrOf(r);
      if (MFA.includes(got)) assert.ok(kindsOf(r).some((k) => factorPages.includes(k)), `${acr}: ${got} after ${kindsOf(r).join('>')}`);
    }
  }
  const u = await enrolOtp();
  await freshTotpWindow();
  const s = await login(TENANT, 'datropix-api', API_REDIRECT, u, { otpSecret: u.otpSecret, acr: 'loa1' });
  assert.equal(await acrOf(s), 'loa1');
  const r = await login(TENANT, 'datropix-api', API_REDIRECT, u, { browser: s.browser, otpSecret: u.otpSecret, acr: 'loa3' });
  const got = await acrOf(r);
  if (MFA.includes(got)) assert.ok(kindsOf(r).some((k) => factorPages.includes(k)), `loa3 with a session: ${got} after ${kindsOf(r).join('>')}`);
});

test('KC-7 no offline or refresh token for the login clients, even when offline_access is asked for', async () => {
  // Keycloak's import always adds offline_access to the default role; the login clients must still never issue one.
  for (const [realm, cid, redirect] of [[TENANT, 'datropix-api', API_REDIRECT], [PLATFORM, 'datropix-platform-api', PLATFORM_REDIRECT]]) {
    // 26.8.2 refuses the request before the login page (error=invalid_scope): the scope is not on the client.
    const asked = await new Browser().req(authUrl(realm, cid, redirect, { scope: 'openid offline_access' }));
    facts[`offlineAccessRequest_${realm}`] = new URL(asked.location ?? 'x:/').searchParams.get('error') ?? `HTTP ${asked.status}`;
    assert.match(asked.location ?? '', /^[^?]+\?(.*&)?error=invalid_scope/, `${realm}: offline_access must be refused`);
    // A normal login: still no refresh token and no realm roles (offline_access sits in the default role).
    const u = realm === TENANT ? await user(TENANT) : await enrolOtp(PLATFORM);
    const r = await login(realm, cid, redirect, u, { otpSecret: u.otpSecret });
    assert.ok(r.final.location?.startsWith(redirect), `${realm}: ${r.pages.join('>')}`);
    const t = await exchange(realm, cid, redirect, r.final.location, await clientSecret(realm, cid));
    assert.equal(t.status, 200);
    assert.equal(t.body.refresh_token, undefined, `${realm}: refresh/offline token issued`);
    assert.doesNotMatch(t.body.scope ?? '', /offline_access/);
    assert.equal(claims(t.body.access_token).realm_access, undefined, `${realm}: realm roles leak into the access token`);
  }
});

test('KC-7 password reset: generic answer, link TTL <= 30 min, OTP kept; back-channel logout observed', async () => {
  const u = await enrolOtp();
  const secret = await clientSecret(TENANT, 'datropix-api');
  // A session at our client, so back-channel logout has something to end.
  const hits = [];
  const srv = createServer((req, res) => { let b = ''; req.on('data', (c) => { b += c; }); req.on('end', () => { hits.push({ path: req.url, body: b.slice(0, 20) }); res.end(); }); });
  await new Promise((r) => srv.listen(Number(STACK.receiverPort), '0.0.0.0', r));
  try {
    const s = await login(TENANT, 'datropix-api', API_REDIRECT, u, { otpSecret: u.otpSecret });
    await exchange(TENANT, 'datropix-api', API_REDIRECT, s.final.location, secret);
    await fetch(`${MAILPIT}/api/v1/messages`, { method: 'DELETE' });
    const ask = async (who) => {
      const b = new Browser();
      const page = await b.go(authUrl(TENANT, 'datropix-api', API_REDIRECT));
      const resetLink = /href="([^"]*login-actions\/reset-credentials[^"]*)"/.exec(page.body)?.[1]?.replace(/&amp;/g, '&');
      assert.ok(resetLink, 'reset link on the login page');
      const form = await b.go(new URL(resetLink, KC).href);
      const r = await b.go(formAction(form.body), { method: 'POST', form: { username: who } });
      return { text: r.body.replace(/\s+/g, ' ').match(/kc-feedback-text[^>]*>([^<]*)/)?.[1] ?? errorText(r.body), status: r.status, kind: pageKind(r.body) };
    };
    const known = await ask(u.username);
    const unknown = await ask('nobody-reset-x');
    assert.equal(known.status, unknown.status);
    assert.equal(known.kind, unknown.kind);
    assert.equal(known.text, unknown.text, 'same reset answer for known and unknown');
    await sleep(1500);
    const msgs = (await (await fetch(`${MAILPIT}/api/v1/messages`)).json()).messages;
    assert.equal(msgs.length, 1, 'mail only for the known user');
    assert.equal(msgs[0].To[0].Address, `${u.username}@kct.datropix.invalid`, 'mail to the address on record');
    const text = (await (await fetch(`${MAILPIT}/api/v1/message/${msgs[0].ID}`)).json()).Text;
    const m = /(https?:\/\/\S+login-actions\/(?:action-token|reset-credentials)\?\S+)/.exec(text);
    assert.ok(m, 'reset link in the mail text');
    const link = m[1].replace(/&amp;/g, '&');
    const key = new URL(link).searchParams.get('key');
    const tokenClaims = claims(key);
    facts.resetActionTokenTtlSeconds = tokenClaims.exp - tokenClaims.iat;
    assert.ok(tokenClaims.exp - tokenClaims.iat <= 1800);
    // Complete the reset in a fresh browser.
    const b = new Browser();
    let r = await b.go(link);
    if (pageKind(r.body) !== 'update-password' && formAction(r.body)) r = await b.go(formAction(r.body), { method: 'POST', form: formFields(r.body) });
    assert.equal(pageKind(r.body), 'update-password', 'reset link leads to the new-password form');
    const f = formFields(r.body);
    facts.resetLogoutSessionsCheckbox = 'logout-sessions' in f ? 'present (default on)' : 'absent';
    const newPw = await acceptedPassword();
    r = await b.go(formAction(r.body), { method: 'POST', form: { ...f, 'password-new': newPw, 'password-confirm': newPw } });
    await sleep(2000);
    const creds = (await api('GET', `/realms/${TENANT}/users/${u.id}/credentials`)).map((c) => c.type).sort();
    assert.ok(creds.includes('otp'), `reset kept OTP: ${creds}`);
    facts.backchannelOnReset = { posts: hits.length, paths: hits.map((h) => h.path) };
    facts.resetEvents = [...new Set((await api('GET', `/realms/${TENANT}/events?user=${u.id}&max=100`)).map((e) => e.type))].sort();
    const sessions = await api('GET', `/realms/${TENANT}/users/${u.id}/sessions`);
    facts.keycloakSessionsAfterReset = sessions.length;
  } finally {
    srv.close();
  }
});

test('KC-7 factor removal and password change from the account console need a login <= 5 min old', async () => {
  const actions = await api('GET', `/realms/${TENANT}/authentication/required-actions`);
  for (const alias of ['delete_credential', 'UPDATE_PASSWORD', 'CONFIGURE_TOTP']) {
    const a = actions.find((x) => x.alias === alias);
    assert.equal(a.enabled, true);
    // No fallback: an HTTP error or a missing value fails the test. (Keycloak's own default is 300 s when the
    // config is absent, but the baseline sets it explicitly so an unreadable config can never pass silently.)
    const cfg = await api('GET', `/realms/${TENANT}/authentication/required-actions/${alias}/config`);
    const age = Number(cfg?.config?.max_auth_age);
    assert.ok(Number.isFinite(age) && age > 0 && age <= 300, `${alias} max_auth_age = ${cfg?.config?.max_auth_age}`);
  }
});

test('KC-7 trust-e-mail off and our first-broker-login flow on every IdP (live)', async () => {
  for (const realm of [TENANT, PLATFORM]) {
    const r = await api('GET', `/realms/${realm}`);
    for (const idp of await api('GET', `/realms/${realm}/identity-provider/instances`)) {
      assert.equal(idp.trustEmail, false, idp.alias);
      assert.equal(idp.firstBrokerLoginFlowAlias, r.firstBrokerLoginFlow, idp.alias);
    }
  }
});

test('KC-7 events: user + admin events on, admin without representations, expiry >= 7 days', async () => {
  for (const realm of [TENANT, PLATFORM]) {
    const c = await api('GET', `/realms/${realm}/events/config`);
    assert.equal(c.eventsEnabled, true);
    assert.ok(c.eventsExpiration >= 604800);
    assert.equal(c.adminEventsEnabled, true);
    assert.equal(c.adminEventsDetailsEnabled, false);
  }
});

// ---------------------------------------------------------------- KC-10 (baseline part) + facts ----------------

test('KC-10 baseline: provisioning = users only, events-reader = events only, login client has no service account', async () => {
  const token = async (cid) => {
    const res = await fetch(`${KC}/realms/${TENANT}/protocol/openid-connect/token`, { method: 'POST', body: new URLSearchParams({ grant_type: 'client_credentials', client_id: cid, client_secret: await clientSecret(TENANT, cid) }) });
    return (await res.json()).access_token;
  };
  const prov = await token('datropix-provisioning');
  const ev = await token('datropix-events-reader');
  const st = async (t, m, p, b) => (await api(m, p, b, { token: t, raw: true })).status;
  assert.equal(await st(prov, 'GET', `/realms/${TENANT}/users?max=1`), 200);
  assert.equal(await st(prov, 'GET', `/realms/${TENANT}/events?max=1`), 403);
  assert.equal(await st(prov, 'GET', `/realms/${TENANT}/clients`), 403);
  assert.equal(await st(prov, 'PUT', `/realms/${TENANT}`, { otpPolicyCodeReusable: true }), 403);
  assert.equal(await st(prov, 'GET', `/realms/${PLATFORM}/users?max=1`), 403, 'no rights in the platform realm');
  assert.equal(await st(ev, 'GET', `/realms/${TENANT}/events?max=1`), 200);
  assert.equal(await st(ev, 'GET', `/realms/${TENANT}/admin-events?max=1`), 200);
  assert.equal(await st(ev, 'GET', `/realms/${TENANT}/users?max=1`), 403);
  // Residual R3, verified on 26.8.2: manage-users also allows credential writes. Recorded, not asserted as safe.
  const u = await user(TENANT);
  facts.provisioningCanResetPassword = (await st(prov, 'PUT', `/realms/${TENANT}/users/${u.id}/reset-password`, { type: 'password', value: await acceptedPassword(), temporary: false })) === 204;
  const lc = await fetch(`${KC}/realms/${TENANT}/protocol/openid-connect/token`, { method: 'POST', body: new URLSearchParams({ grant_type: 'client_credentials', client_id: 'datropix-api', client_secret: await clientSecret(TENANT, 'datropix-api') }) });
  assert.ok([400, 401].includes(lc.status), 'login client has no service account');
});

// ADR-0017 D4.5 (issue 2026-12-26 invite redirect): the API sends the invite with the provisioning token,
// client_id = datropix-invite, redirect = {web origin}/invite/accept?token=…, lifespan 48 h.
test('KC-7 invite e-mail (D4.5): accepted on datropix-invite with the invite redirect, refused elsewhere; link ends at the invite page', async () => {
  const INVITE_CLIENT = 'datropix-invite';
  const ORIGIN = 'http://localhost:5173';
  const inviteRedirect = `${ORIGIN}/invite/accept?token=kct-${Date.now().toString(36)}`;
  const tok = await fetch(`${KC}/realms/${TENANT}/protocol/openid-connect/token`, { method: 'POST', body: new URLSearchParams({ grant_type: 'client_credentials', client_id: 'datropix-provisioning', client_secret: await clientSecret(TENANT, 'datropix-provisioning') }) });
  const prov = (await tok.json()).access_token;
  const u = await user(TENANT);
  const send = async (client, redirect) => {
    const q = new URLSearchParams({ client_id: client, redirect_uri: redirect, lifespan: '172800' });
    return (await api('PUT', `/realms/${TENANT}/users/${u.id}/execute-actions-email?${q}`, ['UPDATE_PASSWORD'], { token: prov, raw: true })).status;
  };
  await fetch(`${MAILPIT}/api/v1/messages`, { method: 'DELETE' });
  // Refused: the login client keeps its one exact redirect; other origins / paths on the invite client.
  for (const [client, redirect] of [
    ['datropix-api', inviteRedirect],
    [INVITE_CLIENT, `http://evil.invalid/invite/accept?token=x`],
    [INVITE_CLIENT, `http://localhost:5174/invite/accept?token=x`],
    [INVITE_CLIENT, `${ORIGIN}/auth/callback?code=x`],
    [INVITE_CLIENT, `${ORIGIN}/invite/other?token=x`],
  ]) {
    assert.equal(await send(client, redirect), 400, `${client} ${redirect} must be refused`);
  }
  assert.equal(await send(INVITE_CLIENT, inviteRedirect), 204, 'the invite redirect is accepted');
  await sleep(1500);
  const msgs = (await (await fetch(`${MAILPIT}/api/v1/messages`)).json()).messages;
  assert.equal(msgs.length, 1, 'one mail: only the accepted call sent one');
  assert.equal(msgs[0].To[0].Address, `${u.username}@kct.datropix.invalid`);
  const text = (await (await fetch(`${MAILPIT}/api/v1/message/${msgs[0].ID}`)).json()).Text;
  const m = /(https?:\/\/\S+login-actions\/action-token\?\S+)/.exec(text);
  assert.ok(m, 'action link in the mail text');
  const link = m[1].replace(/&amp;/g, '&');
  const c = claims(new URL(link).searchParams.get('key'));
  assert.ok(Math.abs(c.exp - c.iat - 172800) <= 1, `lifespan 48 h (= the user_invites limit): ${c.exp - c.iat} s`);
  assert.equal(c.azp, INVITE_CLIENT);
  facts.inviteActionTokenRedirectClaim = c.reduri === inviteRedirect ? 'reduri = invite redirect' : `reduri ${JSON.stringify(c.reduri)}`;
  // Complete the action in a fresh browser: it must end at the invite page (redirect or "back to application" link).
  const b = new Browser();
  let r = await b.go(link, { stopAt: ORIGIN });
  for (let i = 0; i < 3 && r.status === 200 && pageKind(r.body) !== 'update-password'; i++) {
    const next = /href="([^"]*login-actions\/action-token[^"]*)"/.exec(r.body)?.[1]?.replace(/&amp;/g, '&');
    if (next) r = await b.go(new URL(next, KC).href, { stopAt: ORIGIN });
    else if (formAction(r.body)) r = await b.go(formAction(r.body), { method: 'POST', form: formFields(r.body), stopAt: ORIGIN });
    else break;
  }
  assert.equal(pageKind(r.body), 'update-password', 'the link leads to the set-password form');
  const pw = await acceptedPassword();
  r = await b.go(formAction(r.body), { method: 'POST', form: { ...formFields(r.body), 'password-new': pw, 'password-confirm': pw }, stopAt: ORIGIN });
  const end = r.status >= 300 && r.status < 400 ? r.location : (/href="([^"]*\/invite\/accept[^"]*)"/.exec(r.body)?.[1] ?? '').replace(/&amp;/g, '&');
  assert.equal(end, inviteRedirect, `the actions end at the invite page (HTTP ${r.status})`);
  assert.doesNotMatch(end, /[?&](code|session_state)=/, 'no code on the invite page');

  // The invite client can never receive a code or a token, nor be a post-logout target.
  const az = await new Browser().req(authUrl(TENANT, INVITE_CLIENT, inviteRedirect));
  assert.doesNotMatch(az.location ?? '', /[?&]code=/, 'no authorization code for the invite client');
  assert.ok(az.status === 400 || /[?&]error=unauthorized_client/.test(az.location ?? ''), `authorize refused (HTTP ${az.status} ${az.location})`);
  const cc = await fetch(`${KC}/realms/${TENANT}/protocol/openid-connect/token`, { method: 'POST', body: new URLSearchParams({ grant_type: 'client_credentials', client_id: INVITE_CLIENT, client_secret: await clientSecret(TENANT, INVITE_CLIENT) }) });
  assert.ok([400, 401].includes(cc.status), `client_credentials refused (HTTP ${cc.status})`);
  const lo = await new Browser().req(`${KC}/realms/${TENANT}/protocol/openid-connect/logout?${new URLSearchParams({ client_id: INVITE_CLIENT, post_logout_redirect_uri: inviteRedirect })}`);
  assert.ok(!(lo.location ?? '').startsWith(ORIGIN), `no post-logout redirect to the app (HTTP ${lo.status} ${lo.location})`);
});

test('platform realm: OTP is mandatory at first login; tenant-realm token is not a platform-realm token', async () => {
  const u = await user(PLATFORM);
  const r = await login(PLATFORM, 'datropix-platform-api', PLATFORM_REDIRECT, u);
  assert.ok(r.pages.includes('configure-totp'), `platform first login must enrol OTP: ${r.pages.join('>')}`);
  const t = await exchange(PLATFORM, 'datropix-platform-api', PLATFORM_REDIRECT, r.final.location, await clientSecret(PLATFORM, 'datropix-platform-api'));
  assert.equal(claims(t.body.id_token).iss, `${KC}/realms/${PLATFORM}`);
  const acc = await new Browser().req(`${KC}/realms/${PLATFORM}/account/`);
  assert.ok(acc.status >= 400 || !/account-console/.test(acc.location ?? ''), 'no account console in the platform realm');
});

test('fact: OTP secret at rest in the Keycloak database (R5)', async () => {
  const u = await enrolOtp();
  assert.match(u.id, /^[0-9a-f-]{36}$/);
  // Through compose (own project name / env file), never a hard-coded container name. If the DB cannot be read,
  // the test FAILS: a fact that was not checked must not look like a pass.
  const row = execFileSync('docker', ['compose', '-f', COMPOSE_FILE, '--env-file', ENV_FILE, 'exec', '-T', 'postgres',
    'psql', '-U', 'keycloak', '-d', 'keycloak', '-tAc', `select secret_data from credential where user_id = '${u.id}' and type = 'otp'`],
  { encoding: 'utf8', env: { ...process.env, KCT_PROJECT: STACK.project } });
  assert.ok(row.trim().length > 0, 'OTP credential row found');
  facts.otpSecretAtRest = row.includes(u.otpSecret) ? 'stored as the plain secret in credential.secret_data (no field encryption)' : 'not stored in clear';
});

test('fact: event type catalogue of the pinned version', async () => {
  const si = await api('GET', '/serverinfo');
  facts.keycloakVersion = si.systemInfo.version;
  const want = ['LOGIN', 'LOGIN_ERROR', 'LOGOUT', 'UPDATE_PASSWORD', 'RESET_PASSWORD', 'SEND_RESET_PASSWORD', 'UPDATE_CREDENTIAL',
    'REMOVE_CREDENTIAL', 'UPDATE_TOTP', 'REMOVE_TOTP', 'FEDERATED_IDENTITY_LINK', 'REMOVE_FEDERATED_IDENTITY',
    'USER_DISABLED_BY_TEMPORARY_LOCKOUT', 'USER_DISABLED_BY_PERMANENT_LOCKOUT', 'USER_SESSION_DELETED', 'UPDATE_EMAIL', 'DELETE_ACCOUNT'];
  for (const t of want) assert.ok(si.enums.eventType.includes(t), `event type ${t} exists in ${facts.keycloakVersion}`);
  assert.deepEqual(si.enums.operationType.sort(), ['ACTION', 'CREATE', 'DELETE', 'UPDATE']);
});
