// Tests for md-build-inputs.mjs (T-0106). Run: node --test .github/scripts/md-build-inputs.test.mjs
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { scanRepo, scanSource } from './md-build-inputs.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const repoRoot = join(here, '..', '..');

test('resolves an include_str! of a .md file against the including file folder', () => {
  const r = scanSource('tests/isolation/src/catalog.rs',
    'const DOC: &str =\n    include_str!("../../../backend/crates/db/SYSTEM_FUNCTIONS.md");\n');
  assert.deepEqual(r, { inputs: ['backend/crates/db/SYSTEM_FUNCTIONS.md'], unresolved: [] });
});

test('include_bytes!, raw strings, other delimiters, whitespace and a trailing comma all count', () => {
  const src = [
    '#[doc = include_str!(r#"../README.md"#)]',
    'const A: &[u8] = include_bytes! ( "docs/a.md" );',
    'const B: &str = include_str!{"./b.md"};',
    'const C: &str = include_str![',
    '    "c.md",',
    '];',
  ].join('\n');
  const r = scanSource('backend/crates/x/src/lib.rs', src);
  assert.deepEqual(r.unresolved, []);
  assert.deepEqual(r.inputs, [
    'backend/crates/x/README.md',
    'backend/crates/x/src/docs/a.md',
    'backend/crates/x/src/b.md',
    'backend/crates/x/src/c.md',
  ]);
});

test('non-markdown includes are ignored (only *.md decides the docs-only rule)', () => {
  const r = scanSource('backend/crates/db/src/testing.rs',
    'sqlx::raw_sql(include_str!("../bootstrap/roles.sql"));\nconst M: &str = include_str!("x.MD");');
  assert.deepEqual(r, { inputs: [], unresolved: [] });
});

test('fail closed: any argument that is not one plain literal is unresolved', () => {
  const cases = [
    'include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/SYSTEM_FUNCTIONS.md"))',
    'include_str!(DOC_PATH)',
    'include_str!("a\\u{2e}md")', // escape
    'include_str!("/abs/x.md")',
    'include_str!("C:/x.md")',
    'include_str!("")',
    'include_str!("a.md" "b.md")',
    'include_str!("../../../../../x.md")', // leaves the repo
  ];
  for (const c of cases) {
    const r = scanSource('backend/crates/x/src/lib.rs', `fn f() { ${c}; }`);
    assert.deepEqual(r.inputs, [], c);
    assert.deepEqual(r.unresolved, ['backend/crates/x/src/lib.rs:1'], c);
  }
});

test('mentions without an invocation are not includes (strings, docs, other macro names)', () => {
  const src = [
    '"sqlx query text is not a string literal, concat!/include_str! or an UPPER_CASE constant";',
    '/// True when an argument is a literal, `include_str!` or a constant',
    'argument.starts_with("include_str!")',
    'my_include_str!("x.md");',
    'include!(concat!(env!("OUT_DIR"), "/gen.rs"));', // Rust source include (clippy fixture f10)
  ].join('\n');
  assert.deepEqual(scanSource('tests/isolation/src/scan.rs', src), { inputs: [], unresolved: [] });
});

test('reports the line of an unresolved include', () => {
  const r = scanSource('a/b.rs', '\n\nconst X: &str = include_str!(concat!("a", ".md"));\n');
  assert.deepEqual(r.unresolved, ['a/b.rs:3']);
});

test('check of the check: on this tree SYSTEM_FUNCTIONS.md is a build input and nothing is unresolved', () => {
  const r = scanRepo(repoRoot);
  assert.ok(r.scanned > 0);
  assert.ok(r.inputs.includes('backend/crates/db/SYSTEM_FUNCTIONS.md'), JSON.stringify(r));
  assert.deepEqual(r.unresolved, []);
});

test('CLI prints JSON and refuses unknown arguments', () => {
  const script = join(here, 'md-build-inputs.mjs');
  const ok = spawnSync(process.execPath, [script, '--repo', repoRoot], { encoding: 'utf8' });
  assert.equal(ok.status, 0, ok.stderr);
  assert.ok(JSON.parse(ok.stdout).inputs.includes('backend/crates/db/SYSTEM_FUNCTIONS.md'));
  const bad = spawnSync(process.execPath, [script, '--nope'], { encoding: 'utf8' });
  assert.equal(bad.status, 2);
});
