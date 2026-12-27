// Tests for ci-scope.mjs (run: node --test .github/scripts/ci-scope.test.mjs). Node built-ins only.
import { execFileSync } from 'node:child_process';
import { mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import test from 'node:test';
import assert from 'node:assert/strict';
import { classify, isDocs, scanBackendRefs } from './ci-scope.mjs';

const NO_MD = { inputs: [], unresolved: [] };
const NO_WEB = { refs: [], unresolved: [] };
const scope = (paths, web = NO_WEB, md = NO_MD) => {
  const { rust, node, contract } = classify(paths, md, web);
  return { rust, node, contract };
};
const ALL = { rust: true, node: true, contract: true };

test('docs rule matches the changes job (ai-workspace/ or *.md, build inputs excepted)', () => {
  assert.equal(isDocs('ai-workspace/STATUS.md', NO_MD), true);
  assert.equal(isDocs('web/README.md', NO_MD), true);
  assert.equal(isDocs('backend/crates/db/SYSTEM_FUNCTIONS.md', { inputs: ['backend/crates/db/SYSTEM_FUNCTIONS.md'], unresolved: [] }), false);
  assert.equal(isDocs('docs/x.md', { inputs: [], unresolved: ['a.rs:1'] }), false);
  assert.equal(isDocs('ai-workspace/odd\nname', NO_MD), false);
});

test('web-only change: no rust, no contract, node yes', () => {
  assert.deepEqual(scope(['web/src/App.tsx', 'web/src/App.test.tsx', 'ai-workspace/x.md']), { rust: false, node: true, contract: false });
  assert.deepEqual(scope(['packages/i18n/src/ar.json', 'tests/e2e/specs/a.spec.ts']), { rust: false, node: true, contract: false });
});

test('api-client or root npm files keep the contract check', () => {
  assert.deepEqual(scope(['packages/api-client/src/schema.ts']), { rust: false, node: true, contract: true });
  assert.deepEqual(scope(['package-lock.json']), { rust: false, node: true, contract: true });
  assert.deepEqual(scope(['package.json', 'web/src/a.ts']), { rust: false, node: true, contract: true });
});

test('backend-only change: no node unless the web reads that file', () => {
  const web = { refs: ['backend/crates/access/src/catalog.rs', 'backend/crates/custody'], unresolved: [] };
  assert.deepEqual(scope(['backend/crates/payroll/src/lib.rs'], web), { rust: true, node: false, contract: true });
  assert.deepEqual(scope(['backend/crates/access/src/catalog.rs'], web), ALL);
  assert.deepEqual(scope(['backend/crates/custody/src/receipts.rs'], web), ALL);
  assert.deepEqual(scope(['backend/crates/custodyx/src/a.rs'], web), { rust: true, node: false, contract: true });
});

test('unresolved web reference: every backend change needs node (fail closed)', () => {
  assert.deepEqual(scope(['backend/crates/payroll/src/lib.rs'], { refs: [], unresolved: ['web/a.ts:3'] }), ALL);
});

test('anything outside the known roots needs every job family', () => {
  for (const p of ['.github/workflows/ci.yml', 'infra/x.tf', 'contracts/openapi.yaml', 'tests/isolation/src/a.rs', 'rust-toolchain.toml', '.nvmrc', 'mobile/App.tsx', 'scripts/demo-up.sh']) {
    assert.deepEqual(scope([p]), ALL, p);
  }
  assert.deepEqual(scope(['web/a.ts', 'backend/b.rs']), ALL);
});

test('no changed path at all → everything (same as the changes job)', () => {
  assert.deepEqual(scope([]), ALL);
});

test('h795-2: only docs paths → everything (the changes job handles docs-only; reaching here = drift, fail closed)', () => {
  assert.deepEqual(scope(['ai-workspace/a.md', 'README.md']), ALL);
  assert.deepEqual(scope(['web/README.md']), ALL);
});

test('a markdown build input is code', () => {
  const md = { inputs: ['backend/crates/db/SYSTEM_FUNCTIONS.md'], unresolved: [] };
  assert.deepEqual(scope(['backend/crates/db/SYSTEM_FUNCTIONS.md'], NO_WEB, md), { rust: true, node: false, contract: true });
});

test('scan: literal paths, folders, bare backend/, unresolved forms, possessive ignored', () => {
  const r = scanBackendRefs([
    { file: 'web/a.test.ts', text: "readFileSync(resolve(__dirname, '../../../../backend/crates/access/src/catalog.rs'))" },
    { file: 'web/b.ts', text: '/** as backend/crates/custody/src/ builds it. */\n// the backend\'s rules' },
    { file: 'web/c.ts', text: 'const root = `${x}/backend/${y}`;' },
    { file: 'web/d.ts', text: "join(root, 'backend', 'crates')" },
    { file: 'web/e.ts', text: 'const p = "..\\\\backend\\\\crates";' },
  ]);
  assert.deepEqual(r.refs, ['backend', 'backend/crates/access/src/catalog.rs', 'backend/crates/custody/src']);
  assert.deepEqual(r.unresolved, ['web/d.ts:1', 'web/e.ts:1']);
});

test('this tree: the scan finds the known web→backend reads', () => {
  const repo = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
  const dir = mkdtempSync(join(tmpdir(), 'ci-scope-'));
  const changed = join(dir, 'changed.z');
  const md = join(dir, 'md.json');
  writeFileSync(changed, 'backend/crates/access/src/catalog.rs\0');
  writeFileSync(md, JSON.stringify(NO_MD));
  const out = JSON.parse(
    execFileSync(process.execPath, [join(repo, '.github/scripts/ci-scope.mjs'), '--repo', repo, '--changed', changed, '--md-inputs', md], { encoding: 'utf8' }),
  );
  assert.ok(out.webReadsBackend.refs.includes('backend/crates/access/src/catalog.rs'));
  assert.ok(out.webReadsBackend.refs.includes('backend/crates/payroll/src/payslip_pdf.rs'));
  // (unresolved forms are allowed: they only make every backend change run node)
  assert.equal(out.node, true); // the roles test reads catalog.rs
});
