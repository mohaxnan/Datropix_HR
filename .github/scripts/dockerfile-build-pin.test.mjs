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
import {
  canonicalCopyErrors, charsetErrors, checkCanonical, checkDockerignore, dockerfileCharsetErrors, dockerignoreLines,
  parserDirectives,
} from './dockerfile-build-pin.mjs';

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
  assert.deepEqual(checkCanonical(`\u{FEFF}${real}`, canon), []);
  assert.deepEqual(parserDirectives(`\u{FEFF}${real}`).directives, [FIRST]);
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
  const cosmetic = '\u{FEFF}# header\n\n' + realIgnore.split('\n').map((l) => (l.startsWith('#') || l === '' ? l : `  ${l}  `))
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

// --- Round 2 (claude-security on #142): character gate, fail closed -------------------------------------------------
// JS trim() strips U+FEFF, Go strings.TrimSpace (Docker's .dockerignore reader) does not: `U+FEFF*` compared equal
// to `*` here while Docker read a pattern that matches nothing. Every seed below must now be REFUSED with a
// character error — never reach the (normalising) comparison.
const CHAR_ERR = /character U\+[0-9A-F]{4,} is not allowed/;
const IGNORE_CHAR_SEEDS = [
  ['C1 U+FEFF before the deny-all *', (t) => t.replace(/^\*$/m, '\u{FEFF}*')],
  ['C2 U+FEFF before **/.env', (t) => t.replace('**/.env\n', '\u{FEFF}**/.env\n')],
  ['C3 U+200B zero-width space after a pattern', (t) => t.replace('**/.env\n', '**/.env\u{200B}\n')],
  ['C4 U+200D / U+2060 joiners inside a pattern', (t) => t.replace('**/.env.*', '**/.e\u{200D}n\u{2060}v.*')],
  ['C5 U+00A0 no-break space (both trims strip it)', (t) => t.replace(/^\*$/m, '\u00A0*')],
  ['C6 U+0085 next-line (Go trims, JS keeps)', (t) => t.replace(/^\*$/m, '*\u0085')],
  ['C7 U+2028 line separator', (t) => t.replace(/^\*$/m, '*\u2028')],
  ['C8 U+202E bidi override', (t) => t.replace('**/target/', '\u{202E}**/target/')],
  ['C9 vertical tab / form feed', (t) => t.replace(/^\*$/m, '\v*\f')],
  ['C10 NUL and DEL', (t) => t.replace('**/target/', '**/target/\0\x7f')],
  ['C11 lone CR inside a line', (t) => t.replace(/^\*$/m, '*\r!secrets/')],
  ['C12 non-ASCII letter in a pattern (Arabic)', (t) => t.replace('**/.env.*', '**/.env.\u{639}')],
  ['C13 non-ASCII in a column-1 comment (no comment exception in .dockerignore)', (t) => `# \u{645}\u{644}\u{627}\u{62D}\u{638}\u{629}\n${t}`],
  ['C14 a second BOM (only one at byte 0 is Docker-stripped)', (t) => `\u{FEFF}\u{FEFF}${t}`],
];
for (const [name, edit] of IGNORE_CHAR_SEEDS) {
  test(`.dockerignore: refused (character gate) — ${name}`, () => {
    const text = edit(realIgnore);
    assert.notEqual(text, realIgnore, 'seed did not change the file');
    const errors = checkDockerignore(text, canonIgnore);
    assert.ok(errors.length > 0, 'accepted');
    assert.match(errors.join('\n'), CHAR_ERR);
  });
}

test('.dockerignore: every BMP character that JS trim() strips, or that is outside printable ASCII + tab, is refused', () => {
  let checked = 0;
  for (let cp = 0; cp <= 0xffff; cp++) {
    if (cp === 0x0a || cp === 0x09 || (cp >= 0x20 && cp <= 0x7e)) continue;
    if (cp >= 0xd800 && cp <= 0xdfff) continue; // lone surrogates: not valid UTF-8 input
    const ch = String.fromCodePoint(cp);
    const text = realIgnore.replace(/^\*$/m, `${ch}*`);
    assert.match(checkDockerignore(text, canonIgnore).join('\n'), CHAR_ERR, cpName(cp));
    checked++;
  }
  assert.ok(checked > 60000);
  // Astral planes too (tag characters, variation selectors supplement).
  for (const cp of [0xe0001, 0xe0020, 0xe0100, 0x1f600]) {
    assert.match(checkDockerignore(realIgnore.replace(/^\*$/m, `*${String.fromCodePoint(cp)}`), canonIgnore).join('\n'), CHAR_ERR);
  }
});
const cpName = (cp) => `U+${cp.toString(16).toUpperCase().padStart(4, '0')}`;

const DOCKERFILE_CHAR_SEEDS = [
  ['F1 U+FEFF before an instruction', (t) => t.replace('WORKDIR /build', '\u{FEFF}WORKDIR /build')],
  ['F2 U+200B inside the cargo build arguments', (t) => t.replace('--release', '--release\u{200B}')],
  ['F3 U+00A0 between instruction tokens', (t) => t.replace('WORKDIR /build', 'WORKDIR\u00A0/build')],
  ['F4 zero-width char in the # syntax= directive', (t) => t.replace(FIRST, `${FIRST}\u{200B}`)],
  ['F5 non-ASCII letter in a directive key', (t) => t.replace(FIRST, FIRST.replace('syntax', 's\u{443}ntax'))],
  ['F6 vertical tab in an instruction', (t) => t.replace('WORKDIR /build', 'WORKDIR\v/build')],
  ['F7 lone CR inside an instruction', (t) => t.replace('WORKDIR /build', 'WORKDIR /build\rRUN true')],
  ['F8 U+2028 in an instruction', (t) => t.replace('WORKDIR /build', 'WORKDIR /build\u2028')],
  ['F9 zero-width char in a comment line (comments allow text, not invisible chars)', (t) => t.replace('WORKDIR /build', '# note\u{200B}\nWORKDIR /build')],
  ['F10 bidi override in a comment line', (t) => t.replace('WORKDIR /build', '# \u{202E} note\nWORKDIR /build')],
  ['F11 NBSP before # (not a comment to this check: strict rule applies)', (t) => t.replace('WORKDIR /build', '\u00A0# note\nWORKDIR /build')],
  ['F12 non-ASCII text in a comment BEFORE the first instruction (directive area stays strict)',
    (t) => t.replace(`${FIRST}\n`, `${FIRST}\n# \u{645}\u{644}\u{627}\u{62D}\u{638}\u{629}\n`)],
];
for (const [name, edit] of DOCKERFILE_CHAR_SEEDS) {
  test(`Dockerfile: refused (character gate) — ${name}`, () => {
    const text = edit(real);
    assert.notEqual(text, real, 'seed did not change the file');
    const errors = checkCanonical(text, canon);
    assert.ok(errors.length > 0, 'accepted');
    assert.match(errors.join('\n'), CHAR_ERR);
  });
}

test('Dockerfile: readable non-ASCII text in an ordinary comment line stays cosmetic (Docker discards the line)', () => {
  assert.match(real, /[^\x00-\x7f]/, 'precondition: the real Dockerfile has non-ASCII in comments');
  assert.deepEqual(checkCanonical(real.replace('WORKDIR /build', '# \u{645}\u{644}\u{627}\u{62D}\u{638}\u{629} — \u{628}\u{646}\u{627}\u{621}\nWORKDIR /build'), canon), []);
  assert.deepEqual(dockerfileCharsetErrors(real), []);
  assert.deepEqual(charsetErrors(realIgnore, '.dockerignore'), []);
});

// T-0085 (claude-security note on #142): the committed canonical copies pass the same gate, with no exception.
test('canonical copies: both committed copies pass the strict gate (no BOM, LF only, printable ASCII + tab)', () => {
  assert.deepEqual(canonicalCopyErrors(canon, 'canonical Dockerfile copy'), []);
  assert.deepEqual(canonicalCopyErrors(canonIgnore, 'canonical .dockerignore copy'), []);
});

const CANON_SEEDS = [
  ['C1 U+200B inside an instruction', (t) => t.replace('WORKDIR /build', 'WORKDIR /build\u{200B}'), CHAR_ERR],
  ['C2 bidi override', (t) => t.replace('WORKDIR /build', '\u{202E}WORKDIR /build'), CHAR_ERR],
  ['C3 Cyrillic look-alike letter', (t) => t.replace('WORKDIR', 'W\u{41E}RKDIR'), CHAR_ERR],
  ['C4 readable non-ASCII text (no comment exception in a copy)', (t) => `${t}# \u{645}\u{644}\u{627}\u{62D}\u{638}\u{629}\n`, CHAR_ERR],
  ['C5 BOM at byte 0', (t) => `\u{FEFF}${t}`, /starts with a BOM/],
  ['C6 CRLF line ends', (t) => t.replace(/\n/g, '\r\n'), /contains a CR/],
];
for (const [name, edit, want] of CANON_SEEDS) {
  test(`canonical copies: refused — ${name}`, () => {
    const badCanon = edit(canon);
    assert.notEqual(badCanon, canon, 'seed did not change the copy');
    assert.match(checkCanonical(real, badCanon).join('\n'), want);
    const ignoreSeed = edit(canonIgnore.replace(/^\*$/m, 'WORKDIR /build'));
    assert.match(checkDockerignore(realIgnore, ignoreSeed).join('\n'), want);
  });
}

test('canonical copies CLI: --check / --check-ignore exit 1 when the copy carries a hidden character', () => {
  const dir = mkdtempSync(join(tmpdir(), 'dockercanon-'));
  const c = join(dir, 'canon.txt');
  writeFileSync(c, canon.replace('--release', '--release\u{200B}'));
  const r = run(['--check', DOCKERFILE, '--canonical', c]);
  assert.equal(r.status, 1, r.stdout + r.stderr);
  assert.match(r.stdout, CHAR_ERR);
  const ci = join(dir, 'canon-ignore.txt');
  writeFileSync(ci, `\u{FEFF}${canonIgnore}`);
  const ri = run(['--check-ignore', IGNORE, '--canonical', ci, '--dockerfile', DOCKERFILE]);
  assert.equal(ri.status, 1, ri.stdout + ri.stderr);
  assert.match(ri.stdout, /starts with a BOM/);
});

test('character gate CLI: --check / --check-ignore exit 1, --print / --print-ignore refuse (exit 1, nothing printed)', () => {
  const dir = mkdtempSync(join(tmpdir(), 'dockerchars-'));
  const df = join(dir, 'Dockerfile');
  writeFileSync(df, real.replace('WORKDIR /build', '\u{FEFF}WORKDIR /build'));
  const c = run(['--check', df, '--canonical', CANON]);
  assert.equal(c.status, 1, c.stdout + c.stderr);
  assert.match(c.stdout, CHAR_ERR);
  const p = run(['--print', df]);
  assert.equal(p.status, 1);
  assert.equal(p.stdout, '');
  const ig = join(dir, '.dockerignore');
  writeFileSync(ig, realIgnore.replace(/^\*$/m, '\u{FEFF}*'));
  writeFileSync(df, real);
  const ci = run(['--check-ignore', ig, '--canonical', CANON_IGNORE, '--dockerfile', df]);
  assert.equal(ci.status, 1, ci.stdout);
  assert.match(ci.stdout, CHAR_ERR);
  const pi = run(['--print-ignore', ig]);
  assert.equal(pi.status, 1);
  assert.equal(pi.stdout, '');
});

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
