// Unit tests for clippy-forcewarn-check.mjs (T-0043 round 3, semantic layer). Synthetic cargo JSON, no cargo needed.
// The end-to-end proof with real clippy runs in the rust job: clippy-forcewarn-fixture.mjs.
// Run: node --test .github/scripts/clippy-forcewarn-check.test.mjs
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseAllowList } from './clippy-allow-guard.mjs';
import { FORCE_WARN_FLAGS, checkHits, parseClippyJson } from './clippy-forcewarn-check.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const repoRoot = join(here, '..', '..');
const script = join(here, 'clippy-forcewarn-check.mjs');
const ciYml = readFileSync(join(repoRoot, '.github', 'workflows', 'ci.yml'), 'utf8');

function ciAllowList() {
  const lines = ciYml.split(/\r?\n/);
  const at = lines.findIndex((l) => /^\s*CLIPPY_ALLOW_LIST:\s*\|\s*$/.test(l));
  const indent = lines[at].search(/\S/);
  const body = [];
  for (const l of lines.slice(at + 1)) {
    if (l.trim() !== '' && l.search(/\S/) <= indent) break;
    body.push(l);
  }
  return body.join('\n');
}

/** One cargo `compiler-message` line. sites: [[file, line], ...] primary first, then expansion call sites. */
function msg(lint, sites, { target = 'api', level = 'warning' } = {}) {
  let span = null;
  for (const [file, line] of [...sites].reverse()) {
    span = { file_name: file, line_start: line, column_start: 5, is_primary: true, expansion: span ? { span } : null };
  }
  return JSON.stringify({
    reason: 'compiler-message',
    target: { name: target },
    message: { level, code: lint ? { code: lint } : null, spans: span ? [span] : [] },
  });
}
const done = (ok = true) => JSON.stringify({ reason: 'build-finished', success: ok });

const repo = '/repo';
const workspace = '/repo/backend';
const LIST = parseAllowList([
  'backend/bins/api/tests/** = disallowed_methods, disallowed_types',
  'backend/bins/api/src/routes.rs = disallowed_methods max=1 sites=2',
  'backend/bins/api/src/extract.rs = disallowed_types max=1 sites=3',
].join('\n'));
const BASE = [
  msg('clippy::disallowed_methods', [['bins/api/src/routes.rs', 65]]),
  msg('clippy::disallowed_methods', [['bins/api/src/routes.rs', 66]]),
  msg('clippy::disallowed_types', [['bins/api/src/extract.rs', 62]]),
  msg('clippy::disallowed_methods', [['bins/api/tests/http.rs', 82]]),
];
const runHits = (lines) => checkHits({ hits: parseClippyJson(lines.join('\n')).hits, workspace, repo, allowList: LIST });

test('ci.yml runs clippy with exactly the force-warn flags of every guarded lint, and the fixture proof', () => {
  assert.ok(ciYml.includes(`-- ${FORCE_WARN_FLAGS.join(' ')}`), `ci.yml must pass: -- ${FORCE_WARN_FLAGS.join(' ')}`);
  assert.match(ciYml, /node \.\.\/\.github\/scripts\/clippy-forcewarn-check\.mjs --json/);
  assert.match(ciYml, /node \.github\/scripts\/clippy-forcewarn-fixture\.mjs/);
});

test('the ci.yml allow-list has sites= caps on the two src files', () => {
  const list = parseAllowList(ciAllowList());
  for (const f of ['routes.rs', 'extract.rs']) {
    const e = list.find((x) => x.glob.endsWith(`src/${f}`));
    assert.ok(Number.isFinite(e.sites), `${f} needs sites=`);
  }
});

test('parse: only guarded clippy lints count; duplicates (lib + test target) are merged', () => {
  const r = parseClippyJson([
    ...BASE,
    BASE[0],
    msg('clippy::unwrap_used', [['bins/api/src/main.rs', 3]]),
    msg(null, [['bins/api/src/main.rs', 4]]),
    'Compiling api v0.1.0',
    done(),
  ].join('\n'));
  assert.equal(r.hits.length, 4);
  assert.equal(r.finished, true);
  assert.equal(r.errors, 0);
});

test('allowed uses within the caps pass', () => {
  const { violations, allowed } = runHits(BASE);
  assert.deepEqual(violations, []);
  assert.equal(allowed.length, 4);
});

test('a use in a file not on the list fails, whatever hid it from the normal run', () => {
  const { violations } = runHits([...BASE, msg('clippy::disallowed_methods', [['crates/kernel/src/lib.rs', 9]])]);
  assert.equal(violations.length, 1);
  assert.equal(violations[0].file, 'backend/crates/kernel/src/lib.rs');
  assert.match(violations[0].why, /not on the allow-list/);
});

test('a listed file may only use the lint its entry names', () => {
  const { violations } = runHits([...BASE, msg('clippy::disallowed_types', [['bins/api/src/routes.rs', 70]])]);
  assert.equal(violations.length, 1);
  assert.match(violations[0].why, /does not cover disallowed_types/);
});

test('sites=2: a third use site in routes.rs fails', () => {
  const { violations } = runHits([...BASE, msg('clippy::disallowed_methods', [['bins/api/src/routes.rs', 90]])]);
  assert.equal(violations.length, 1);
  assert.match(violations[0].why, /sites=2/);
});

test('every file of a macro expansion chain must be listed (macro defined in a listed file, used elsewhere)', () => {
  const { violations } = runHits([
    ...BASE,
    msg('clippy::disallowed_methods', [['bins/api/tests/common.rs', 5], ['crates/kernel/src/lib.rs', 20]]),
  ]);
  assert.equal(violations.length, 1);
  assert.match(violations[0].why, /crates\/kernel\/src\/lib\.rs is not on the allow-list/);
});

test('code from outside the repo or under target/ (include!, OUT_DIR) is never allowed', () => {
  const out = runHits([...BASE, msg('clippy::disallowed_methods', [['/tmp/elsewhere/x.inc', 1]])]);
  assert.match(out.violations[0].why, /outside the repository/);
  const gen = runHits([...BASE, msg('clippy::disallowed_methods', [['/repo/backend/target/debug/build/x/out/gen.rs', 1]])]);
  assert.match(gen.violations[0].why, /under target\//);
});

test('a stale entry (or a run without force-warn: no hits at all) fails', () => {
  const { violations } = runHits([]);
  assert.equal(violations.length, 3);
  for (const v of violations) assert.match(v.why, /matched no force-warn hit/);
});

test('CLI: exit 0 on the allowed set; exit 1 on a new use, a failed build, a missing list', () => {
  const dir = mkdtempSync(join(tmpdir(), 'forcewarn-'));
  const rel = (lines) => {
    const f = join(dir, `${Math.random()}.json`);
    writeFileSync(f, lines.join('\n'));
    return f;
  };
  const env = { ...process.env, CLIPPY_ALLOW_LIST: LIST.map((e) => `${e.glob} = ${e.lints.join(', ')}`).join('\n') };
  const cli = (file, e = env) =>
    spawnSync(process.execPath, [script, '--json', file, '--workspace', workspace, '--repo', repo], { env: e, encoding: 'utf8' });
  const ok = cli(rel([...BASE, done()]));
  assert.equal(ok.status, 0, ok.stdout + ok.stderr);
  const bad = cli(rel([...BASE, msg('clippy::disallowed_types', [['crates/db/src/lib.rs', 2]]), done()]));
  assert.equal(bad.status, 1);
  assert.match(bad.stdout, /::error file=backend\/crates\/db\/src\/lib\.rs,line=2/);
  assert.equal(cli(rel([...BASE, done(false)])).status, 1, 'failed build');
  assert.equal(cli(rel([...BASE])).status, 1, 'no build-finished line');
  assert.equal(cli(rel([...BASE, msg('E0425', [['bins/api/src/x.rs', 1]], { level: 'error' }), done()])).status, 1, 'error message');
  const noList = { ...env };
  delete noList.CLIPPY_ALLOW_LIST;
  assert.equal(cli(rel([...BASE, done()]), noList).status, 1, 'missing allow-list');
});
