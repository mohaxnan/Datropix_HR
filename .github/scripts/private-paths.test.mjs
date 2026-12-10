// Tests for private-paths.mjs (T-0057). Run: node --test .github/scripts/private-paths.test.mjs
// Fixtures are PATH NAMES only (no private content): fixtures/private-paths-bypass.txt = the 8 bypass candidates
// from claude-qa's T-0037 review (m2), each of which the old case-sensitive guard let through.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { findPrivate, historyEntries, RULES } from './private-paths.mjs';
import { DEFAULT_LIST, MIN_BYTES, contentHash, findPrivateContent, generate, readList } from './private-content.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const repoRoot = join(here, '..', '..');
const script = join(here, 'private-paths.mjs');
// One path per line; `#` lines are comments. Only line ends are trimmed: a trailing space inside a folder name is data.
const lines = (file) => readFileSync(join(here, 'fixtures', file), 'utf8').split('\n')
  .map((l) => l.replace(/\r$/, '')).filter((l) => l.length > 0 && !l.startsWith('#'));
const flagged = (path) => findPrivate([path]).length === 1;

// The guard of main before T-0057 (case-sensitive grep -E), kept here to prove each fixture was a real bypass.
const OLD = new RegExp([
  '^ai-workspace/conversations/', '^ai-workspace/knowledge/jisr/', '\\.docx$',
  '^ai-workspace/decisions/ADR-0006_', '^ai-workspace/decisions/ADR-0009_', '^ai-workspace/decisions/ADR-0012_',
  '^ai-workspace/specs/connector-jisr\\.md$', '^ai-workspace/tasks/[a-z]+/T-0003_', '^ai-workspace/tasks/[a-z]+/T-0017_',
  '^ai-workspace/tasks/[a-z]+/T-0023_', '^ai-workspace/team/notebooks/claude-jisr\\.md$',
  '^ai-workspace/reports/analysis/[0-9-]+_jisr-map-summary', '^ai-workspace/reports/analysis/[0-9-]+_blueprint-summary-ar\\.md$',
  '^ai-workspace/reports/reviews/[0-9-]+_blueprint-(review|recheck)\\.md$',
  '^ai-workspace/reports/security/2026-12-07_T-0009_security-review\\.md$',
].join('|'));

test('fixture holds exactly the 8 bypass candidates of the T-0037 review (m2)', () => {
  assert.equal(lines('private-paths-bypass.txt').length, 8);
});

for (const path of lines('private-paths-bypass.txt')) {
  test(`bypass candidate is now caught: ${path}`, () => {
    assert.equal(OLD.test(path), false, 'the old guard already caught it, so it is not a bypass fixture');
    assert.ok(flagged(path), `${path} is not flagged`);
  });
}

test('variants fixture is non-trivial (T-0057 review round)', () => {
  assert.ok(lines('private-paths-variants.txt').length >= 40);
});

for (const path of lines('private-paths-variants.txt')) {
  test(`variant is caught: ${JSON.stringify(path)}`, () => {
    assert.ok(flagged(path), `${path} is not flagged`);
  });
}

test('every path the old guard caught is still caught (no weakening)', () => {
  for (const path of [
    'ai-workspace/conversations/2026-12-01_owner.md', 'ai-workspace/knowledge/jisr/module-x.md', 'notes/a.docx',
    'ai-workspace/decisions/ADR-0006_x.md', 'ai-workspace/decisions/ADR-0009_x.md', 'ai-workspace/decisions/ADR-0012_x.md',
    'ai-workspace/specs/connector-jisr.md', 'ai-workspace/tasks/backlog/T-0003_x.md', 'ai-workspace/tasks/done/T-0017_x.md',
    'ai-workspace/tasks/blocked/T-0023_x.md', 'ai-workspace/team/notebooks/claude-jisr.md',
    'ai-workspace/reports/analysis/2026-12-07_jisr-map-summary.md', 'ai-workspace/reports/analysis/2026-12-07_blueprint-summary-ar.md',
    'ai-workspace/reports/reviews/2026-12-07_blueprint-review.md', 'ai-workspace/reports/reviews/2026-12-07_blueprint-recheck.md',
    'ai-workspace/reports/security/2026-12-07_T-0009_security-review.md',
  ]) {
    assert.ok(OLD.test(path), `test data: old guard should catch ${path}`);
    assert.ok(flagged(path), `${path} is no longer flagged`);
  }
});

test('wider forms are caught: case, separators, suffixes, other Office formats', () => {
  for (const path of [
    'AI-Workspace/conversations/x.md', 'ai-workspace/KNOWLEDGE/JISR-notes/x.md', 'x/Report.Xlsx', 'deck.pptx', 'old.doc',
    'ai-workspace/decisions/adr-0009-x.md', 'ai-workspace/decisions/ADR-0012.md', 'ai-workspace/specs/Connector-Jisr.txt',
    'ai-workspace/tasks/review/t-0017.md', 'ai-workspace/team/notebooks/Claude-Jisr.MD',
    'ai-workspace/reports/analysis/2026-12-08_1200_jisr-map-summary-v2.md',
    'ai-workspace/reports/reviews/2026-12-08_1200_Blueprint-Recheck-final.md',
    'ai-workspace/reports/security/2026-12-09_0900_t-0009-security-review.md',
    'backup/notes.zip', 'x.tar.gz', 'ai-workspace/decisions/ADR-0008_jisr-connector-product-v2.md',
    'ai-workspace/decisions/sub/ADR-0008_jisr-connector-product.md', 'ai-workspace/specs/connector-jisrx.md', 'ai-workspace/knowledge/jіsr/x.md', 'ai-workspace/conver​sations/x.md',
  ]) {
    assert.ok(flagged(path), `${path} is not flagged`);
  }
});

test('public look-alikes are NOT flagged', () => {
  for (const path of [
    'ai-workspace/decisions/ADR-0008_jisr-connector-product.md', 'ai-workspace/decisions/ADR-0060_x.md',
    'ai-workspace/reports/daily/2026-12-07_1800_claude-orch_blueprint-drafts.md',
    'ai-workspace/reports/reviews/2026-12-07_T-0009_review.md', 'ai-workspace/tasks/done/T-0009_database-migrations.md',
    'ai-workspace/tasks/done/T-0030_x.md', 'ai-workspace/tasks/backlog/T-00031_x.md', 'ai-workspace/tasks/done/T-0018_architecture-blueprint.md',
    'backend/crates/connectors/jisr/src/lib.rs', 'web/src/conversation.ts', 'packages/ui/src/Conversations.tsx',
    'browser-runner/src/jisr/login.ts', 'tests/e2e/specs/jisr-sync.spec.ts', 'infra/x/conversation.tf',
    'ai-workspace/tasks/done/test-3.md', 'ai-workspace/tasks/done/part-17_x.md', 'docs/adr-0016.md',
    'ai-workspace/reports/reviews/2026-12-10_T-0090_review-security.md',
    'ai-workspace/reports/daily/2026-12-08_1100_claude-research_t0001-t0003-blocked.md',
    'web/src/documents.ts', '.github/scripts/fixtures/private-paths-bypass.txt',
    '.github/scripts/fixtures/private-paths-variants.txt', 'ai-workspace/tasks/BOARD.md',
    'ai-workspace/decisions/ADR-0016_x.md', 'ai-workspace/decisions/ADR-0090_x.md', 'ai-workspace/tasks/done/T-0036_x.md',
    'ai-workspace/tasks/done/T-0170_x.md', 'ai-workspace/tasks/done/T-0230_x.md', 'ai-workspace/reports/analysis/.gitkeep',
    'ai-workspace/reports/daily/2026-12-08_2300_claude-db_t0036-t0032.md',
    'ai-workspace/reports/security/2026-12-08_1500_T-0040_threat-model-platform-core.md',
    'ai-workspace/reports/reviews/2026-12-09_T-0019_security-review.md', 'web/src/report.json', 'x/a.zip.md',
  ]) {
    assert.equal(flagged(path), false, `${path} is a false positive`);
  }
});

test('every rule compiles and has a reason', () => {
  for (const [source, why] of RULES) {
    assert.doesNotThrow(() => new RegExp(source, 'i'));
    assert.ok(why.length > 0);
  }
});

test('the current tree has no hit (no false positive) — CLI exit 0', () => {
  const files = spawnSync('git', ['ls-files', '-z'], { cwd: repoRoot });
  assert.equal(files.status, 0);
  const run = spawnSync(process.execPath, [script], { cwd: repoRoot, input: files.stdout, encoding: 'utf8' });
  assert.equal(run.status, 0, run.stdout + run.stderr);
  assert.match(run.stdout, /^OK: no private path tracked/);
});

test('CLI exits 1 and names every bypass fixture when they are fed in as tracked paths', () => {
  const input = lines('private-paths-bypass.txt').join('\0') + '\0';
  const run = spawnSync(process.execPath, [script], { cwd: repoRoot, input, encoding: 'utf8' });
  assert.equal(run.status, 1, run.stdout + run.stderr);
  for (const path of lines('private-paths-bypass.txt')) assert.ok(run.stdout.includes(JSON.stringify(path)), path);
});

test('CLI refuses an empty path list (exit 2), never a silent pass', () => {
  const run = spawnSync(process.execPath, [script], { cwd: repoRoot, input: '', encoding: 'utf8' });
  assert.equal(run.status, 2);
});

// --- T-0065: scope outside ai-workspace/, content layer, PR history ---------------------------------------------

test('T-0065 residual gap 2: document roots outside ai-workspace/ are in scope (code roots are not)', () => {
  for (const path of ['docs/conversations/x.md', 'knowledge/jisr/x.md', 'docs/jisr/x.md', 'docs/conversations.md',
    'notes/ADR-0006.md', 'docs/tasks/T-0003.md', 'reports/blueprint-review.md', 'T-0009_security-review.md']) {
    assert.ok(flagged(path), `${path} is not flagged`);
  }
  for (const path of ['backend/docs/conversations.md', 'web/jisr.md', '.github/x/T-0003.md']) {
    assert.equal(flagged(path), false, `${path}: code roots are out of the name rules' scope (content layer covers them)`);
  }
});

const git = (cwd, ...args) => {
  const r = spawnSync('git', ['-c', 'user.name=fixture', '-c', 'user.email=fixture@example.invalid',
    '-c', 'commit.gpgsign=false', '-c', 'core.autocrlf=false', ...args], { cwd, encoding: 'utf8' });
  assert.equal(r.status, 0, `git ${args.join(' ')}: ${r.stderr}`);
  return r.stdout.trim();
};
// Synthetic "private" text (no real content), long enough to be listed.
const SECRET_TEXT = '# Fixture document\n' + 'synthetic line for the content-layer fixture, nothing real here.\n'.repeat(8);
const tmp = () => mkdtempSync(join(tmpdir(), 'private-paths-'));
function listFor(...texts) {
  const dir = tmp();
  const file = join(dir, 'list.sha256');
  writeFileSync(file, '# test list\n' + texts.map((t) => contentHash(Buffer.from(t))).join('\n') + '\n');
  return file;
}

test('content layer: a renamed copy of a private file is caught (CRLF, BOM, trailing blanks normalised)', () => {
  const list = readList(listFor(SECRET_TEXT));
  const pub = tmp();
  mkdirSync(join(pub, 'docs'), { recursive: true });
  writeFileSync(join(pub, 'docs', 'hr-system-notes.md'), '﻿' + SECRET_TEXT.replace(/\n/g, '  \r\n') + '\r\n\r\n');
  writeFileSync(join(pub, 'docs', 'other.md'), SECRET_TEXT + 'one edited line\n');
  writeFileSync(join(pub, 'short.md'), 'short');
  const hits = findPrivateContent(pub, ['docs/hr-system-notes.md', 'docs/other.md', 'short.md', 'missing.md'], list);
  assert.deepEqual(hits.map((h) => h.path), ['docs/hr-system-notes.md']);
});

test('content layer: files under MIN_BYTES are never listed (a short text could be guessed from its hash)', () => {
  assert.equal(contentHash(Buffer.from('x'.repeat(MIN_BYTES - 1))), null);
  assert.match(contentHash(Buffer.from('x'.repeat(MIN_BYTES))), /^[0-9a-f]{64}$/);
});

test('content layer: CLI on a tree with a renamed private copy exits 1 and names it', () => {
  const pub = tmp();
  git(pub, 'init', '-q');
  writeFileSync(join(pub, 'renamed.md'), SECRET_TEXT);
  writeFileSync(join(pub, 'README.md'), 'public\n');
  const run = spawnSync(process.execPath, [script, '--hashes', listFor(SECRET_TEXT)],
    { cwd: pub, input: 'renamed.md\0README.md\0', encoding: 'utf8' });
  assert.equal(run.status, 1, run.stdout + run.stderr);
  assert.ok(run.stdout.includes('"renamed.md"'));
  assert.ok(!run.stdout.includes('"README.md"'));
});

test('content layer fails closed: missing, empty or malformed hash list → exit 2', () => {
  const dir = tmp();
  writeFileSync(join(dir, 'empty'), '# only a comment\n');
  writeFileSync(join(dir, 'bad'), 'not-a-hash\n');
  for (const list of [join(dir, 'nope'), join(dir, 'empty'), join(dir, 'bad')]) {
    const run = spawnSync(process.execPath, [script, '--hashes', list], { cwd: repoRoot, input: 'README.md\0', encoding: 'utf8' });
    assert.equal(run.status, 2, `${list}: ${run.stdout}${run.stderr}`);
  }
});

test('the committed hash list is well formed: opaque sha256 lines only, sorted, unique, non-trivial', () => {
  const text = readFileSync(DEFAULT_LIST, 'utf8');
  const data = text.split('\n').filter((l) => l && !l.startsWith('#'));
  assert.ok(data.length >= 50, `only ${data.length} hashes`);
  for (const l of data) assert.match(l, /^[0-9a-f]{64}$/);
  assert.deepEqual(data, [...new Set(data)].sort());
  assert.equal(readList(DEFAULT_LIST).size, data.length);
});

test('generator: lists private files, drops content already in public history (any version) and short files', () => {
  const priv = tmp();
  const pub = tmp();
  git(priv, 'init', '-q');
  git(pub, 'init', '-q');
  writeFileSync(join(priv, 'a.md'), SECRET_TEXT);
  writeFileSync(join(priv, 'shared.md'), 'public text\n'.repeat(30));
  writeFileSync(join(priv, 'old-public.md'), 'old public version\n'.repeat(30));
  writeFileSync(join(priv, 'tiny.md'), 'tiny');
  git(priv, 'add', '-A');
  writeFileSync(join(pub, 'shared.md'), 'public text\n'.repeat(30));
  writeFileSync(join(pub, 'file.md'), 'old public version\n'.repeat(30));
  git(pub, 'add', '-A');
  git(pub, 'commit', '-q', '-m', 'v1');
  writeFileSync(join(pub, 'file.md'), 'new public version\n'.repeat(30));
  git(pub, 'commit', '-q', '-am', 'v2');
  const res = generate(priv, pub);
  assert.equal(res.listed, 1);
  assert.equal(res.dropped, 2);
  assert.ok(res.text.includes(contentHash(Buffer.from(SECRET_TEXT))));
});

test('history: a private path or private content added and then deleted inside the range is still caught', () => {
  const repo = tmp();
  git(repo, 'init', '-q', '-b', 'main');
  writeFileSync(join(repo, 'README.md'), 'base\n');
  git(repo, 'add', '-A');
  git(repo, 'commit', '-q', '-m', 'base');
  const base = git(repo, 'rev-parse', 'HEAD');
  mkdirSync(join(repo, 'ai-workspace', 'conversations'), { recursive: true });
  writeFileSync(join(repo, 'ai-workspace', 'conversations', 'x.md'), 'fixture\n');
  writeFileSync(join(repo, 'notes.md'), SECRET_TEXT);
  git(repo, 'add', '-A');
  git(repo, 'commit', '-q', '-m', 'add');
  git(repo, 'rm', '-q', '-r', 'ai-workspace', 'notes.md');
  git(repo, 'commit', '-q', '-m', 'delete again');
  // The final tree is clean ...
  assert.deepEqual(git(repo, 'ls-files').split('\n'), ['README.md']);
  // ... but the history check over the range finds both.
  const run = spawnSync(process.execPath, [script, '--hashes', listFor(SECRET_TEXT), '--history', `${base}..HEAD`],
    { cwd: repo, encoding: 'utf8' });
  assert.equal(run.status, 1, run.stdout + run.stderr);
  assert.ok(run.stdout.includes('"ai-workspace/conversations/x.md"'));
  assert.ok(run.stdout.includes('"notes.md"'));
  // A clean range passes, and a merge commit's changes are read too.
  git(repo, 'checkout', '-q', '-b', 'side', base);
  writeFileSync(join(repo, 'ok.md'), 'ok\n');
  git(repo, 'add', '-A');
  git(repo, 'commit', '-q', '-m', 'ok');
  const clean = spawnSync(process.execPath, [script, '--hashes', listFor(SECRET_TEXT), '--history', `${base}..HEAD`],
    { cwd: repo, encoding: 'utf8' });
  assert.equal(clean.status, 0, clean.stdout + clean.stderr);
  git(repo, 'merge', '-q', '--no-ff', '--no-commit', 'main');
  writeFileSync(join(repo, 'evil-merge.md'), SECRET_TEXT);
  git(repo, 'add', '-A');
  git(repo, 'commit', '-q', '-m', 'merge');
  const merged = historyEntries(`${git(repo, 'rev-parse', 'side~1')}..HEAD`, repo);
  assert.ok(merged.paths.has('evil-merge.md'), 'a file added in a merge commit is read');
});

test('history: a bad range is an error (exit ≠ 0), never a pass', () => {
  const run = spawnSync(process.execPath, [script, '--history', 'no-such-rev..HEAD'], { cwd: repoRoot, encoding: 'utf8' });
  assert.notEqual(run.status, 0);
  const none = spawnSync(process.execPath, [script, '--history'], { cwd: repoRoot, encoding: 'utf8' });
  assert.equal(none.status, 2);
});
