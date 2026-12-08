// Unit + fixture tests for touched-areas.mjs (T-0028). Run: node --test .github/scripts/touched-areas.test.mjs
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  REPORT_MARKER,
  buildReport,
  findOwner,
  globToRegExp,
  parseOwnership,
  renderMarkdown,
  safeCode,
} from './touched-areas.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const repoRoot = join(here, '..', '..');
const script = join(here, 'touched-areas.mjs');

const TABLE = `
| Path pattern | Owner | Second reviewer |
|--------------|-------|-----------------|
| ** | claude-orch | claude-qa |
| *.docx | claude-orch | — |
| package.json | claude-devops | claude-security |
| .github/** | claude-devops | claude-security |
| infra/** | claude-devops | claude-security |
| infra/docker/postgres/** | claude-db | claude-devops |
| backend/** | claude-backend | claude-qa |
| backend/crates/db/** | claude-db | claude-security |

Text after the table is ignored.
`;
const rows = parseOwnership(TABLE);
const ownerOf = (path) => findOwner(rows, path)?.owner ?? null;

test('parses every row with owner and second reviewer ("—" means none)', () => {
  assert.equal(rows.length, 8);
  assert.deepEqual(
    { pattern: rows[1].pattern, owner: rows[1].owner, secondReviewer: rows[1].secondReviewer },
    { pattern: '*.docx', owner: 'claude-orch', secondReviewer: null },
  );
  assert.equal(rows[3].secondReviewer, 'claude-security');
});

test('exact file pattern matches only that path', () => {
  assert.equal(ownerOf('package.json'), 'claude-devops');
  assert.equal(ownerOf('web/package.json'), 'claude-orch');
  assert.equal(ownerOf('package.json.bak'), 'claude-orch');
});

test('** glob matches any depth, * stays inside one segment', () => {
  assert.equal(ownerOf('.github/workflows/ci.yml'), 'claude-devops');
  assert.equal(ownerOf('.github/CI.md'), 'claude-devops');
  assert.equal(ownerOf('backend/crates/db/src/lib.rs'), 'claude-db');
  assert.equal(ownerOf('README.md'), 'claude-orch');
  assert.equal(ownerOf('plan.docx'), 'claude-orch');
  assert.ok(globToRegExp('*.docx').test('plan.docx'));
  assert.ok(!globToRegExp('*.docx').test('docs/plan.docx'));
  assert.ok(globToRegExp('**/*.md').test('a/b/c.md'));
  assert.ok(globToRegExp('**/*.md').test('c.md'));
  assert.ok(!globToRegExp('.github/**').test('.githubx/ci.yml'));
});

test('last matching row wins (specific row after general row overrides it)', () => {
  assert.equal(ownerOf('infra/README.md'), 'claude-devops');
  assert.equal(ownerOf('infra/docker/postgres/init.sql'), 'claude-db');
  assert.equal(findOwner(rows, 'infra/docker/postgres/init.sql').secondReviewer, 'claude-devops');
  assert.equal(ownerOf('backend/Cargo.toml'), 'claude-backend');
});

test('a path that matches no row is reported as unowned', () => {
  const noFallback = parseOwnership(readFileSync(join(here, 'fixtures', 'ownership-no-fallback.md'), 'utf8'));
  assert.equal(findOwner(noFallback, 'web/src/main.tsx'), null);
  const report = buildReport(noFallback, ['web/src/main.tsx', 'backend/src/main.rs']);
  assert.deepEqual(report.unowned, ['web/src/main.tsx']);
  assert.equal(report.groups.length, 1);
});

test('regex metacharacters in patterns are literal', () => {
  assert.ok(globToRegExp('a+b(c).md').test('a+b(c).md'));
  assert.ok(!globToRegExp('a.md').test('aXmd'));
});

test('report groups paths by owner, sorted, de-duplicated, with the marker first', () => {
  const report = buildReport(rows, ['.github/CI.md', 'backend/src/main.rs', '.github/CI.md', 'README.md']);
  assert.equal(report.total, 3);
  assert.deepEqual(report.groups.map((group) => group.owner), ['claude-backend', 'claude-devops', 'claude-orch']);
  const markdown = renderMarkdown(report);
  assert.ok(markdown.startsWith(`${REPORT_MARKER}\n`));
  assert.match(markdown, /### claude-devops — 1 path\(s\) · second reviewer: claude-security/);
  assert.match(markdown, /\| `\.github\/CI\.md` \| `\.github\/\*\*` \| claude-security \|/);
});

test('untrusted path text cannot break out of its code span or the table', () => {
  assert.equal(safeCode('a`b|c\nd'), '`a?b?c?d`');
  const markdown = renderMarkdown(buildReport(rows, ['docs/@someone `x`|y.md']));
  assert.match(markdown, /`docs\/@someone \?x\?\?y\.md`/);
});

test('malformed tables fail loudly', () => {
  assert.throws(() => parseOwnership('no table here'), /header/);
  assert.throws(() => parseOwnership('| Path pattern | Owner | Second reviewer |\n|---|---|---|\n'), /no rows/);
  assert.throws(
    () => parseOwnership('| Path pattern | Owner | Second reviewer |\n|---|---|---|\n| a/** | @someone | — |\n'),
    /not an agent id/,
  );
  assert.throws(
    () => parseOwnership('| Path pattern | Owner | Second reviewer |\n|---|---|---|\n| a/** | claude-qa |\n'),
    /3 cells/,
  );
});

test('the real OWNERSHIP.md parses and its first row is the ** fallback', () => {
  const real = parseOwnership(readFileSync(join(repoRoot, 'ai-workspace', 'team', 'OWNERSHIP.md'), 'utf8'));
  assert.equal(real[0].pattern, '**');
  assert.equal(findOwner(real, '.github/workflows/ci.yml').owner, 'claude-devops');
  assert.equal(findOwner(real, 'some/new/top-level/file.txt').owner, 'claude-orch');
});

function runCli(ownershipFile, paths) {
  const dir = mkdtempSync(join(tmpdir(), 'touched-areas-'));
  const pathsFile = join(dir, 'paths.z');
  const outFile = join(dir, 'report.md');
  writeFileSync(pathsFile, paths.map((path) => `${path}\0`).join(''));
  const result = spawnSync(process.execPath, [script, '--ownership', ownershipFile, '--paths', pathsFile, '--out', outFile], {
    encoding: 'utf8',
  });
  return { ...result, report: readFileSync(outFile, 'utf8') };
}

test('CLI fails (exit 1) when a changed path has no owner — fixture', () => {
  const result = runCli(join(here, 'fixtures', 'ownership-no-fallback.md'), ['backend/src/main.rs', 'web/src/main.tsx']);
  assert.equal(result.status, 1);
  assert.match(result.stderr, /Path has no owner::"web\/src\/main\.tsx"/);
  assert.match(result.report, /### ❌ No owner — 1 path\(s\)/);
});

test('CLI succeeds (exit 0) on the real OWNERSHIP.md, including an empty change list', () => {
  const ownership = join(repoRoot, 'ai-workspace', 'team', 'OWNERSHIP.md');
  assert.equal(runCli(ownership, ['.github/workflows/ci.yml', 'README.md']).status, 0);
  const empty = runCli(ownership, []);
  assert.equal(empty.status, 0);
  assert.match(empty.report, /No changed paths\./);
});
