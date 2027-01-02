#!/usr/bin/env node
// Demo realm upgrade (T-0162). LOCAL DEMO ONLY. Keycloak's --import-realm skips a realm that already exists, so a demo
// database made before a change of infra/keycloak/realms/datropix-realm.json keeps the OLD sign-in settings (seen
// 2026-12-13: the pre-T-0139 realm made a password-only user enrol TOTP). Called by scripts/demo-up.sh after the
// migrations and before keycloak-setup.mjs; the CI job keycloak-live runs the same file against a pre-T-0139 realm.
//
//   node keycloak-realm-upgrade.mjs upgrade --env-file <f> --kc <loopback url> --realm-file <f> --state <dir> \
//        -- docker compose --env-file … -f …      (the demo's compose command; services db, kc-db, keycloak)
//   node keycloak-realm-upgrade.mjs record --realm-file <f> --state <dir>   (after a successful keycloak-setup)
//
// upgrade:
//   1. fingerprint (sha256 of the realm file) equal to the one recorded after the last good set-up → nothing at all;
//   2. otherwise: the six demo users to keep = their app-database link (users.kc_subject: the api matches it and a
//      trigger sets it once, so it wins) or else their Keycloak id. None anywhere → a fresh realm, normal set-up;
//   3. pg_dump of the Keycloak database into <state>/keycloak-backup-<UTC>.dump (every later failure names it);
//   4. delete realm `datropix` (admin API), restart Keycloak (it imports the current file), wait for the realm;
//   5. partialImport of the users WITH their ids (profile only, no credential is copied), passwords set again from
//      the env file (reset-password: the realm policy applies), every id read back.
// keycloak-setup.mjs then finds the six users and refreshes the client secrets of the new realm.
// Never prints a password, secret or token. Node built-ins only. Exit code != 0 on any failure.

import { createHash } from 'node:crypto';
import { closeSync, existsSync, mkdirSync, openSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { spawnSync } from 'node:child_process';
import { pathToFileURL } from 'node:url';
import { DEMO_LAST_NAME, DEMO_USERS, demoEmail } from './demo-users.mjs';
import { keycloakError, setEnv, withAcceptedPassword } from './keycloak-password.mjs';

const REALM = 'datropix';
const FINGERPRINT_FILE = 'realm-datropix.sha256';
const LOOPBACK = new Set(['localhost', '127.0.0.1', '[::1]']);

const say = (line) => console.error(`keycloak-upgrade: ${line}`);

export function parseArgs(argv) {
  const [command, ...rest] = argv;
  const split = rest.indexOf('--');
  const flags = split === -1 ? rest : rest.slice(0, split);
  const compose = split === -1 ? [] : rest.slice(split + 1);
  const options = { command, compose };
  for (let i = 0; i < flags.length; i += 2) {
    const name = flags[i];
    if (!/^--[a-z-]+$/.test(name) || flags[i + 1] === undefined) throw new Error(`bad argument ${name}`);
    options[name.slice(2).replace(/-([a-z])/g, (all, c) => c.toUpperCase())] = flags[i + 1];
  }
  return options;
}

export function fingerprint(realmFile) {
  return createHash('sha256').update(readFileSync(realmFile)).digest('hex');
}

export function recordedFingerprint(state) {
  const path = join(state, FINGERPRINT_FILE);
  return existsSync(path) ? readFileSync(path, 'utf8').trim() : null;
}

export function assertLoopback(base) {
  const host = new URL(base).hostname;
  if (!LOOPBACK.has(host)) throw new Error(`refusing: ${base} is not this machine (local demo only)`);
}

// Which demo users to re-create, and with which id. App-database link first (set once, the api matches it), then the
// Keycloak id; a user in neither is left to keycloak-setup.mjs (it creates it with a new id, as on a fresh demo).
export function usersToKeep(keycloakIds, databaseIds) {
  const keep = [];
  for (const user of DEMO_USERS) {
    const id = databaseIds[user.username] ?? keycloakIds[user.username];
    if (id) keep.push({ ...user, id, source: databaseIds[user.username] ? 'app database' : 'keycloak' });
  }
  return keep;
}

function readEnv(envFile) {
  const values = {};
  for (const line of readFileSync(envFile, 'utf8').split(/\r?\n/)) {
    const match = /^([A-Z0-9_]+)=(.*)$/.exec(line);
    if (match) values[match[1]] = match[2];
  }
  return values;
}

// After a failed upgrade: the backup holds the old passwords, so the env file gets back every one that was drawn again.
// Never throws: the caller is about to print how to restore the backup.
function restorePasswords(envFile, before) {
  try {
    const now = readEnv(envFile);
    for (const { password: name } of DEMO_USERS) {
      if (before[name] === undefined || now[name] === before[name]) continue;
      setEnv(envFile, name, before[name]);
      say(`${name} in the env file is the old one again (it fits the backup)`);
    }
  } catch (error) {
    say(`the env file could not be set back to fit the backup: ${error.message}`);
  }
}

function run(compose, args, { stdout = 'pipe', input } = {}) {
  const result = spawnSync(compose[0], [...compose.slice(1), ...args], {
    stdio: [input === undefined ? 'ignore' : 'pipe', stdout, 'pipe'],
    input,
    encoding: stdout === 'pipe' ? 'utf8' : undefined,
    maxBuffer: 16 * 1024 * 1024,
  });
  if (result.error) throw new Error(`${compose[0]} ${args.slice(0, 3).join(' ')}: ${result.error.message}`);
  if (result.status !== 0) {
    const tail = String(result.stderr ?? '').trim().split('\n').slice(-3).join(' | ');
    throw new Error(`${args.slice(0, 4).join(' ')} failed (exit ${result.status}): ${tail}`);
  }
  return typeof result.stdout === 'string' ? result.stdout : '';
}

// The app database's Keycloak links of the demo users. Fixed query text (no value is ever put into SQL).
function databaseLinks(compose) {
  const psql = ['exec', '-T', 'db', 'psql', '-X', '-q', '-At', '-v', 'ON_ERROR_STOP=1', '-U', 'postgres', '-d', 'datropix', '-c'];
  if (run(compose, [...psql, "SELECT to_regclass('public.users') IS NOT NULL"]).trim() !== 't') return {};
  const rows = run(compose, [...psql,
    "SELECT email || ' ' || kc_subject FROM users WHERE kc_subject IS NOT NULL AND email LIKE '%@demo.example.test'"]);
  const links = {};
  for (const line of rows.split(/\r?\n/).filter(Boolean)) {
    const [email, subject] = line.split(' ');
    const user = DEMO_USERS.find((u) => demoEmail(u.username) === email);
    if (user) links[user.username] = subject;
  }
  return links;
}

class Keycloak {
  constructor(base, env) { this.base = base; this.env = env; }

  async signIn() {
    const response = await fetch(`${this.base}/realms/master/protocol/openid-connect/token`, {
      method: 'POST',
      headers: { 'content-type': 'application/x-www-form-urlencoded' },
      body: new URLSearchParams({
        grant_type: 'password', client_id: 'admin-cli', username: 'demo-admin', password: this.env.DEMO_KC_ADMIN_PASSWORD ?? '',
      }),
    });
    if (!response.ok) throw new Error(`master admin sign-in: HTTP ${response.status}`);
    this.token = (await response.json()).access_token;
  }

  // Status and error code only on errors: Keycloak error bodies can echo input.
  async call(method, path, body, okStatuses = [200, 201, 204]) {
    const response = await fetch(`${this.base}/admin/realms${path}`, {
      method,
      headers: { authorization: `Bearer ${this.token}`, ...(body ? { 'content-type': 'application/json' } : {}) },
      body: body ? JSON.stringify(body) : undefined,
    });
    if (!okStatuses.includes(response.status)) throw await keycloakError(method, path, response);
    const text = await response.text();
    return { status: response.status, json: text ? JSON.parse(text) : null };
  }

  async userIds() {
    const ids = {};
    for (const user of DEMO_USERS) {
      const found = await this.call('GET', `/${REALM}/users?exact=true&username=${encodeURIComponent(user.username)}`);
      if (found.json.length === 1) ids[user.username] = found.json[0].id;
    }
    return ids;
  }

  async waitForRealm(seconds) {
    const until = Date.now() + seconds * 1000;
    while (Date.now() < until) {
      try {
        const response = await fetch(`${this.base}/realms/${REALM}/.well-known/openid-configuration`);
        if (response.ok) return;
      } catch { /* Keycloak still starting */ }
      await new Promise((resolve) => setTimeout(resolve, 3000));
    }
    throw new Error(`realm ${REALM} did not come back within ${seconds} s (docker compose logs keycloak)`);
  }
}

function backup(compose, state) {
  mkdirSync(state, { recursive: true });
  const stamp = new Date().toISOString().replace(/[-:]/g, '').replace(/\..*$/, 'Z');
  const path = join(state, `keycloak-backup-${stamp}.dump`);
  const fd = openSync(path, 'w', 0o600);
  try {
    run(compose, ['exec', '-T', 'kc-db', 'pg_dump', '-U', 'keycloak', '-d', 'keycloak', '-Fc'], { stdout: fd });
  } finally {
    closeSync(fd);
  }
  if (statSync(path).size === 0) throw new Error(`backup ${path} is empty`);
  return path;
}

export async function upgrade(options) {
  for (const name of ['envFile', 'kc', 'realmFile', 'state']) if (!options[name]) throw new Error(`--${name} missing`);
  if (options.compose.length === 0) throw new Error('the compose command after -- is missing');
  assertLoopback(options.kc);
  const current = fingerprint(options.realmFile);
  if (recordedFingerprint(options.state) === current) {
    say(`realm ${REALM} unchanged since the last set-up (${current.slice(0, 12)}): nothing to do`);
    return 'unchanged';
  }
  const env = readEnv(options.envFile);
  const keycloak = new Keycloak(options.kc, env);
  await keycloak.signIn();
  if ((await keycloak.call('GET', `/${REALM}`, undefined, [200, 404])).status === 404) {
    throw new Error(`realm ${REALM} not found: Keycloak did not import ${options.realmFile} (docker compose logs keycloak)`);
  }
  const keep = usersToKeep(await keycloak.userIds(), databaseLinks(options.compose));
  if (keep.length === 0) {
    say(`realm ${REALM} has no demo user yet (fresh database): normal set-up`);
    return 'fresh';
  }
  say(`realm file changed since this demo was set up: rebuilding realm ${REALM} (${keep.length} demo users kept with their ids)`);
  const backupPath = backup(options.compose, options.state);
  say(`backup of the Keycloak database: ${backupPath}`);
  try {
    writeFileSync(`${backupPath}.users.json`,
      `${JSON.stringify(keep.map(({ username, id, source }) => ({ username, id, source })), null, 2)}\n`, { mode: 0o600 });
    await keycloak.call('DELETE', `/${REALM}`);
    say(`realm ${REALM} deleted; restarting Keycloak (it imports the current realm file)`);
    run(options.compose, ['restart', 'keycloak']);
    await keycloak.waitForRealm(Number(options.waitSeconds ?? 1200));
    await keycloak.signIn();
    const imported = await keycloak.call('POST', `/${REALM}/partialImport`, {
      ifResourceExists: 'FAIL',
      users: keep.map((user) => ({
        id: user.id,
        username: user.username,
        email: demoEmail(user.username),
        firstName: user.firstName,
        lastName: DEMO_LAST_NAME,
        enabled: true,
        emailVerified: true,
      })),
    });
    if (imported.json?.added !== keep.length) throw new Error(`partialImport added ${imported.json?.added} of ${keep.length} users`);
    for (const user of keep) {
      if (!env[user.password]) throw new Error(`${user.password} missing in ${options.envFile}`);
      await withAcceptedPassword({
        envFile: options.envFile,
        name: user.password,
        value: env[user.password],
        send: (password) => keycloak.call('PUT', `/${REALM}/users/${user.id}/reset-password`, { type: 'password', value: password, temporary: false }),
      });
      const read = await keycloak.call('GET', `/${REALM}/users/${user.id}`);
      if (read.json?.username !== user.username) throw new Error(`user ${user.username}: id ${user.id} not found after import`);
    }
  } catch (error) {
    restorePasswords(options.envFile, env);
    const compose = options.compose.map((a) => (/\s/.test(a) ? `"${a}"` : a)).join(' ');
    throw new Error(`${error.message}
  The upgrade stopped. The Keycloak database from before the upgrade is in: ${backupPath}
  Restore it:  ${compose} stop keycloak
               ${compose} exec -T kc-db pg_restore -U keycloak -d keycloak --clean --if-exists < "${backupPath}"
               ${compose} start keycloak`);
  }
  say(`realm ${REALM} rebuilt from the current file; ${keep.length} demo users restored with their ids`);
  say('demo users with an authenticator app (TOTP) must link it again at their next sign-in');
  return 'rebuilt';
}

export function record(options) {
  for (const name of ['realmFile', 'state']) if (!options[name]) throw new Error(`--${name} missing`);
  mkdirSync(options.state, { recursive: true });
  writeFileSync(join(options.state, FINGERPRINT_FILE), `${fingerprint(options.realmFile)}\n`);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    const options = parseArgs(process.argv.slice(2));
    if (options.command === 'upgrade') console.log(await upgrade(options));
    else if (options.command === 'record') record(options);
    else throw new Error('usage: keycloak-realm-upgrade.mjs upgrade|record … (see the header)');
  } catch (error) {
    console.error(`keycloak-upgrade failed: ${error.message}`);
    process.exit(1);
  }
}
