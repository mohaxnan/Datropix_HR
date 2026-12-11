// Live checks against the running local Keycloak dev stack (T-0102 spike, T-0103). Never prints a password.
// Changes state: 5 wrong logins for employee.demo, then unlocks it again through the admin API; sends one
// verify-email mail to employee.demo (caught by the local mail catcher, then deleted there).
// Ports: KC_DEV_PORT / KC_DEV_MAIL_PORT from the environment or the .env file (defaults 58080 / 58025).
//   node infra/docker/keycloak/tests/live-check.mjs infra/docker/keycloak/.env
import { readFileSync } from 'node:fs';
import http from 'node:http';
const envFile = process.argv[2];
const env = Object.fromEntries(readFileSync(envFile, 'utf8').split('\n').filter((l) => /^\w+=/.test(l)).map((l) => [l.slice(0, l.indexOf('=')), l.slice(l.indexOf('=') + 1).trim()]));
const PORT = Number(process.env.KC_DEV_PORT ?? env.KC_DEV_PORT ?? 58080);
const MAIL = `http://localhost:${process.env.KC_DEV_MAIL_PORT ?? env.KC_DEV_MAIL_PORT ?? 58025}`;
const B = `http://localhost:${PORT}`;
let fail = 0;
const ok = (c, m) => { console.log(`${c ? 'ok  ' : 'FAIL'} ${m}`); if (!c) fail = 1; };
const form = (o) => new URLSearchParams(o).toString();
// Master realm: admin-cli (the console's own CLI client). Tenant realm: the DEV-ONLY confidential test client
// datropix-dev-test, because admin-cli has the password grant OFF there (security #199 / ADR-0017 KC-7).
const tenantClient = () => ({ client_id: 'datropix-dev-test', client_secret: env.KC_DEV_TEST_CLIENT_SECRET });
async function token(realm, user, pw, client = realm === 'master' ? { client_id: 'admin-cli' } : tenantClient()) {
  const r = await fetch(`${B}/realms/${realm}/protocol/openid-connect/token`, { method: 'POST', headers: { 'content-type': 'application/x-www-form-urlencoded' }, body: form({ grant_type: 'password', ...client, username: user, password: pw }) });
  return { status: r.status, body: await r.json() };
}

// 1. login page
const redirect = encodeURIComponent(`${B}/realms/datropix-demo/account/`);
const page = await (await fetch(`${B}/realms/datropix-demo/protocol/openid-connect/auth?client_id=account-console&response_type=code&scope=openid&code_challenge_method=S256&code_challenge=E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM&redirect_uri=${redirect}`)).text();
const htmlTag = /<html[^>]*>/.exec(page)?.[0] ?? '';
console.log('     html tag:', htmlTag);
ok(/lang="ar"/.test(htmlTag) && /dir="rtl"/.test(htmlTag), 'login page lang=ar dir=rtl');
ok(page.includes('بيانات وهمية'), 'realm display name (synthetic marker) shown');
ok(page.includes('كلمة المرور'), 'Arabic password label');
ok(/kc_locale=en/.test(page), 'English selectable (kc_locale=en link)');

// 2. admin token (master, loopback)
const adm = await token('master', env.KC_BOOTSTRAP_ADMIN_USERNAME, env.KC_BOOTSTRAP_ADMIN_PASSWORD);
ok(adm.status === 200, `master admin token ${adm.status}`);
const H = { authorization: `Bearer ${adm.body.access_token}`, 'content-type': 'application/json' };
const api = (p, o = {}) => fetch(`${B}/admin/realms/datropix-demo${p}`, { headers: H, ...o });
const realm = await (await api('')).json();
ok(realm.passwordPolicy?.startsWith('length(12) and maxLength(64)'), `passwordPolicy: ${realm.passwordPolicy}`);
ok(realm.bruteForceProtected && !realm.permanentLockout && realm.failureFactor === 5 && realm.maxFailureWaitSeconds === 900, 'brute force 5 -> 900 s, not permanent');
ok(realm.otpPolicyCodeReusable === false && realm.otpPolicyPeriod === 30, 'OTP 30 s, reuse off');
ok(realm.defaultLocale === 'ar' && realm.eventsEnabled && realm.adminEventsEnabled && !realm.adminEventsDetailsEnabled, 'locale ar, events on, admin details off');
ok(realm.eventsExpiration >= 86400 && Number(realm.attributes?.adminEventsExpiration) >= 86400, `events kept: login ${realm.eventsExpiration} s, admin ${realm.attributes?.adminEventsExpiration} s`);
ok(realm.smtpServer?.host === 'mail' && realm.smtpServer?.port === '1025', `SMTP = local mail catcher (${realm.smtpServer?.host}:${realm.smtpServer?.port})`);

// 3. users
const users = await (await api('/users?briefRepresentation=false')).json();
const admin = users.find((u) => u.username === 'tenant.admin');
const emp = users.find((u) => u.username === 'employee.demo');
ok(admin?.requiredActions?.includes('CONFIGURE_TOTP'), 'tenant.admin required action CONFIGURE_TOTP');
const empOk = await token('datropix-demo', 'employee.demo', env.KC_DEMO_EMPLOYEE_PASSWORD);
ok(empOk.status === 200, `employee.demo logs in with the .env password via datropix-dev-test (${empOk.status})`);
const cli = await token('datropix-demo', 'employee.demo', env.KC_DEMO_EMPLOYEE_PASSWORD, { client_id: 'admin-cli' });
ok(cli.status === 400 && cli.body.error === 'unauthorized_client', `admin-cli password grant refused in the tenant realm (${cli.status} ${cli.body.error})`);
const noSecret = await token('datropix-demo', 'employee.demo', env.KC_DEMO_EMPLOYEE_PASSWORD, { client_id: 'datropix-dev-test' });
ok(noSecret.status === 401, `test client without its secret refused (${noSecret.status} ${noSecret.body.error})`);
const admTry = await token('datropix-demo', 'tenant.admin', env.KC_DEMO_ADMIN_PASSWORD);
ok(admTry.status === 400 && /not fully set up/i.test(admTry.body.error_description ?? ''), `tenant.admin blocked until TOTP set up: ${admTry.body.error_description}`);

// 3b. D4.2: e-mail is admin-only (user profile), verification on; the user cannot change it via the account API.
ok(realm.verifyEmail === true, 'verifyEmail on');
const up = await (await api('/users/profile')).json();
const upEmail = up.attributes?.find((a) => a.name === 'email');
ok(JSON.stringify(upEmail?.permissions?.edit) === '["admin"]', `user profile email edit = ${JSON.stringify(upEmail?.permissions?.edit)}`);
const ra = await (await api('/authentication/required-actions')).json();
ok(!ra.some((a) => a.alias === 'UPDATE_EMAIL' && a.enabled), 'UPDATE_EMAIL required action not enabled');
const accTok = empOk.body.access_token;
const AH = { authorization: `Bearer ${accTok}`, 'content-type': 'application/json', accept: 'application/json' };
const me = await fetch(`${B}/realms/datropix-demo/account/`, { headers: AH });
const meBody = await me.json();
ok(me.status === 200 && meBody.email === emp.email, `account API readable by the user (${me.status})`);
const change = await fetch(`${B}/realms/datropix-demo/account/`, { method: 'POST', headers: AH, body: JSON.stringify({ ...meBody, email: 'changed.by.user@demo.datropix.invalid' }) });
const changeBody = await change.text();
const empAfter = await (await api(`/users/${emp.id}`)).json();
ok(change.status === 400 && empAfter.email === emp.email, `user e-mail change refused (${change.status} ${changeBody.slice(0, 80)}); e-mail unchanged`);

// 3c. impersonation feature off; Host header ignored (fixed hostname).
const imp = await api(`/users/${emp.id}/impersonation`, { method: 'POST' });
ok(imp.status === 501 || imp.status === 404, `impersonation feature off (${imp.status}, want 501/404)`);
// fetch() overrides Host, so use node:http to send a forged one.
const evil = await new Promise((res, rej) => http.get({ host: '127.0.0.1', port: PORT, path: '/realms/datropix-demo/.well-known/openid-configuration', headers: { host: `evil.example:${PORT}` } }, (r) => { let d = ''; r.on('data', (c) => (d += c)); r.on('end', () => res(JSON.parse(d))); }).on('error', rej));
ok(evil.issuer === `${B}/realms/datropix-demo`, `issuer ignores Host header: ${evil.issuer}`);

// 3d. SMTP = local mail catcher: a verify-email action mail reaches the catcher (and nothing else).
await fetch(`${MAIL}/api/v1/messages`, { method: 'DELETE' });
const send = await api(`/users/${emp.id}/execute-actions-email?lifespan=300`, { method: 'PUT', body: JSON.stringify(['VERIFY_EMAIL']) });
ok(send.status === 204, `verify-email action mail sent (${send.status})`);
let caught;
for (let i = 0; i < 20 && !caught; i++) {
  const m = await (await fetch(`${MAIL}/api/v1/messages`)).json();
  caught = m.messages?.find((x) => x.To?.some((t) => t.Address === emp.email));
  if (!caught) await new Promise((r) => setTimeout(r, 500));
}
ok(caught && /@demo\.datropix\.invalid$/.test(caught.From?.Address ?? ''), `mail caught locally: to ${caught?.To?.[0]?.Address} from ${caught?.From?.Address}`);
await fetch(`${MAIL}/api/v1/messages`, { method: 'DELETE' });

// 4. password policy: 11 chars refused
const short = await api(`/users/${emp.id}/reset-password`, { method: 'PUT', body: JSON.stringify({ type: 'password', value: 'Short11char', temporary: false }) });
ok(short.status === 400, `11-char password refused (${short.status}: ${(await short.json()).error_description ?? ''})`);

// 5. brute force: 5 wrong -> correct password also refused, user locked
for (let i = 0; i < 5; i++) await token('datropix-demo', 'employee.demo', `wrong-password-${i}-xx`);
const after = await token('datropix-demo', 'employee.demo', env.KC_DEMO_EMPLOYEE_PASSWORD);
ok(after.status !== 200, `after 5 failures the correct password is refused (${after.status} ${after.body.error})`);
const bf = await (await fetch(`${B}/admin/realms/datropix-demo/attack-detection/brute-force/users/${emp.id}`, { headers: H })).json();
// numFailures can be < 5: failures under 1 s apart trip the quick-login rule (minimumQuickLoginWaitSeconds) first.
ok(bf.disabled === true && bf.numFailures >= 1,`lockout state: disabled=${bf.disabled} failures=${bf.numFailures}`);
await fetch(`${B}/admin/realms/datropix-demo/attack-detection/brute-force/users/${emp.id}`, { method: 'DELETE', headers: H });
const unlocked = await token('datropix-demo', 'employee.demo', env.KC_DEMO_EMPLOYEE_PASSWORD);
ok(unlocked.status === 200, `admin unlock works (${unlocked.status})`);
process.exit(fail);
