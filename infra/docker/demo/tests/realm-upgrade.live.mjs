// Live check of the demo realm upgrade (T-0162), run by the CI job keycloak-live against the demo compose stack.
// Synthetic users only (infra/docker/demo/demo-users.mjs), throwaway passwords from the CI env file. Never prints one.
//
//   KCT_URL=http://localhost:<demo kc port> node infra/docker/demo/tests/realm-upgrade.live.mjs before <env-file>
//     the OLD realm (before T-0139): employee.demo (password only) asking acr loa2 is sent to TOTP enrolment —
//     proves the check below can fail; then deletes employee2.demo from Keycloak (the upgrade must bring it back
//     with the id the app database links).
//   KCT_URL=… node …/realm-upgrade.live.mjs after <env-file>
//     after the upgrade: employee.demo asking loa2 sees only username/password pages, reaches the api callback, token acr loa1.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { Browser, KC, authUrl, pageKind, formAction, formFields } from '../../../../tests/keycloak-config/lib.mjs';

const [phase, envFile] = process.argv.slice(2);
assert.ok(['before', 'after'].includes(phase) && envFile, 'usage: realm-upgrade.live.mjs before|after <env-file>');
const env = Object.fromEntries(readFileSync(envFile, 'utf8').split(/\r?\n/)
  .map((line) => /^([A-Z0-9_]+)=(.*)$/.exec(line)).filter(Boolean).map((m) => [m[1], m[2]]));
const WEB = `http://localhost:${process.env.DEMO_WEB_PORT ?? '5180'}`;
const REDIRECT = `${WEB}/auth/callback`;
const VERIFIER = 'dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk'; // RFC 7636 appendix B pair (challenge in lib.authUrl)

const CREDENTIAL_PAGES = ['login', 'username', 'password'];

// Sign in as employee.demo asking loa2 (what the api asks at every sign-in since T-0139). Returns the pages seen.
async function signIn() {
  const browser = new Browser();
  const pages = [];
  let r = await browser.go(authUrl('datropix', 'datropix-api', REDIRECT, { acr_values: 'loa2' }), { stopAt: REDIRECT });
  for (let i = 0; i < 5 && r.status === 200; i++) {
    const kind = pageKind(r.body);
    pages.push(kind);
    if (!CREDENTIAL_PAGES.includes(kind)) break; // any other page (enrolment, OTP) is the finding; never filled in
    const form = formFields(r.body);
    if (kind !== 'password') form.username = 'employee.demo';
    if (kind !== 'username') form.password = env.DEMO_EMPLOYEE_PASSWORD;
    r = await browser.go(formAction(r.body), { method: 'POST', form, stopAt: REDIRECT });
  }
  return { pages, location: r.status >= 300 && r.status < 400 ? r.location : null };
}

async function adminToken() {
  const response = await fetch(`${KC}/realms/master/protocol/openid-connect/token`, {
    method: 'POST',
    body: new URLSearchParams({ grant_type: 'password', client_id: 'admin-cli', username: 'demo-admin', password: env.DEMO_KC_ADMIN_PASSWORD }),
  });
  assert.equal(response.status, 200, 'master admin sign-in');
  return (await response.json()).access_token;
}

if (phase === 'before') {
  const { pages } = await signIn();
  assert.ok(pages.includes('configure-totp'), `old realm: expected the TOTP enrolment page, saw ${pages.join('>')}`);
  const token = await adminToken();
  const headers = { authorization: `Bearer ${token}` };
  const found = await (await fetch(`${KC}/admin/realms/datropix/users?exact=true&username=employee2.demo`, { headers })).json();
  assert.equal(found.length, 1, 'employee2.demo exists before the upgrade');
  const removed = await fetch(`${KC}/admin/realms/datropix/users/${found[0].id}`, { method: 'DELETE', headers });
  assert.equal(removed.status, 204, 'employee2.demo deleted from Keycloak');
  console.log('before: old realm forces TOTP enrolment at loa2 (as on the Owner machine); employee2.demo removed from Keycloak');
} else {
  const { pages, location } = await signIn();
  assert.ok(pages.length > 0 && pages.every((p) => CREDENTIAL_PAGES.includes(p)),
    `after the upgrade: only username/password pages expected, saw ${pages.join('>')}`);
  assert.ok(location?.startsWith(`${REDIRECT}?`), 'reached the api callback');
  const code = new URL(location).searchParams.get('code');
  assert.ok(code, 'authorization code returned');
  const response = await fetch(`${KC}/realms/datropix/protocol/openid-connect/token`, {
    method: 'POST',
    body: new URLSearchParams({
      grant_type: 'authorization_code', client_id: 'datropix-api', client_secret: env.DEMO_OIDC_CLIENT_SECRET,
      code, redirect_uri: REDIRECT, code_verifier: VERIFIER,
    }),
  });
  assert.equal(response.status, 200, 'code exchange with the refreshed client secret');
  const idToken = (await response.json()).id_token;
  const claims = JSON.parse(Buffer.from(idToken.split('.')[1], 'base64url'));
  assert.equal(claims.acr, 'loa1', 'password only never reaches loa2');
  console.log(`after: employee.demo signs in with loa2 asked, pages ${pages.join('>')}, no enrolment, acr loa1`);
}
