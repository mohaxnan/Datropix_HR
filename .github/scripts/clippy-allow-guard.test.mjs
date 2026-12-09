// Unit + fixture tests for clippy-allow-guard.mjs (T-0043).
// Run: node --test .github/scripts/clippy-allow-guard.test.mjs
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { check, parseAllowList, scanRust, scanToml } from './clippy-allow-guard.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const repoRoot = join(here, '..', '..');
const script = join(here, 'clippy-allow-guard.mjs');

/** The CLIPPY_ALLOW_LIST block exactly as written in .github/workflows/ci.yml (the single source of truth). */
function ciAllowList() {
  const lines = readFileSync(join(repoRoot, '.github', 'workflows', 'ci.yml'), 'utf8').split(/\r?\n/);
  const at = lines.findIndex((l) => /^\s*CLIPPY_ALLOW_LIST:\s*\|\s*$/.test(l));
  assert.notEqual(at, -1, 'ci.yml has no CLIPPY_ALLOW_LIST: | block');
  const indent = lines[at].search(/\S/);
  const body = [];
  for (const l of lines.slice(at + 1)) {
    if (l.trim() !== '' && l.search(/\S/) <= indent) break;
    body.push(l);
  }
  return body.join('\n');
}

/** Builds a throwaway repo with a backend/ tree. files: { 'backend/x.rs': 'text' }. */
function fixture(files) {
  const repo = mkdtempSync(join(tmpdir(), 'clippy-guard-'));
  for (const [path, text] of Object.entries(files)) {
    mkdirSync(dirname(join(repo, path)), { recursive: true });
    writeFileSync(join(repo, path), text);
  }
  return repo;
}

const CLEAN = {
  'backend/Cargo.toml': '[workspace.lints.clippy]\nall = { level = "warn", priority = -1 }\nunwrap_used = "warn"\n',
  'backend/clippy.toml': 'disallowed-methods = []\n',
  'backend/bins/api/src/routes.rs':
    '// one fallback place\n#[allow(clippy::disallowed_methods)]\npub fn finish() {}\n',
  'backend/bins/api/src/extract.rs': '#![allow(clippy::disallowed_types)] // the wrapper\n',
  'backend/bins/api/tests/http.rs': '#![allow(clippy::disallowed_methods, clippy::disallowed_types)]\n',
};

const run = (repo, extra = {}) => check({ root: join(repo, 'backend'), repo, allowList: parseAllowList(ciAllowList()), ...extra });

test('the allow-list in ci.yml parses and covers only the two guarded lints', () => {
  const list = parseAllowList(ciAllowList());
  assert.ok(list.length >= 1);
  for (const e of list) for (const l of e.lints) assert.match(l, /^disallowed_(methods|types)$/);
});

test('the real backend/ passes with the allow-list from ci.yml', () => {
  const r = check({ root: join(repoRoot, 'backend'), repo: repoRoot, allowList: parseAllowList(ciAllowList()) });
  assert.deepEqual(r.violations, []);
  assert.ok(r.allowed.length >= 1, 'expected the known switch-offs (routes.rs, extract.rs, tests) to be found');
});

test('a clean fixture passes (listed files, the allowed lint, within max)', () => {
  const r = run(fixture(CLEAN));
  assert.deepEqual(r.violations, []);
  assert.equal(r.allowed.length, 4);
});

test('NEW allow in an unlisted file fails — fixture', () => {
  const repo = fixture({ ...CLEAN, 'backend/bins/api/src/handlers.rs': '#[allow(clippy::disallowed_methods)]\nfn r() {}\n' });
  const r = run(repo);
  assert.equal(r.violations.length, 1);
  assert.equal(r.violations[0].file, 'backend/bins/api/src/handlers.rs');
  assert.equal(r.violations[0].line, 1);
  assert.match(r.violations[0].why, /not on the allow-list/);
});

test('CLI exits 1 on a new allow and 0 on the clean fixture', () => {
  const env = { ...process.env, CLIPPY_ALLOW_LIST: ciAllowList() };
  const clean = fixture(CLEAN);
  const ok = spawnSync(process.execPath, [script, '--root', join(clean, 'backend'), '--repo', clean], { env, encoding: 'utf8' });
  assert.equal(ok.status, 0, ok.stdout + ok.stderr);
  const dirty = fixture({ ...CLEAN, 'backend/crates/kernel/src/lib.rs': '#![allow(clippy::disallowed_types)]\n' });
  const bad = spawnSync(process.execPath, [script, '--root', join(dirty, 'backend'), '--repo', dirty], { env, encoding: 'utf8' });
  assert.equal(bad.status, 1, bad.stdout + bad.stderr);
  assert.match(bad.stdout, /::error file=backend\/crates\/kernel\/src\/lib\.rs,line=1/);
});

test('CLI fails loudly when the allow-list is missing or malformed', () => {
  const repo = fixture(CLEAN);
  for (const list of [undefined, '', '# only a comment', 'backend/** = disallowed_methods max=x', 'backend/** = clippy_all']) {
    const env = { ...process.env };
    if (list === undefined) delete env.CLIPPY_ALLOW_LIST;
    else env.CLIPPY_ALLOW_LIST = list;
    const r = spawnSync(process.execPath, [script, '--root', join(repo, 'backend'), '--repo', repo], { env, encoding: 'utf8' });
    assert.equal(r.status, 1, `list ${JSON.stringify(list)}: ${r.stdout}${r.stderr}`);
  }
});

test('multi-line, expect(...) and cfg_attr(...) forms are all caught', () => {
  assert.equal(scanRust('#[allow(\n    clippy::unwrap_used,\n    clippy::disallowed_types,\n)]\nfn f() {}').length, 1);
  assert.deepEqual(scanRust('x\n#[expect(clippy::disallowed_methods)]'), [{ line: 2, lint: 'disallowed_methods' }]);
  assert.equal(scanRust('#[cfg_attr(test, allow(clippy::disallowed_methods))]').length, 1);
  assert.equal(scanRust('# ! [ allow ( clippy :: disallowed_types ) ]').length, 1);
  assert.equal(scanRust('#[allow(clippy::disallowed_method)]')[0].lint, 'disallowed_methods'); // old name
});

test('warn/deny/forbid and other lints are not switch-offs', () => {
  assert.deepEqual(scanRust('#[warn(clippy::disallowed_methods)]\n#[deny(clippy::disallowed_types)]'), []);
  assert.deepEqual(scanRust('#[allow(clippy::unwrap_used)]\n#[allow(dead_code)]'), []);
  assert.deepEqual(scanRust('let v = a[0]; #[derive(Debug)] struct S;'), []);
});

test('group switch-offs (clippy::all, clippy::style) fail even in a listed file', () => {
  const repo = fixture({ ...CLEAN, 'backend/bins/api/tests/probe.rs': '#![allow(clippy::all)]\n' });
  const r = run(repo);
  assert.equal(r.violations.length, 1);
  assert.match(r.violations[0].why, /clippy::all/);
  assert.equal(scanRust('#[allow(clippy::style)]')[0].lint, 'style');
});

test('a listed file may only switch off the lints its entry names', () => {
  const repo = fixture({ ...CLEAN, 'backend/bins/api/src/routes.rs': '#[allow(clippy::disallowed_types)]\nfn f() {}\n' });
  const r = run(repo);
  assert.equal(r.violations.length, 1);
  assert.match(r.violations[0].why, /does not cover disallowed_types/);
});

test('max=1: a second fallback allow in routes.rs fails', () => {
  const routes = `${CLEAN['backend/bins/api/src/routes.rs']}#[allow(clippy::disallowed_methods)]\npub fn another() {}\n`;
  const r = run(fixture({ ...CLEAN, 'backend/bins/api/src/routes.rs': routes }));
  assert.equal(r.violations.length, 1);
  assert.equal(r.violations[0].line, 4);
  assert.match(r.violations[0].why, /at most 1/);
});

test('Cargo.toml [lints.clippy] = "allow" and rustflags -A in .cargo/config.toml fail', () => {
  assert.deepEqual(scanToml('[lints.clippy]\ndisallowed_methods = "allow"\n'), [{ line: 2, lint: 'disallowed_methods' }]);
  assert.equal(scanToml('[workspace.lints.clippy]\nall = { level = "allow", priority = -1 }\n').length, 1);
  assert.equal(scanToml('[workspace.lints.clippy]\nall = { level = "warn", priority = -1 }\n').length, 0);
  assert.equal(scanToml('[lints.rust]\ndisallowed_methods = "allow"\n').length, 0); // not the clippy table
  assert.equal(scanToml('[build]\nrustflags = ["-A", "clippy::disallowed_types"]\n').length, 1);
  assert.equal(scanToml('[build]\nrustflags = ["--cap-lints=allow"]\n').length, 1);
  const repo = fixture({ ...CLEAN, 'backend/.cargo/config.toml': '[build]\nrustflags = ["-Aclippy::disallowed_methods"]\n' });
  assert.deepEqual(run(repo).violations.map((v) => v.lint), ['cargo-config', 'disallowed_methods']);
});

// --- Second-round forms (PR #41 review, claude-qa + claude-security). Seeded violations, one per form. ---

test('rustc group `warnings` in an allow/expect/cfg_attr attribute fails, even in a listed file', () => {
  assert.deepEqual(scanRust('#[allow(warnings)]\nfn f() {}'), [{ line: 1, lint: 'warnings' }]);
  assert.equal(scanRust('#![expect(warnings)]')[0].lint, 'warnings');
  assert.equal(scanRust('#[cfg_attr(test, allow(unused, warnings))]')[0].lint, 'warnings');
  assert.deepEqual(scanRust('#[deny(warnings)]\n#[allow(clippy::warnings_like_name)]'), []);
  const r = run(fixture({ ...CLEAN, 'backend/bins/api/tests/probe.rs': '#![allow(warnings)]\n' }));
  assert.equal(r.violations.length, 1);
  assert.match(r.violations[0].why, /`warnings`/);
});

test('lint attribute built from a macro metavariable fails (definition and call site)', () => {
  const seeded = [
    'macro_rules! m { ($l:ident, $i:item) => { #[allow(clippy::$l)] $i }; }',
    'm!(disallowed_methods, fn f() {});',
  ].join('\n');
  const hits = scanRust(seeded);
  assert.deepEqual(hits.map((h) => h.lint).sort(), ['bare-lint-name', 'macro-built']);
  assert.equal(scanRust('macro_rules! m { ($($t:tt)*) => { #[allow($($t)*)] fn f() {} }; }')[0].lint, 'macro-built');
  // whole attribute passed in by the caller: the caller's tokens are caught outside the attribute
  assert.equal(scanRust('m!(allow(warnings), fn f() {});')[0].lint, 'bare-lint-name');
  assert.equal(scanRust('m!(allow(clippy::all), fn f() {});')[0].lint, 'bare-lint-name');
  const r = run(fixture({ ...CLEAN, 'backend/bins/api/tests/probe.rs': seeded }));
  assert.equal(r.violations.length, 2, 'never allowed, even in a listed file');
});

test('the usual $(#[$meta])* pass-through and comments/strings are not switch-offs', () => {
  assert.deepEqual(scanRust('macro_rules! id { ($(#[$meta:meta])* $n:ident) => { $(#[$meta])* pub struct $n; }; }'), []);
  assert.deepEqual(scanRust('// #[allow(clippy::disallowed_methods)] disallowed_types\n/* allow(warnings) /* nested */ */\nfn f() {}'), []);
  assert.deepEqual(scanRust('#[doc = "allow(clippy::disallowed_methods)"]\nconst S: &str = r#"disallowed_types"#;\nconst C: char = \'"\';'), []);
  // a string or char before a real attribute on the same line does not hide it
  assert.equal(scanRust('const S: &str = "//"; const C: char = \'"\'; #[allow(clippy::disallowed_methods)] fn f() {}').length, 1);
});

test('TOML dotted keys and inline tables under [lints] / [workspace.lints] fail', () => {
  assert.deepEqual(scanToml('[lints]\nclippy.disallowed_methods = "allow"\n'), [{ line: 2, lint: 'disallowed_methods' }]);
  assert.equal(scanToml('[workspace.lints]\nclippy = { disallowed_types = "allow" }\n')[0].lint, 'disallowed_types');
  assert.equal(scanToml('[workspace]\nlints.clippy.all = { level = "allow", priority = -1 }\n')[0].lint, 'all');
  assert.equal(scanToml('lints = { clippy = { style = "allow" } }\n')[0].lint, 'style');
  assert.equal(scanToml('[lints.clippy.disallowed_methods]\nlevel = "allow"\n')[0].lint, 'disallowed_methods');
  assert.equal(scanToml('[lints.rust]\nwarnings = "allow"\n')[0].lint, 'warnings');
  assert.equal(scanToml('[build]\nrustflags = ["-A", "warnings"]\n')[0].lint, 'warnings');
  assert.deepEqual(scanToml('[lints]\nworkspace = true\n[lints.clippy]\nunwrap_used = "allow"\nall = "warn"\n'), []);
});

test('repo-root .cargo/config[.toml] is scanned; #[path] in backend/ fails', () => {
  for (const name of ['config.toml', 'config']) {
    const repo = fixture({ ...CLEAN, [`.cargo/${name}`]: '[build]\nrustflags = ["-A", "clippy::disallowed_methods"]\n' });
    const r = run(repo);
    assert.deepEqual(r.violations.map((v) => v.lint), ['cargo-config', 'disallowed_methods'], name);
    for (const v of r.violations) assert.equal(v.file, `.cargo/${name}`);
  }
  const r = run(fixture({ ...CLEAN, 'backend/crates/kernel/src/lib.rs': '#[path = "../../x.rs"]\nmod x;\n' }));
  assert.equal(r.violations.length, 1);
  assert.equal(r.violations[0].lint, 'path-attr');
});

// --- Third round (PR #41 review @ 291e564). The semantic layer (clippy --force-warn) is the root fix and is
// proven in the rust job by clippy-forcewarn-fixture.mjs; the text layer below is defence in depth and the only
// layer for config files. Seeded fixture: .github/scripts/fixtures/clippy-forcewarn (forms f01..f10).

const forceWarnFixture = join(here, 'fixtures', 'clippy-forcewarn');

test('text layer also reports every seeded fixture crate f01..f10', () => {
  const fixtureList = parseAllowList('.github/scripts/fixtures/clippy-forcewarn/allowed/src/lib.rs = disallowed_methods max=1');
  const r = check({ root: forceWarnFixture, repo: repoRoot, allowList: fixtureList });
  const prefix = '.github/scripts/fixtures/clippy-forcewarn/';
  assert.deepEqual(r.allowed.map((a) => a.file), [`${prefix}allowed/src/lib.rs`]);
  const crates = new Set(r.violations.map((v) => v.file.slice(prefix.length).split('/')[0]));
  for (const c of ['f01', 'f02', 'f03', 'f04', 'f06', 'f07', 'f08', 'f09', 'f10']) assert.ok(crates.has(c), `${c} not reported`);
  assert.ok(crates.has('.cargo'), 'f05 (.cargo/config.toml) not reported');
});

test('raw identifier lint path, include!, cfg_attr(path) and cfg(clippy) fail', () => {
  assert.equal(scanRust('#[allow(clippy::r#disallowed_methods)]\nfn f() {}')[0].lint, 'disallowed_methods');
  assert.equal(scanRust('include!("x.inc");')[0].lint, 'include-macro');
  assert.equal(scanRust('std::include ! (concat!(env!("OUT_DIR"), "/g.rs"));')[0].lint, 'include-macro');
  assert.deepEqual(scanRust('const S: &str = include_str!("a.sql");'), []);
  assert.equal(scanRust('#[cfg_attr(all(), path = "../x.rs")]\nmod m;')[0].lint, 'path-attr');
  assert.equal(scanRust('#[cfg_attr(test, cfg_attr(all(), path = "x.rs"))]\nmod m;')[0].lint, 'path-attr');
  assert.deepEqual(scanRust('#[utoipa::path(get, path = "/health")]\nasync fn h() {}'), []);
  assert.deepEqual(scanRust('#[cfg_attr(test, utoipa::path(get, path = "/x"))]\nasync fn h() {}'), []);
  assert.equal(scanRust('#[cfg(not(clippy))]\nfn f() {}')[0].lint, 'cfg-clippy');
  assert.equal(scanRust('fn f() { if cfg!(clippy) {} }')[0].lint, 'cfg-clippy');
  assert.deepEqual(scanRust('#[cfg(test)]\n#[allow(clippy::unwrap_used)]\nfn f() {}'), []);
});

test('C string literals (c"..", cr#".."#) do not desync the lexer', () => {
  const src = 'const A: &CStr = cr#"\\"#;\n#[allow(clippy::disallowed_methods)]\nfn f() {}\nconst B: &CStr = c"\\"";\n';
  assert.deepEqual(scanRust(src), [{ line: 2, lint: 'disallowed_methods' }]);
});

test('TOML: escaped keys/values, multi-line arrays and multi-line / literal strings are decoded first', () => {
  assert.equal(scanToml('[lints.clippy]\n"disallowed\\u005fmethods" = "allow"\n')[0].lint, 'disallowed_methods');
  assert.equal(scanToml('[lints.clippy]\ndisallowed_methods = "\\u0061llow"\n')[0].lint, 'disallowed_methods');
  assert.equal(scanToml("[lints.clippy]\ndisallowed_types = '''allow'''\n")[0].lint, 'disallowed_types');
  assert.equal(scanToml('[lints.clippy]\ndisallowed_types = """allow"""\n')[0].lint, 'disallowed_types');
  assert.deepEqual(scanToml('[build]\nrustflags = [\n  "-A",\n  "clippy::disallowed_methods",\n]\n'), [{ line: 2, lint: 'disallowed_methods' }]);
  assert.equal(scanToml('[build]\nrustflags = """\n-A\nclippy::disallowed_types"""\n')[0].lint, 'disallowed_types');
  assert.equal(scanToml("[build]\nrustflags = ['-A', 'clippy::r#disallowed_methods'] # x\n")[0].lint, 'disallowed_methods');
  assert.deepEqual(scanToml('[package]\ndescription = """\nmentions -A and clippy but # not a flag\n"""\nname = "x"\n'), []);
});

test('TOML: CLIPPY_* / RUSTC_BOOTSTRAP / rustc wrappers / [env] / proc-macro fail', () => {
  assert.equal(scanToml('[env]\nCLIPPY_CONF_DIR = "x"\n')[0].lint, 'tool-env');
  assert.ok(scanToml('env.FOO = { value = "1", force = true }\n').some((h) => h.lint === 'tool-env'));
  assert.equal(scanToml('[build]\nrustc-workspace-wrapper = "w.sh"\n')[0].lint, 'tool-env');
  assert.equal(scanToml('[lib]\nproc-macro = true\n')[0].lint, 'proc-macro');
  assert.deepEqual(scanToml('[lib]\nproc-macro = false\n[dependencies]\nenv_logger = "1"\n'), []);
});

test('only backend/clippy.toml may configure clippy; any .cargo/config in backend/ fails', () => {
  for (const name of ['backend/crates/kernel/clippy.toml', 'backend/crates/kernel/.clippy.toml', 'backend/.clippy.toml']) {
    const r = run(fixture({ ...CLEAN, [name]: 'disallowed-methods = []\n' }));
    assert.equal(r.violations.length, 1, name);
    assert.equal(r.violations[0].lint, 'clippy-config');
  }
  const r = run(fixture({ ...CLEAN, 'backend/crates/kernel/.cargo/config': '[build]\njobs = 2\n' }));
  assert.deepEqual(r.violations.map((v) => v.lint), ['cargo-config']);
  assert.deepEqual(run(fixture(CLEAN)).violations, [], 'backend/clippy.toml itself is fine');
});

test('allow-list accepts max= and sites= in any order, rejects other options', () => {
  const [e] = parseAllowList('a/b.rs = disallowed_methods sites=2 max=1');
  assert.equal(e.max, 1);
  assert.equal(e.sites, 2);
  assert.equal(parseAllowList('a/** = disallowed_types')[0].sites, Infinity);
  assert.throws(() => parseAllowList('a/b.rs = disallowed_methods limit=2'));
});

test('target/ is not scanned', () => {
  const repo = fixture({ ...CLEAN, 'backend/target/debug/build/x/out/gen.rs': '#![allow(clippy::disallowed_methods)]\n' });
  assert.deepEqual(run(repo).violations, []);
});
