// T-0066 tests for dockerfile-build-pin.mjs: parser directives read exactly as Docker reads them, and the
// backend/.dockerignore pin. Run: node --test .github/scripts/dockerfile-build-pin.test.mjs
// (The older allow-list / layer-2 tests live in clippy-forcewarn-check.test.mjs.) Every seed is one small edit of
// the REAL backend/Dockerfile or backend/.dockerignore, so the tests follow the files as they change.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { checkCanonical, checkDockerignore, dockerignoreLines, parserDirectives } from './dockerfile-build-pin.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const repoRoot = join(here, '..', '..');
const pin = join(here, 'dockerfile-build-pin.mjs');
const DOCKERFILE = join(repoRoot, 'backend', 'Dockerfile');
const IGNORE = join(repoRoot, 'backend', '.dockerignore');
const CANON = join(here, 'canonical', 'backend-Dockerfile.txt');
const CANON_IGNORE = join(here, 'canonical', 'backend-dockerignore.txt');
const real = readFileSync(DOCKERFILE, 'utf8');
const canon = readFileSync(CANON, 'utf8');
const realIgnore = readFileSync(IGNORE, 'utf8');
const canonIgnore = readFileSync(CANON_IGNORE, 'utf8');
const run = (args) => spawnSync(process.execPath, [pin, ...args], { encoding: 'utf8' });

const FIRST = real.split('\n')[0];
test('precondition: the real Dockerfile starts with a syntax directive and passes', () => {
  assert.match(FIRST, /^# syntax=/);
  assert.deepEqual(checkCanonical(real, canon), []);
  assert.deepEqual(parserDirectives(real).directives, [FIRST]);
});

// --- AC 1: what is before `# syntax=` -----------------------------------------------------------------------------
// Each seed puts something Docker treats as "end of the directive block" before a directive (or repeats one), so
// Docker would IGNORE that directive while the old check kept it. They must now fail.
const afterFirst = (insert) => real.replace(`${FIRST}\n`, insert);
const DIRECTIVE_SEEDS = [
  ['D1 ordinary comment before # syntax=', `# built by CI\n${FIRST}\n`],
  ['D2 blank line before # syntax=', `\n${FIRST}\n`],
  ['D3 whitespace-only line before # syntax=', ` \t\n${FIRST}\n`],
  ['D4 unknown key=value comment before # syntax=', `# owner=devops\n${FIRST}\n`],
  ['D5 # escape= after a blank line (Docker ignores it)', `${FIRST}\n\n# escape=\`\n`],
  ['D6 # syntax= repeated (Docker refuses the file)', `${FIRST}\n${FIRST}\n`],
  ['D7 directive-shaped comment in the middle of the file', `${FIRST}\n`],
];
for (const [name, insert] of DIRECTIVE_SEEDS) {
  test(`directives: refused — ${name}`, () => {
    let text = afterFirst(insert);
    if (name.startsWith('D7')) text = real.replace('WORKDIR /build', '# check=skip=all\nWORKDIR /build');
    const errors = checkCanonical(text, canon);
    assert.ok(errors.length > 0, 'accepted');
    assert.match(errors.join('\n'), /parser directive|Docker ignores it|given twice/);
  });
}

test('directives: a UTF-8 BOM before # syntax= is normalised (Docker drops it on line 1)', () => {
  assert.deepEqual(checkCanonical(`﻿${real}`, canon), []);
  assert.deepEqual(parserDirectives(`﻿${real}`).directives, [FIRST]);
});

test('directives: a directive spelled differently is a different shape (compared verbatim)', () => {
  for (const alt of [`  ${FIRST}`, FIRST.replace('# syntax=', '#SYNTAX = '), FIRST.replace('# syntax=', '# syntax= ')]) {
    const text = real.replace(FIRST, alt);
    assert.notDeepEqual(checkCanonical(text, canon), [], JSON.stringify(alt));
  }
});

test('directives: ordinary comments and blank lines AFTER the directive block stay cosmetic', () => {
  const text = real.replace(`${FIRST}\n`, `${FIRST}\n\n# a note for readers\n\n`).replace(/\n/g, '\r\n');
  assert.deepEqual(checkCanonical(text, canon), []);
});

test('directives CLI: --check exits 1 on a seed, --print refuses a seed (exit 1, nothing printed)', () => {
  const dir = mkdtempSync(join(tmpdir(), 'dockerpin-'));
  const bad = join(dir, 'Dockerfile');
  writeFileSync(bad, afterFirst(`# built by CI\n${FIRST}\n`));
  const c = run(['--check', bad, '--canonical', CANON]);
  assert.equal(c.status, 1, c.stdout + c.stderr);
  assert.match(c.stdout, /title=Dockerfile build pin::.*Docker ignores it/);
  const p = run(['--print', bad]);
  assert.equal(p.status, 1);
  assert.equal(p.stdout, '');
});

// --- AC 2: .dockerignore pinned like the Dockerfile ---------------------------------------------------------------
test('.dockerignore: the real file equals its canonical copy; --print-ignore reproduces the copy', () => {
  assert.deepEqual(checkDockerignore(realIgnore, canonIgnore), []);
  assert.equal(run(['--print-ignore', IGNORE]).stdout, canonIgnore.replace(/\r\n/g, '\n'));
  assert.ok(dockerignoreLines(realIgnore).includes('**/.env'), 'precondition: the env exclusion is pinned');
});

test('.dockerignore: cosmetic changes Docker ignores are accepted (comments at column 1, blanks, CRLF, BOM, spaces)', () => {
  const cosmetic = '﻿# header\n\n' + realIgnore.split('\n').map((l) => (l.startsWith('#') || l === '' ? l : `  ${l}  `))
    .join('\r\n') + '\r\n# trailer\n\n';
  assert.deepEqual(checkDockerignore(cosmetic, canonIgnore), []);
});

const IGNORE_SEEDS = [
  ['I1 a new exception lets more into the context', (t) => t.replace('!migrations/', '!migrations/\n!secrets/')],
  ['I2 the env-file exclusion removed', (t) => t.replace('**/.env\n', '')],
  ['I3 order changed (Docker applies patterns in order)', (t) => t.replace('*\n', '').replace('**/.env.*', '**/.env.*\n*')],
  ['I4 indented # is a PATTERN to Docker, not a comment', (t) => t.replace('**/target/', '  # **/target/')],
  ['I5 the leading * removed (deny-all becomes allow-all)', (t) => t.replace(/^\*\n/m, '')],
  ['I6 a pattern edited', (t) => t.replace('**/.env.*', '**/.env.local')],
];
for (const [name, edit] of IGNORE_SEEDS) {
  test(`.dockerignore: refused — ${name}`, () => {
    const text = edit(realIgnore);
    assert.notEqual(text, realIgnore, 'seed did not change the file');
    const errors = checkDockerignore(text, canonIgnore);
    assert.equal(errors.length, 1);
    assert.match(errors[0], /differs from its canonical copy/);
  });
}

test('.dockerignore CLI: exit 0 on the real file; 1 on a changed pattern; 1 when <Dockerfile>.dockerignore exists; 2 on bad usage', () => {
  const ok = run(['--check-ignore', IGNORE, '--canonical', CANON_IGNORE, '--dockerfile', DOCKERFILE]);
  assert.equal(ok.status, 0, ok.stdout + ok.stderr);
  const dir = mkdtempSync(join(tmpdir(), 'dockerignore-'));
  const changed = join(dir, '.dockerignore');
  writeFileSync(changed, realIgnore.replace('**/.env\n', ''));
  const df = join(dir, 'Dockerfile');
  writeFileSync(df, real);
  const r1 = run(['--check-ignore', changed, '--canonical', CANON_IGNORE, '--dockerfile', df]);
  assert.equal(r1.status, 1);
  assert.match(r1.stdout, /title=\.dockerignore pin::\.dockerignore differs/);
  // Same patterns, but a per-Dockerfile ignore file next to the Dockerfile overrides it in BuildKit.
  writeFileSync(changed, realIgnore);
  writeFileSync(join(dir, 'Dockerfile.dockerignore'), '*\n!.env\n');
  const r2 = run(['--check-ignore', changed, '--canonical', CANON_IGNORE, '--dockerfile', df]);
  assert.equal(r2.status, 1, r2.stdout);
  assert.match(r2.stdout, /Dockerfile\.dockerignore exists/);
  assert.equal(run(['--check-ignore', IGNORE, '--canonical', CANON_IGNORE]).status, 2);
});
