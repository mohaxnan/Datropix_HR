// Static checks for the one-command local demo (T-0115). No Docker needed.
//   node --test infra/docker/demo/tests/static.test.mjs
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const dir = join(dirname(fileURLToPath(import.meta.url)), '..');
const repo = join(dir, '..', '..', '..');
const read = (path) => readFileSync(join(repo, path), 'utf8');
const code = (text) => text.split('\n').filter((l) => !l.trim().startsWith('#')).join('\n');
const compose = code(read('infra/docker/demo/compose.yml'));
const up = read('scripts/demo-up.sh');
const down = read('scripts/demo-down.sh');
const seed = read('infra/docker/demo/seed.sql');
const setup = read('infra/docker/demo/keycloak-setup.mjs');

test('every image is pinned by tag AND digest, same Keycloak/Postgres/mailpit pins as the dev stack', () => {
  const images = [...compose.matchAll(/image:\s*(\S+)/g)].map((m) => m[1]);
  assert.ok(images.length >= 4);
  for (const image of images) assert.match(image, /^[^@]+:[^@]+@sha256:[0-9a-f]{64}$/, image);
  const devStack = code(read('infra/docker/keycloak/docker-compose.yml'));
  for (const image of images) assert.ok(devStack.includes(image), `${image} differs from infra/docker/keycloak`);
});

test('no default password: every secret is ${VAR:?}', () => {
  for (const name of ['POSTGRES_PASSWORD', 'APP_ROLE_PASSWORD', 'KC_DB_PASSWORD', 'KC_BOOTSTRAP_ADMIN_PASSWORD']) {
    const lines = compose.split('\n').filter((l) => l.trim().startsWith(`${name}:`));
    assert.ok(lines.length > 0, name);
    for (const line of lines) assert.match(line, /\$\{DEMO_[A-Z_]+:\?/, line.trim());
  }
  assert.doesNotMatch(compose, /local-dev-password/);
});

test('every published port is loopback only; Keycloak DB never published', () => {
  const ports = [...compose.matchAll(/^\s*-\s*"([^"]+:\d+)"\s*$/gm)].map((m) => m[1]);
  assert.equal(ports.length, 4); // db, mail, keycloak, storage (S3 only)
  for (const port of ports) assert.match(port, /^127\.0\.0\.1:/, port);
  const kcDb = compose.split(/\n  (?=[a-z-]+:\n)/).find((s) => s.startsWith('kc-db:'));
  assert.ok(kcDb && !/ports:/.test(kcDb));
});

test('own compose project, imports the T-0104 production realm baseline, theme only as an optional overlay', () => {
  assert.match(compose, /^name: \$\{DEMO_PROJECT:-datropix-demo\}/m);
  assert.match(compose, /\.\.\/\.\.\/keycloak\/realms:\/opt\/keycloak\/data\/import:ro/);
  assert.doesNotMatch(compose, /keycloak-theme/);
  assert.match(read('infra/docker/demo/compose.theme.yml'), /web\/keycloak-theme\/datropix:\/opt\/keycloak\/themes\/datropix:ro/);
  assert.match(up, /if \[ -f "\$root\/web\/keycloak-theme\/datropix\/login\/theme\.properties" \]/);
});

test('scripts never print a password; .env and .state must be gitignored', () => {
  assert.match(up, /check-ignore -q "\$env_file" \|\| die/);
  assert.match(up, /check-ignore -q "\$state\/x" \|\| die/);
  for (const script of [up, down]) {
    for (const line of script.split('\n').filter((l) => /\b(echo|printf|cat)\b/.test(l))) {
      assert.doesNotMatch(line, /\$\{?(DEMO_[A-Z_]*PASSWORD|DEMO_[A-Z_]*SECRET)/, line.trim());
    }
  }
  for (const line of setup.split('\n').filter((l) => /console\.(log|error)/.test(l))) {
    const printed = line.slice(line.indexOf('console.'));
    for (const [, expr] of printed.matchAll(/\$\{([^}]*)\}/g)) assert.doesNotMatch(expr, /password|secret|token|value/i, line.trim());
  }
  execFileSync('git', ['check-ignore', '-q', 'infra/docker/demo/.env'], { cwd: repo });
  execFileSync('git', ['check-ignore', '-q', 'infra/docker/demo/.state/api.log'], { cwd: repo });
});

test('seed is synthetic: reserved .test e-mails only, idempotent, tenant rows under RLS as app_user', () => {
  const emails = [...seed.matchAll(/'([^' ]+@[^' ]+)'/g)].map((m) => m[1]);
  assert.ok(emails.length >= 2);
  for (const email of emails) assert.match(email, /@demo\.example\.test$/, email);
  assert.match(seed, /\\if :already_seeded/);
  assert.match(seed, /\\connect datropix app_user\nBEGIN;\nSELECT set_config\('app\.tenant_id', :tenant, true\)/);
  assert.equal([...seed.matchAll(/INSERT INTO legal_entities/g)].length, 1);
  assert.equal([...seed.matchAll(/'700000\d{4}'/g)].length, 2);
});

// T-0132 -------------------------------------------------------------------------------------------------------------
const demoRs = read('backend/bins/api/src/demo.rs');
const seedBins = [...up.matchAll(/^\s*seed "[^"]+" (demo-seed-[a-z-]+)/gm)].map((m) => m[1]);

test('no hand-kept permission list: roles come from the code registry (sync_system_roles)', () => {
  assert.doesNotMatch(seed, /role_permissions|membership_roles|INSERT INTO roles/);
  assert.match(demoRs, /access::roles::sync_system_roles\(tx, registry, &log\)/);
  assert.match(demoRs, /PERMISSION_REGISTRY/);
  assert.ok(seedBins.indexOf('demo-seed-access') === 0, `roles first: ${seedBins}`);
});

test('six distinct users, same usernames + ids in Keycloak set-up, seed.sql and api::demo', () => {
  // T-0162: one list (demo-users.mjs) for keycloak-setup.mjs and keycloak-realm-upgrade.mjs.
  const users = read('infra/docker/demo/demo-users.mjs');
  assert.match(setup, /import \{ DEMO_LAST_NAME, DEMO_USERS, demoEmail \} from '\.\/demo-users\.mjs';/);
  assert.doesNotMatch(setup, /username: '[a-z0-9]+\.[a-z0-9]+'/); // no second hand-kept list
  const kcUsers = [...users.matchAll(/username: '([a-z0-9.]+)'/g)].map((m) => m[1]);
  const rsUsers = [...demoRs.matchAll(/username: "([a-z0-9.]+)"/g)].map((m) => m[1]);
  assert.equal(kcUsers.length, 6);
  assert.equal(new Set(kcUsers).size, 6);
  assert.deepEqual([...kcUsers].sort(), [...rsUsers].sort());
  for (const user of kcUsers) assert.match(seed, new RegExp(`'${user.replace('.', '\\.')}@demo\\.example\\.test'`));
  for (let n = 1; n <= 6; n += 1) assert.match(seed, new RegExp(`d3000000-0000-4000-b000-00000000000${n}`));
  // Every user's password is generated into .env, never committed.
  const passwordNames = [...users.matchAll(/password: '(DEMO_[A-Z0-9_]+_PASSWORD)'/g)].map((m) => m[1]);
  assert.equal(passwordNames.length, 6);
  for (const name of passwordNames) assert.match(up, new RegExp(`\\b${name}\\b`));
});

test('the worker runs with the demo (app_worker, WEB_ORIGIN) and demo-down stops it', () => {
  assert.match(up, /-p worker --bin worker/);
  assert.match(up, /WEB_ORIGIN="\$web_origin" \\\n\s+DATABASE_URL="postgres:\/\/app_worker:/);
  // T-0138 renamed the helpers (scripts/demo-proc.sh): a process is stopped only after its identity is checked.
  assert.match(up, /remember_proc "\$state\/worker\.pid"/);
  assert.match(down, /stop_proc "\$state\/worker\.pid"/);
  // Started before the seeds: the payroll seed waits for it to apply the owner's approval.
  assert.ok(up.indexOf('nohup "$(bin worker)"') < up.indexOf('seed "roles'));
});

test('every seed binary is built and refuses unless APP_ENV=local', () => {
  assert.ok(seedBins.length >= 9, seedBins.join(','));
  assert.match(up, /APP_ENV=local DEMO_TENANT_ID=/);
  for (const name of new Set(seedBins)) {
    assert.match(up, new RegExp(`seed_bins=\\([^)]*\\b${name}\\b`), `${name} not built`);
    const source = read(`backend/bins/api/src/bin/${name}.rs`);
    assert.match(source, /if var\("APP_ENV"\)\.as_deref\(\) != Some\("local"\) \{\n\s+return fail\("refusing: APP_ENV must be local/, name);
  }
  assert.ok(seedBins.indexOf('demo-seed-payroll-lock') > seedBins.indexOf('demo-seed-payroll'));
});

test('demo-down removes the volumes of its own project only', () => {
  assert.match(down, /down -v --remove-orphans/);
  assert.doesNotMatch(down, /docker (rm|volume rm|system prune)/);
});

// T-0155 -------------------------------------------------------------------------------------------------------------
const perf = read('.github/workflows/perf.yml');
const perfCode = code(perf);

test('demo-up --release / --prebuilt: optimised binaries, no cargo with a bundle, commit mismatch is reported', () => {
  assert.match(up, /--release\) mode=release ;;/);
  assert.match(up, /--prebuilt\)/);
  assert.match(up, /\[ "\$mode" = prebuilt \] \|\| tools\+=\(cargo\)/);
  assert.match(up, /BUILD-INFO\.txt missing/);
  // A bundle from another commit: fine when only docs differ, otherwise a stop with the three ways out.
  assert.match(up, /git -C "\$root" diff --quiet "\$1" HEAD -- "\$\{code_paths\[@\]\}"/);
  assert.match(up, /elif same_code "\$built_from"; then/);
  assert.match(up, /DEMO_ALLOW_STALE_BUNDLE:-0\}" = 1/);
  assert.match(up, /bash scripts\/demo-up\.sh --fetch\n\s+2\. go back to the bundle's code:\s+git checkout \$built_from/);
  assert.match(up, /if \[ "\$mode" = release \]; then profile_args=\(--release\); profile_dir=release; fi/);
  // The debug default is unchanged (dev server), the fast modes serve the built app through vite preview.
  assert.match(up, /run dev -- --host localhost --port "\$DEMO_WEB_PORT" --strictPort/);
  assert.match(up, /run preview -- --config "\$\(native "\$demo\/vite-preview\.config\.mjs"\)" \\\n\s+--host localhost --port "\$DEMO_WEB_PORT" --strictPort/);
  // Both web servers keep the marker demo-proc.sh identifies them by (… --port N --strictPort at the end).
  assert.equal([...up.matchAll(/remember_proc "\$state\/web\.pid" \$! "web:\$DEMO_WEB_PORT:\$root"/g)].length, 1);
});

test('vite preview config: hashed assets cached for a year, html revalidated, api untouched, api proxied', async () => {
  const config = await import('../vite-preview.config.mjs');
  assert.equal(config.cacheControlFor('/assets/index-AbC123.js'), 'public, max-age=31536000, immutable');
  assert.equal(config.cacheControlFor('/'), 'no-cache');
  assert.equal(config.cacheControlFor('/employees/42?tab=pay'), 'no-cache');
  assert.equal(config.cacheControlFor('/v1/people/employees'), null);
  assert.equal(config.cacheControlFor('/health'), null);
  assert.deepEqual(Object.keys(config.default.preview.proxy).sort(), ['/health', '/v1']);
  assert.equal(config.default.plugins.length, 1);
});

test('release profile keeps unwind (catch-panic) and overflow checks (money) on', () => {
  const cargo = read('backend/Cargo.toml');
  const profile = cargo.slice(cargo.indexOf('[profile.release]'), cargo.indexOf('[workspace.lints.rust]'));
  assert.match(profile, /^panic = "unwind"$/m);
  assert.match(profile, /^overflow-checks = true$/m);
  assert.match(profile, /^lto = "thin"$/m);
  assert.match(profile, /^codegen-units = 1$/m);
  assert.match(profile, /^strip = "symbols"$/m);
  assert.doesNotMatch(profile, /debug-assertions/);
});

test('perf workflow: pinned actions, read-only token, no secrets, short-lived artifacts, seeds from demo-up', () => {
  for (const [, ref] of perfCode.matchAll(/uses:\s*(\S+)/g)) assert.match(ref, /^[\w.-]+\/[\w.-]+@[0-9a-f]{40}$/, ref);
  assert.match(perfCode, /^permissions:\n  contents: read$/m);
  assert.doesNotMatch(perfCode, /secrets\./);
  assert.doesNotMatch(perfCode, /pull_request_target/);
  const retention = [...perfCode.matchAll(/retention-days: (\d+)/g)].map((m) => Number(m[1]));
  assert.ok(retention.length >= 2);
  for (const days of retention) assert.ok(days <= 7, `retention ${days}`);
  assert.match(perfCode, /persist-credentials: false/);
  // One seed list: the perf job runs exactly demo-up.sh's `seed "…" <binary> [args]` lines.
  assert.match(perfCode, /grep -E '\^seed "' scripts\/demo-up\.sh/);
  // Bundle contents the --prebuilt mode reads.
  assert.match(perfCode, /BUILD-INFO\.txt/);
  assert.match(perfCode, /-p api --bin api "\$\{args\[@\]\}" -p worker --bin worker -p db --bin migrate/);
  assert.match(perfCode, /for name in api worker migrate \$seeds; do cp/);
  // The bundle is checked (every file demo-up needs, every seed exe starts) before it is uploaded.
  assert.ok(perfCode.indexOf('Bundle check') < perfCode.indexOf('name: demo-bundle-windows-x64'));
  for (const file of ['web/index.html', 'bin/api.exe', 'bin/worker.exe', 'bin/migrate.exe']) assert.ok(perfCode.includes(file), file);
});

// Fast demo on main: newer screens seeded through the api ------------------------------------------------------------
const modules = read('infra/docker/demo/seed-modules.mjs');

test('demo-up --fetch downloads the bundle of THIS commit with gh, Windows only, into the gitignored state folder', () => {
  assert.match(up, /--fetch\) mode=prebuilt; prebuilt="" ; fetch=1 ;;/);
  assert.match(up, /gh run download "\$run_id" --repo "\$repo_slug" --name demo-bundle-windows-x64 --dir "\$prebuilt"/);
  assert.match(up, /prebuilt="\$state\/bundle-\$\{head_sha:0:12\}"/);
});

// T-0162 -------------------------------------------------------------------------------------------------------------
const upgradeText = read('infra/docker/demo/keycloak-realm-upgrade.mjs');
const upgradeModule = await import('../keycloak-realm-upgrade.mjs');

test('--fetch (q391-1): only perf.yml bundles of a push to main of THIS repository (origin), never a PR or fork run', () => {
  const list = /gh run list --repo "\$repo_slug" --workflow perf\.yml --branch main --event push --status success --limit \d+/;
  assert.match(up, list);
  assert.equal([...up.matchAll(/gh run list/g)].length, 1, 'one listing, always pinned');
  assert.match(up, /origin_url="\$\(git -C "\$root" remote get-url origin/);
  assert.match(up, /\[ -n "\$repo_slug" \] \|\| die "--fetch: origin/);
  // The downloaded bundle must say the commit of the run that was chosen.
  assert.match(up, /\[ "\$\(sed -n 's\/\^commit=\/\/p' "\$prebuilt\/BUILD-INFO\.txt"\)" = "\$bundle_sha" \]/);
  // The slug pattern accepts the three GitHub remote forms and nothing else.
  const pattern = /sed -nE 's#(.+)#\\2#p'/.exec(up)[1];
  const slug = (url) => { const m = new RegExp(pattern).exec(url); return m ? m[2].replace(/\.git$/, '') : ''; };
  assert.equal(slug('https://github.com/mohaxnan/Datropix_HR.git'), 'mohaxnan/Datropix_HR');
  assert.equal(slug('git@github.com:mohaxnan/Datropix_HR.git'), 'mohaxnan/Datropix_HR');
  assert.equal(slug('ssh://git@github.com/mohaxnan/Datropix_HR'), 'mohaxnan/Datropix_HR');
  assert.equal(slug('https://example.com/mohaxnan/Datropix_HR.git'), '');
  assert.equal(slug('https://github.com/a/b/c'), '');
});

test('--fetch (q391-2): exact commit first, else the newest main run with the same code paths (docs-only HEAD)', () => {
  const exact = up.indexOf('[ "$sha" = "$head_sha" ]');
  const fallback = up.indexOf('same_code "$sha"');
  assert.ok(exact > 0 && fallback > exact, 'exact match before the code-path fallback');
  // One code-path list for the fallback and the stale-bundle check, defined before --fetch uses it.
  assert.equal([...up.matchAll(/code_paths=\(/g)].length, 1);
  assert.ok(up.indexOf('code_paths=(') < up.indexOf('if [ "$fetch" = 1 ]'));
  assert.match(up, /code_paths=\(backend web packages infra\/docker\/demo infra\/keycloak scripts\/demo-up\.sh\)/);
  assert.match(up, /same_code\(\) \{[^\n]*\n\s+git -C "\$root" cat-file -e "\$\{1\}\^\{commit\}" 2>\/dev\/null && git -C "\$root" diff --quiet "\$1" HEAD/);
  // A fallback bundle is stored under its own commit, so the stale check below compares that commit (docs only = fine).
  assert.match(up, /prebuilt="\$state\/bundle-\$\{bundle_sha:0:12\}"/);
});

test('realm upgrade runs in demo-up after the migrations, before keycloak-setup; fingerprint recorded after it', () => {
  const migrate = up.indexOf('"$(bin migrate)"');
  const runUpgrade = up.indexOf('node "$demo/keycloak-realm-upgrade.mjs" upgrade');
  const runSetup = up.indexOf('node "$demo/keycloak-setup.mjs"');
  const runRecord = up.indexOf('node "$demo/keycloak-realm-upgrade.mjs" record');
  assert.ok(migrate > 0 && migrate < runUpgrade && runUpgrade < runSetup && runSetup < runRecord);
  assert.match(up, /upgrade "\$\{upgrade_args\[@\]\}" -- "\$\{compose\[@\]\}" >\/dev\/null \\\n\s+\|\| die "Keycloak realm upgrade stopped/);
  assert.match(up, /realm_file="\$root\/infra\/keycloak\/realms\/datropix-realm\.json"/);
  // Only the demo's own compose project: the command after -- is demo-up's compose array (env file + demo files).
  assert.match(up, /upgrade_args=\(--env-file "\$env_file" --kc "\$kc_base" --realm-file "\$realm_file" --state "\$state"\)/);
});

test('realm upgrade order: backup, then delete, restart, users back WITH their ids, passwords from .env, ids read back', () => {
  const body = upgradeText.slice(upgradeText.indexOf('export async function upgrade'));
  const order = ["recordedFingerprint(options.state) === current", 'usersToKeep(', 'backup(options.compose', "'DELETE', `/${REALM}`",
    "['restart', 'keycloak']", 'waitForRealm(', '/partialImport', '/reset-password', `read.json?.username !== user.username`];
  let at = -1;
  for (const step of order) {
    const next = body.indexOf(step);
    assert.ok(next > at, `${step} out of order`);
    at = next;
  }
  // The unchanged case returns before any Keycloak call; a realm without demo users (fresh database) before the backup.
  assert.ok(body.indexOf("return 'unchanged'") < body.indexOf('new Keycloak('));
  assert.ok(body.indexOf("return 'fresh'") < body.indexOf('backup(options.compose'));
  // Every failure after the backup names it and how to restore it.
  assert.match(body, /The Keycloak database from before the upgrade is in: \$\{backupPath\}/);
  assert.match(body, /pg_restore -U keycloak -d keycloak --clean --if-exists < "\$\{backupPath\}"/);
  // The one line for the users.
  assert.match(body, /demo users with an authenticator app \(TOTP\) must link it again at their next sign-in/);
  // Only realm `datropix`, only users: no credential is copied, no other realm or resource is imported.
  assert.match(upgradeText, /const REALM = 'datropix';/);
  assert.doesNotMatch(upgradeText, /credentials:/);
  assert.match(body, /ifResourceExists: 'FAIL',\n\s+users: keep\.map/);
});

test('realm upgrade never writes the app database (users.kc_subject is set once by a trigger) and never prints a secret', () => {
  const sql = [...upgradeText.matchAll(/"(SELECT [^"]+)"/g)].map((m) => m[1]);
  assert.equal(sql.length, 2);
  for (const statement of sql) assert.doesNotMatch(statement, /\b(INSERT|UPDATE|DELETE|ALTER|DROP|TRUNCATE|CREATE)\b/i);
  assert.doesNotMatch(upgradeText, /\$\{[^}]*\}[^\n]*(FROM|WHERE)/); // fixed query text, no value in SQL
  assert.match(upgradeText, /'exec', '-T', 'db', 'psql'/);
  for (const line of upgradeText.split('\n').filter((l) => /console\.(log|error)|say\(/.test(l))) {
    for (const [, expr] of line.matchAll(/\$\{([^}]*)\}/g)) assert.doesNotMatch(expr, /password|secret|token|env\b/i, line.trim());
  }
  // The backup goes into the gitignored state folder, owner-only.
  assert.match(upgradeText, /openSync\(path, 'w', 0o600\)/);
  execFileSync('git', ['check-ignore', '-q', 'infra/docker/demo/.state/keycloak-backup-20261213T000000Z.dump'], { cwd: repo });
});

test('realm upgrade logic: app-database id wins, then Keycloak id, else left to keycloak-setup; loopback only', () => {
  const { usersToKeep, assertLoopback, parseArgs } = upgradeModule;
  const keep = usersToKeep(
    { 'tenant.admin': 'kc-admin', 'employee.demo': 'kc-employee' },
    { 'employee.demo': 'db-employee', 'employee2.demo': 'db-employee2' },
  );
  assert.deepEqual(keep.map((u) => [u.username, u.id, u.source]), [
    ['tenant.admin', 'kc-admin', 'keycloak'],
    ['employee.demo', 'db-employee', 'app database'],
    ['employee2.demo', 'db-employee2', 'app database'],
  ]);
  assert.deepEqual(usersToKeep({}, {}), []);
  for (const ok of ['http://localhost:58280', 'http://127.0.0.1:58280', 'http://[::1]:58280']) assertLoopback(ok);
  for (const bad of ['https://id.datropix.example', 'http://10.0.0.5:8080', 'http://localhost.evil.test']) {
    assert.throws(() => assertLoopback(bad), /local demo only/, bad);
  }
  const parsed = parseArgs(['upgrade', '--env-file', 'e', '--kc', 'k', '--wait-seconds', '9', '--', 'docker', 'compose', '-f', 'x']);
  assert.equal(parsed.envFile, 'e');
  assert.equal(parsed.waitSeconds, '9');
  assert.deepEqual(parsed.compose, ['docker', 'compose', '-f', 'x']);
});

test('realm upgrade is a no-op when the realm file did not change (no Keycloak, no Docker call)', async () => {
  const { mkdtempSync, writeFileSync: write, rmSync } = await import('node:fs');
  const { tmpdir } = await import('node:os');
  const tmp = mkdtempSync(join(tmpdir(), 'demo-realm-'));
  try {
    const realmFile = join(tmp, 'realm.json');
    write(realmFile, '{"realm":"datropix"}\n');
    const options = { command: 'upgrade', envFile: join(tmp, 'missing.env'), kc: 'http://localhost:1', realmFile, state: join(tmp, 'state'),
      compose: ['a-command-that-does-not-exist'] };
    upgradeModule.record(options);
    assert.equal(upgradeModule.recordedFingerprint(options.state), upgradeModule.fingerprint(realmFile));
    assert.equal(await upgradeModule.upgrade(options), 'unchanged');
    // A changed file is no longer "unchanged": the upgrade then needs Keycloak (port 1: refused → error, not a no-op).
    write(realmFile, '{"realm":"datropix","changed":true}\n');
    await assert.rejects(upgradeModule.upgrade(options));
    await assert.rejects(upgradeModule.upgrade({ ...options, kc: 'http://10.0.0.5:1' }), /local demo only/);
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
});

test('CI keycloak-live runs the upgrade from the pre-T-0139 realm and signs in a password-only user', () => {
  const ci = read('.github/workflows/ci.yml');
  const job = ci.slice(ci.indexOf('\n  keycloak-live:'), ci.indexOf('\n  iac-guardrails:'));
  assert.match(job, /OLD_REALM_COMMIT: 52dd80f2a24485c3ef4b03c52e784142b7f8f782/);
  assert.match(job, /node infra\/docker\/demo\/keycloak-realm-upgrade\.mjs upgrade/);
  assert.match(job, /realm-upgrade\.live\.mjs before/);
  assert.match(job, /realm-upgrade\.live\.mjs after/);
  for (const expected of ['fresh', 'rebuilt', 'unchanged']) assert.match(job, new RegExp(`\\[ "\\$result" = ${expected} \\]`));
  assert.match(job, /docker compose -p "\$DEMO_PROJECT" down -v/);
  // KCT_URL only on the step: the keycloak-config suite before it must keep its own stack.
  assert.doesNotMatch(job.slice(0, job.indexOf('steps:')), /KCT_URL/);
  // The live check runs whenever the upgrade or its inputs change.
  assert.match(ci, /infra\/docker\/demo\/keycloak-\*\|infra\/docker\/demo\/demo-users\.mjs\|infra\/docker\/demo\/compose\*\.yml\|infra\/docker\/demo\/tests\/realm-upgrade\.live\.mjs\|scripts\/demo-up\.sh\) kc=\$\(\(kc \+ 1\)\)/);
  const live = read('infra/docker/demo/tests/realm-upgrade.live.mjs');
  assert.match(live, /acr_values: 'loa2'/);
  assert.match(live, /pages\.includes\('configure-totp'\)/);
  assert.match(live, /assert\.equal\(claims\.acr, 'loa1'/);
});

test('modules seed: throwaway admin session from the environment, deleted afterwards, after the api is up', () => {
  assert.match(modules, /const token = process\.env\.DEMO_SEED_TOKEN;/);
  assert.doesNotMatch(modules, /token: \{ type: 'string' \}/); // never on the command line
  assert.match(up, /DEMO_SEED_TOKEN="\$seed_token" node "\$demo\/seed-modules\.mjs"/);
  assert.match(up, /now\(\) \+ interval '15 minutes', now\(\), true, 900/);
  const insert = up.indexOf('INSERT INTO sessions');
  const run = up.indexOf('node "$demo/seed-modules.mjs"');
  const remove = up.indexOf('DELETE FROM sessions WHERE token_hash');
  assert.ok(up.indexOf('wait_http "http://127.0.0.1:$DEMO_API_PORT/health"') < insert && insert < run && run < remove);
  // The seed's failure is reported only after the session row is gone.
  assert.ok(remove < up.indexOf('[ "$seed_status" = 0 ] || die'));
  // Output: counts and error codes only (never a body, never the token).
  for (const line of modules.split('\n').filter((l) => /console\.(log|error)/.test(l))) {
    for (const [, expr] of line.matchAll(/\$\{([^}]*)\}/g)) assert.doesNotMatch(expr, /token|body|csrf|json/i, line.trim());
  }
  assert.doesNotMatch(modules, /console\.(log|error)\(\s*[^'`\s]/); // only literal / template text is printed
});

test('modules seed: idempotent (looked up by name before create) and synthetic (no personal data)', () => {
  assert.match(modules, /existing\.has\(pattern\.name_en\)/);
  assert.match(modules, /if \(published\.length > 0\) return;/);
  assert.match(modules, /if \(seen\.has\(spec\.title\)\) continue;/);
  assert.match(modules, /if \(type\?\.lifecycle === 'PUBLISHED'\) return;/);
  assert.doesNotMatch(modules, /@(?!demo\.example\.test)[a-z0-9-]+\.[a-z]/i); // no e-mail address
  assert.doesNotMatch(modules, /\b(05|9665)\d{8}\b/); // no phone number
  assert.doesNotMatch(modules, /\b[12]\d{9}\b/); // no national / iqama number
  // perf.yml runs it twice on a fresh database and requires the second run to create nothing.
  assert.match(perfCode, /second seed run is not idempotent/);
});

// T-0292 -------------------------------------------------------------------------------------------------------------
// The real keycloak-setup.mjs against a stub Keycloak that refuses what `refuse(username, attempt)` says.
async function runSetup(passwords, refuse) {
  const { mkdtempSync, writeFileSync, rmSync } = await import('node:fs');
  const { tmpdir } = await import('node:os');
  const { createServer } = await import('node:http');
  const { execFile } = await import('node:child_process');
  const tmp = mkdtempSync(join(tmpdir(), 'demo-setup-'));
  const envFile = join(tmp, 'demo.env');
  const { DEMO_USERS } = await import('../demo-users.mjs');
  const env = { DEMO_KC_ADMIN_PASSWORD: 'x', ...Object.fromEntries(DEMO_USERS.map((u) => [u.password, 'A'.repeat(24)])), ...passwords };
  writeFileSync(envFile, Object.entries(env).map(([k, v]) => `${k}=${v}\n`).join(''));
  const sent = {};
  const server = createServer(async (request, response) => {
    let body = '';
    for await (const chunk of request) body += chunk;
    const reply = (status, json, headers = {}) => { response.writeHead(status, { 'content-type': 'application/json', ...headers }); response.end(JSON.stringify(json)); };
    const path = request.url.split('?')[0];
    if (path.endsWith('/token')) return reply(200, { access_token: 't' });
    if (path.endsWith('/client-secret')) return reply(200, { value: 's' });
    if (path.endsWith('/clients')) return reply(200, [{ id: 'c' }]);
    if (path.endsWith('/users') && request.method === 'POST') {
      const user = JSON.parse(body);
      (sent[user.username] ??= []).push(user.credentials[0].value);
      const error = refuse(user.username, sent[user.username].length);
      if (error) return reply(400, { error, error_description: 'refused' });
      return reply(201, {}, { location: `http://kc/users/id-${user.username}` });
    }
    return reply(200, path.endsWith('/users') ? [] : {});
  });
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
  try {
    const result = await new Promise((resolve) => {
      execFile(process.execPath, [join(dir, 'keycloak-setup.mjs'), envFile, `http://127.0.0.1:${server.address().port}`, 'http://localhost:5180'],
        (error, stdout, stderr) => resolve({ code: error?.code ?? 0, stdout, stderr }));
    });
    const saved = Object.fromEntries(readFileSync(envFile, 'utf8').split('\n').filter(Boolean).map((l) => [l.slice(0, l.indexOf('=')), l.slice(l.indexOf('=') + 1)]));
    return { ...result, sent, saved };
  } finally {
    server.closeAllConnections();
    server.close();
    rmSync(tmp, { recursive: true, force: true });
  }
}
const BLACKLISTED = 'invalidPasswordBlacklistedMessage';

test('a generated password the blacklist filter refuses by chance is drawn again, saved, and never printed', async () => {
  const r = await runSetup({}, (username, attempt) => (username === 'tenant.admin' && attempt <= 2 ? BLACKLISTED : null));
  assert.equal(r.code, 0, r.stderr);
  assert.equal(r.sent['tenant.admin'].length, 3);
  assert.equal(new Set(r.sent['tenant.admin']).size, 3);
  assert.match(r.sent['tenant.admin'][2], /^[A-Za-z0-9]{24}$/);
  assert.equal(r.saved.DEMO_TENANT_ADMIN_PASSWORD, r.sent['tenant.admin'][2]);
  assert.equal(r.saved.DEMO_EMPLOYEE_PASSWORD, 'A'.repeat(24)); // the others keep theirs
  assert.equal(r.stdout.split('\n').filter((l) => /_sub=id-/.test(l)).length, 6);
  for (const password of r.sent['tenant.admin']) assert.ok(!`${r.stdout}${r.stderr}`.includes(password));
});

test('a chosen password is never replaced, another refusal is never retried, and a constant refusal ends', async () => {
  const chosen = await runSetup({ DEMO_TENANT_ADMIN_PASSWORD: 'password1234' }, () => BLACKLISTED);
  assert.equal(chosen.code, 1);
  assert.equal(chosen.saved.DEMO_TENANT_ADMIN_PASSWORD, 'password1234');
  assert.match(chosen.stderr, /choose another DEMO_TENANT_ADMIN_PASSWORD/);
  const short = await runSetup({}, () => 'invalidPasswordMinLengthMessage');
  assert.equal(short.code, 1);
  assert.equal(short.sent['tenant.admin'].length, 1);
  assert.match(short.stderr, /HTTP 400 \(invalidPasswordMinLengthMessage\)/);
  const always = await runSetup({}, () => BLACKLISTED);
  assert.equal(always.code, 1);
  assert.equal(always.sent['tenant.admin'].length, 5);
});

// A write that really fails halfway: the child may write files of 1 KiB at most (`ulimit -f`), the env file is larger.
async function withLargeEnv(use) {
  const { mkdtempSync, writeFileSync, readdirSync, rmSync } = await import('node:fs');
  const { tmpdir } = await import('node:os');
  const { spawnSync } = await import('node:child_process');
  const tmp = mkdtempSync(join(tmpdir(), 'demo-env-'));
  try {
    const envFile = join(tmp, 'demo.env');
    const text = `${Array.from({ length: 80 }, (_, i) => `DEMO_LINE_${i}=${'v'.repeat(24)}`).join('\n')}\n`;
    writeFileSync(envFile, text, { mode: 0o600 });
    const bash = (script, ...args) => spawnSync('bash', ['-c', script, 'bash', ...args], { encoding: 'utf8' });
    await use({ envFile, text, bash, files: () => readdirSync(tmp) });
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
}

test('setEnv: a write that fails leaves the env file whole; a good one keeps it owner-only', async () => {
  const { statSync } = await import('node:fs');
  await withLargeEnv(async ({ envFile, text, bash, files }) => {
    const code = `import(process.argv[1]).then((m) => m.setEnv(process.argv[2], 'DEMO_NEW', 'x')).catch((e) => { console.error(e.message); process.exit(1); })`;
    const script = (limit) => `${limit} exec "$1" -e "$2" "$3" "$4"`;
    const args = [process.execPath, code, join(dir, 'keycloak-password.mjs'), envFile];
    const failed = bash(script('ulimit -f 1;'), ...args);
    assert.ok(failed.status !== 0, 'the write was expected to fail');
    assert.equal(readFileSync(envFile, 'utf8'), text);
    const good = bash(script(''), ...args); // also clears a half-written file of the failed try
    assert.equal(good.status, 0, good.stderr);
    assert.equal(readFileSync(envFile, 'utf8'), `${text}DEMO_NEW=x\n`);
    assert.equal(statSync(envFile).mode & 0o777, 0o600);
    assert.deepEqual(files(), ['demo.env']);
  });
});

// The same function in every script that writes an env file.
for (const path of ['scripts/demo-up.sh', 'infra/docker/keycloak/up.sh', 'infra/docker/storage/dev-keys.sh', 'tests/keycloak-config/run.sh']) test(`${path} set_if_missing: a write that fails stops it and leaves the env file whole`, async () => {
  const body = /^set_if_missing\(\) \{\n[\s\S]*?^\}$/m.exec(read(path))[0];
  await withLargeEnv(async ({ envFile, text, bash, files }) => {
    const script = (limit) => `set -euo pipefail; umask 077; die() { echo "$1" >&2; exit 1; }; env_file="$1"\n${body}\n${limit}\nset_if_missing DEMO_NEW x; echo went-on`;
    const failed = bash(script("trap '' XFSZ; ulimit -f 1"), envFile);
    assert.notEqual(failed.status, 0);
    assert.doesNotMatch(failed.stdout, /went-on/);
    assert.match(failed.stderr, /could not be written/);
    assert.equal(readFileSync(envFile, 'utf8'), text);
    assert.deepEqual(files(), ['demo.env']);
    const good = bash(script(''), envFile);
    assert.equal(good.status, 0, good.stderr);
    assert.equal(readFileSync(envFile, 'utf8'), `${text}DEMO_NEW=x\n`);
    assert.equal(bash(script(''), envFile).status, 0); // already set: nothing added
    assert.equal(readFileSync(envFile, 'utf8'), `${text}DEMO_NEW=x\n`);
  });
});

// The real upgrade() against a stub Keycloak and a stub compose command. `answer(username, attempt)` = the error code of
// a refused password, a status number, or null (accepted).
async function runUpgrade(answer) {
  const { mkdtempSync, writeFileSync, rmSync } = await import('node:fs');
  const { tmpdir } = await import('node:os');
  const { createServer } = await import('node:http');
  const { DEMO_USERS } = await import('../demo-users.mjs');
  const tmp = mkdtempSync(join(tmpdir(), 'demo-upgrade-'));
  const envFile = join(tmp, 'demo.env');
  const before = { DEMO_KC_ADMIN_PASSWORD: 'x', ...Object.fromEntries(DEMO_USERS.map((u, i) => [u.password, `${i}`.repeat(24)])) };
  writeFileSync(envFile, Object.entries(before).map(([k, v]) => `${k}=${v}\n`).join(''));
  writeFileSync(join(tmp, 'realm.json'), '{}');
  writeFileSync(join(tmp, 'compose.sh'), 'case "$*" in *to_regclass*) echo t ;; *pg_dump*) echo dump ;; esac\n');
  const sent = {};
  const server = createServer(async (request, response) => {
    let body = '';
    for await (const chunk of request) body += chunk;
    const reply = (status, json) => { response.writeHead(status, { 'content-type': 'application/json' }); response.end(JSON.stringify(json)); };
    const { pathname, searchParams } = new URL(request.url, 'http://kc');
    if (pathname.endsWith('/token')) return reply(200, { access_token: 't' });
    if (pathname.endsWith('/partialImport')) return reply(200, { added: JSON.parse(body).users.length });
    if (pathname.endsWith('/users')) return reply(200, [{ id: `id-${searchParams.get('username')}` }]);
    const username = /\/users\/id-([^/]+)/.exec(pathname)?.[1];
    if (pathname.endsWith('/reset-password')) {
      (sent[username] ??= []).push(JSON.parse(body).value);
      const result = answer(username, sent[username].length);
      if (typeof result === 'number') return reply(result, {});
      return result ? reply(400, { error: result, error_description: body }) : reply(200, {});
    }
    return reply(200, username ? { username } : {});
  });
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
  const printed = [];
  const consoleError = console.error;
  console.error = (line) => printed.push(line);
  try {
    const outcome = await upgradeModule.upgrade({
      envFile, kc: `http://127.0.0.1:${server.address().port}`, realmFile: join(tmp, 'realm.json'), state: join(tmp, 'state'),
      compose: ['bash', join(tmp, 'compose.sh')],
    }).catch((error) => error);
    const saved = Object.fromEntries(readFileSync(envFile, 'utf8').split('\n').filter(Boolean).map((l) => l.split('=')));
    return { outcome, before, saved, sent, printed: `${printed.join('\n')}\n${outcome.message ?? ''}` };
  } finally {
    console.error = consoleError;
    server.closeAllConnections();
    server.close();
    rmSync(tmp, { recursive: true, force: true });
  }
}

test('realm upgrade: a password refused by chance is drawn again and saved', async () => {
  const r = await runUpgrade((username, attempt) => (username === 'tenant.admin' && attempt === 1 ? BLACKLISTED : null));
  assert.equal(r.outcome, 'rebuilt', r.printed);
  const [first, second] = r.sent['tenant.admin'];
  assert.equal(first, r.before.DEMO_TENANT_ADMIN_PASSWORD);
  assert.notEqual(second, first);
  assert.deepEqual(r.saved, { ...r.before, DEMO_TENANT_ADMIN_PASSWORD: second });
  for (const password of r.sent['tenant.admin']) assert.ok(!r.printed.includes(password));
});

test('realm upgrade that fails after a redraw: the env file has the old passwords again, as in the backup', async () => {
  const r = await runUpgrade((username, attempt) => {
    if (username === 'tenant.admin' && attempt === 1) return BLACKLISTED;
    return username === 'employee.demo' ? 500 : null;
  });
  assert.equal(r.sent['tenant.admin'].length, 2);
  assert.match(r.outcome.message, /HTTP 500[\s\S]*Restore it:/);
  assert.deepEqual(r.saved, r.before);
  assert.match(r.printed, /DEMO_TENANT_ADMIN_PASSWORD in the env file is the old one again/);
  for (const password of r.sent['tenant.admin']) assert.ok(!r.printed.includes(password));
});
