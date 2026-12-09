// Tests for private-paths.mjs (T-0057). Run: node --test .github/scripts/private-paths.test.mjs
// Fixtures are PATH NAMES only (no private content): fixtures/private-paths-bypass.txt = the 8 bypass candidates
// from claude-qa's T-0037 review (m2), each of which the old case-sensitive guard let through.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { findPrivate, RULES } from './private-paths.mjs';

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
    'backend/crates/connectors/jisr/src/lib.rs', 'docs/conversations.md',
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
