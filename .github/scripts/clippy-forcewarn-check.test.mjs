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
import { FORCE_WARN_FLAGS, checkHits, checkMetadata, mergeRuns, parseClippyJson } from './clippy-forcewarn-check.mjs';
import { canonicalText, checkCanonical, dockerBuildPin } from './dockerfile-build-pin.mjs';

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

test('ci.yml: production force-warn pass = the FULL cargo build command of backend/Dockerfile; metadata check wired', () => {
  // Round 5 (R4-1 / M1): every token is compared, --config included; the Dockerfile parser is fail-closed.
  const { args, errors } = dockerBuildPin(readFileSync(join(repoRoot, 'backend', 'Dockerfile'), 'utf8'));
  assert.deepEqual(errors, [], 'backend/Dockerfile must have the one build shape the pin understands');
  const want = `cargo clippy ${args.join(' ')} --message-format=json \\\n            -- ${FORCE_WARN_FLAGS.join(' ')}`;
  assert.ok(ciYml.includes(want), `ci.yml must run the production pass:\n${want}`);
  assert.ok(ciYml.includes('cargo clippy --workspace --all-targets --all-features --locked --message-format=json'), 'dev pass');
  assert.match(ciYml, /cargo metadata --format-version 1 --locked > "\$meta"/);
  assert.match(ciYml, /clippy-forcewarn-check\.mjs --json "\$dev" --json "\$prod" --metadata "\$meta"/);
});

// --- Round 5: Dockerfile pin parser (dockerfile-build-pin.mjs) on the neutral fixture and one edit per form.
const NEUTRAL = readFileSync(join(here, 'fixtures', 'dockerfile-pin', 'neutral.Dockerfile'), 'utf8');
const BUILD_LINE = '    cargo build --release --locked -p app --bin app \\';
const edit = (from, to) => {
  assert.ok(NEUTRAL.includes(from), `fixture edit anchor: ${from}`);
  return NEUTRAL.replace(from, to);
};
const refused = (text, re) => {
  const r = dockerBuildPin(text);
  assert.equal(r.args, null, 'the pin must refuse this Dockerfile');
  assert.ok(r.errors.some((e) => re.test(e)), `expected an error matching ${re}, got:\n${r.errors.join('\n')}`);
};

test('pin: the neutral fixture is accepted and gives every build token, --config included', () => {
  const r = dockerBuildPin(NEUTRAL);
  assert.deepEqual(r.errors, []);
  assert.deepEqual(r.args, ['--release', '--locked', '-p', 'app', '--bin', 'app', '--config', 'profile.release.strip=true']);
});

test('pin: an extra --config is an extra token, so it no longer equals the CI pass', () => {
  const r = dockerBuildPin(edit('--config profile.release.strip=true', '--config profile.release.strip=true --config profile.release.opt-level=2'));
  assert.deepEqual(r.errors, []);
  assert.notDeepEqual(r.args, dockerBuildPin(NEUTRAL).args);
  assert.ok(r.args.includes('profile.release.opt-level=2'));
});

test('pin: ENV / ARG with a build-affecting variable is refused', () => {
  refused(edit('WORKDIR /build', 'WORKDIR /build\nENV RUSTFLAGS="--cfg extra"'), /RUSTFLAGS/);
  refused(edit('WORKDIR /build', 'WORKDIR /build\nARG CARGO_ENCODED_RUSTFLAGS'), /CARGO_\*/);
  refused(edit('WORKDIR /build', 'WORKDIR /build\nENV CARGO_BUILD_TARGET_DIR=/t'), /CARGO_\*/);
  refused(edit('WORKDIR /build', 'WORKDIR /build\nENV RUSTC_WRAPPER=/usr/bin/w'), /RUSTC\*/);
  refused(edit('WORKDIR /build', 'WORKDIR /build\nENV RUSTUP_TOOLCHAIN=nightly'), /RUSTUP_\*/);
});

test('pin: an inline variable prefix (or any command before cargo in its RUN) is refused', () => {
  refused(edit(BUILD_LINE, '    CARGO_PROFILE_RELEASE_OPT_LEVEL=2 cargo build --release --locked -p app --bin app \\'), /CARGO_\*/);
  refused(edit(BUILD_LINE, '    EXTRA=1 cargo build --release --locked -p app --bin app \\'), /first command of its RUN/);
  refused(edit(BUILD_LINE, '    env cargo build --release --locked -p app --bin app \\'), /first command of its RUN/);
});

test('pin: a second cargo build, cargo +toolchain, another cargo subcommand or a wrapped cargo is refused', () => {
  refused(edit('    && mkdir -p /out', '    && cargo build --release -p app\\\n    && mkdir -p /out'), /exactly one cargo invocation/);
  refused(edit(BUILD_LINE, '    cargo +nightly build --release --locked -p app --bin app \\'), /must be `cargo build`/);
  refused(edit(BUILD_LINE, '    cargo rustc --release --locked -p app --bin app \\'), /must be `cargo build`/);
  refused(edit(BUILD_LINE, '    sh -c "cargo build --release --locked -p app --bin app" \\'), /exactly one cargo invocation/);
  refused(edit('--release --locked -p app', '--locked -p app'), /--release/);
});

test('pin: cargo config files, SHELL, ONBUILD and heredocs are refused', () => {
  refused(edit('COPY crates ./crates', 'COPY crates ./crates\nCOPY cfg .cargo/config.toml'), /\.cargo\/ path/);
  refused(edit('WORKDIR /build', 'WORKDIR /build\nSHELL ["/bin/sh", "-c"]'), /SHELL instruction/);
  refused(edit('WORKDIR /build', 'WORKDIR /build\nONBUILD RUN true'), /ONBUILD instruction/);
  refused(edit('COPY crates ./crates', 'COPY crates ./crates\nRUN <<EOF\ntrue\nEOF'), /heredoc/);
});

// --- Round 6: allow-list layer. The Dockerfile must equal one committed canonical copy; any other line fails.
const CANON_FILE = join(here, 'canonical', 'backend-Dockerfile.txt');
const NEUTRAL_CANON = canonicalText(NEUTRAL);
const differs = (text) => {
  const e = checkCanonical(text, NEUTRAL_CANON);
  assert.equal(e.length, 1, 'the allow-list must refuse this Dockerfile');
  assert.match(e[0], /differs from its canonical copy/);
};
const BUILD_RUN = 'RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \\';
const RUNTIME = 'COPY --from=builder /out/app /usr/local/bin/app';

test('allow-list: backend/Dockerfile equals the committed canonical copy; the copy has the build shape ci.yml lints', () => {
  const real = readFileSync(join(repoRoot, 'backend', 'Dockerfile'), 'utf8');
  const canon = readFileSync(CANON_FILE, 'utf8');
  assert.deepEqual(checkCanonical(real, canon), [], 'update .github/scripts/canonical/backend-Dockerfile.txt (--print) in the same diff');
  assert.equal(canon, canonicalText(canon), 'the canonical copy is itself in canonical form');
  const fromCanon = dockerBuildPin(canon);
  assert.deepEqual(fromCanon.errors, []);
  assert.deepEqual(fromCanon.args, dockerBuildPin(real).args);
});

test('allow-list: comments, blank lines and trailing spaces may change; the neutral fixture equals its own canonical form', () => {
  assert.deepEqual(checkCanonical(NEUTRAL, NEUTRAL_CANON), []);
  const cosmetic = edit('WORKDIR /build', '\n# a new comment\n   # an indented comment\nWORKDIR /build   \n\n')
    .replace(/\n/g, '\r\n');
  assert.deepEqual(checkCanonical(cosmetic, NEUTRAL_CANON), []);
});

test('allow-list: parser directives and indentation are part of the shape', () => {
  differs(edit('# syntax=docker/dockerfile:1', '# syntax=docker/dockerfile:1.99'));
  differs(edit('# syntax=docker/dockerfile:1', '# syntax=docker/dockerfile:1\n# escape=`'));
  differs(edit(BUILD_LINE, BUILD_LINE.replace('    cargo', '  cargo')));
  differs(NEUTRAL.replace(/\n$/, '\nLABEL x=y\n'));
  differs(edit('ENTRYPOINT ["/usr/local/bin/app"]\n', ''));
});

// One neutral case per form listed in the round-5 reviews (detail: private repo). Each is a single added or changed
// line; the pin refuses it because the line is not in the canonical copy, whatever the line does.
const FORMS = [
  ['01 extra RUN line, absolute program path', () => edit('COPY crates ./crates', 'COPY crates ./crates\nRUN /usr/local/cargo/bin/cargo build --release -p app')],
  ['02 extra RUN line, quoted program name', () => edit('COPY crates ./crates', 'COPY crates ./crates\nRUN "cargo" build --release -p app')],
  ['03 extra COPY into the tool home (file without extension)', () => edit('COPY crates ./crates', 'COPY crates ./crates\nCOPY crates/app/c /usr/local/cargo/config')],
  ['04 extra COPY of a directory to an absolute dot-directory', () => edit('COPY crates ./crates', 'COPY crates ./crates\nCOPY crates/app/d /build/.cargo')],
  ['05 extra RUN that writes a file', () => edit('COPY crates ./crates', "COPY crates ./crates\nRUN printf 'x' > /usr/local/cargo/config")],
  ['06 extra mount option on the build RUN', () => edit(BUILD_RUN, `${BUILD_RUN}\n    --mount=type=bind,source=crates/app/d,target=/build/.cargo \\`)],
  ['07 runtime COPY from another image', () => edit(RUNTIME, 'COPY --from=docker.io/library/busybox:1 /bin/true /usr/local/bin/app')],
  ['08 extra COPY to a relative dot-directory', () => edit('COPY crates ./crates', 'COPY crates ./crates\nCOPY crates/app/d ./.cargo')],
  ['09 extra COPY over a tool binary', () => edit('COPY crates ./crates', 'COPY crates ./crates\nCOPY crates/app/w /usr/local/cargo/bin/cargo')],
  ['10 extra COPY of a toolchain file', () => edit('COPY crates ./crates', 'COPY crates ./crates\nCOPY crates/app/t.toml ./rust-toolchain.toml')],
  ['11 extra RUN before the build', () => edit(BUILD_RUN, `RUN true\n${BUILD_RUN}`)],
  ['12 extra ADD from a URL', () => edit('COPY crates ./crates', 'COPY crates ./crates\nADD https://example.invalid/c /usr/local/cargo/config')],
  ['13 extra COPY + changed WORKDIR', () => edit('WORKDIR /build', 'COPY crates /w\nWORKDIR /w')],
];
for (const [name, make] of FORMS) {
  test(`allow-list: refused — ${name}`, () => differs(make()));
}

test('allow-list CLI: exit 0 on the real Dockerfile, 1 on any changed line, 2 on bad usage', () => {
  const pin = join(here, 'dockerfile-build-pin.mjs');
  const real = join(repoRoot, 'backend', 'Dockerfile');
  const run = (args) => spawnSync(process.execPath, [pin, ...args], { encoding: 'utf8' });
  const ok = run(['--check', real, '--canonical', CANON_FILE]);
  assert.equal(ok.status, 0, ok.stdout + ok.stderr);
  const dir = mkdtempSync(join(tmpdir(), 'dockerpin-'));
  const bad = join(dir, 'Dockerfile');
  writeFileSync(bad, readFileSync(real, 'utf8').replace('WORKDIR /build', 'WORKDIR /build\nRUN true'));
  const r = run(['--check', bad, '--canonical', CANON_FILE]);
  assert.equal(r.status, 1);
  assert.match(r.stdout, /::error file=.*title=Dockerfile build pin::Dockerfile differs from its canonical copy at canonical line 4/);
  assert.equal(run(['--print', real]).stdout, readFileSync(CANON_FILE, 'utf8').replace(/\r\n/g, '\n'));
  assert.equal(run([]).status, 2);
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

test('two passes: union of hits; a use only the production pass sees is reported; stale check over the union', () => {
  const dev = parseClippyJson([BASE[0], BASE[1], BASE[3], done()].join('\n'));
  const prod = parseClippyJson([BASE[0], BASE[2], msg('clippy::disallowed_methods', [['crates/kernel/src/lib.rs', 40]]), done()].join('\n'));
  const u = mergeRuns([dev, prod]);
  assert.equal(u.finished, true);
  assert.equal(u.hits.length, 5, 'BASE[0] from both passes counts once');
  const { violations } = checkHits({ hits: u.hits, workspace, repo, allowList: LIST });
  assert.equal(violations.length, 1, 'extract.rs entry is used by the production pass only: not stale');
  assert.equal(violations[0].file, 'backend/crates/kernel/src/lib.rs');
  assert.equal(mergeRuns([dev, parseClippyJson(BASE.join('\n'))]).finished, false, 'one unfinished pass fails the union');
  assert.equal(mergeRuns([]).finished, false);
});

/** Minimal `cargo metadata` JSON. pkgs: [name, source|null, manifestDir]; members: names. */
function meta(pkgs, members) {
  const id = (n) => `path+file:///x#${n}@0.1.0`;
  return {
    packages: pkgs.map(([name, source, dir]) => ({ name, id: source ? `${source}#${name}@1.0.0` : id(name), source, manifest_path: `${dir}/Cargo.toml` })),
    workspace_members: members.map(id),
  };
}
const MEMBERS = [['api', null, '/repo/backend/bins/api'], ['kernel', null, '/repo/backend/crates/kernel']];

test('metadata: members, registry and git packages pass', () => {
  const m = meta([...MEMBERS, ['serde', 'registry+https://github.com/rust-lang/crates.io-index', '/home/x/serde'], ['g', 'git+https://example.invalid/g', '/home/x/g']], ['api', 'kernel']);
  assert.deepEqual(checkMetadata(m, repo), []);
});

test('metadata: a path dependency outside the workspace directory fails (inside or outside the repo)', () => {
  const r = checkMetadata(meta([...MEMBERS, ['elsewhere', null, '/repo/tools/elsewhere']], ['api', 'kernel']), repo);
  assert.equal(r.length, 1);
  assert.equal(r[0].file, 'tools/elsewhere/Cargo.toml');
  assert.match(r[0].why, /not a workspace member/);
  const out = checkMetadata(meta([...MEMBERS, ['far', null, '/other/far']], ['api', 'kernel']), repo);
  assert.match(out[0].file, /outside the repository/);
});

test('metadata: an in-tree crate kept out of the workspace (exclude) fails', () => {
  const r = checkMetadata(meta([...MEMBERS, ['kept_out', null, '/repo/backend/crates/kept_out']], ['api', 'kernel']), repo);
  assert.equal(r[0].file, 'backend/crates/kept_out/Cargo.toml');
});

test('metadata: a [patch] that points a registry crate at a local path fails (source becomes null)', () => {
  const r = checkMetadata(meta([...MEMBERS, ['serde', null, '/repo/vendor/serde']], ['api', 'kernel']), repo);
  assert.equal(r[0].name, 'serde');
});

test('metadata: an empty / wrong file fails', () => {
  assert.equal(checkMetadata({}, repo).length, 1);
  assert.equal(checkMetadata({ packages: [], workspace_members: [] }, repo).length, 1);
});

test('CLI: exit 0 on the allowed set; exit 1 on a new use, a failed build, a missing list', () => {
  const dir = mkdtempSync(join(tmpdir(), 'forcewarn-'));
  const rel = (lines) => {
    const f = join(dir, `${Math.random()}.json`);
    writeFileSync(f, lines.join('\n'));
    return f;
  };
  const okMeta = join(dir, 'meta-ok.json');
  writeFileSync(okMeta, JSON.stringify(meta(MEMBERS, ['api', 'kernel'])));
  const badMeta = join(dir, 'meta-bad.json');
  writeFileSync(badMeta, JSON.stringify(meta([...MEMBERS, ['elsewhere', null, '/repo/tools/elsewhere']], ['api', 'kernel'])));
  const env = { ...process.env, CLIPPY_ALLOW_LIST: LIST.map((e) => `${e.glob} = ${e.lints.join(', ')}`).join('\n') };
  const cli = (file, e = env, m = okMeta, more = []) =>
    spawnSync(process.execPath, [script, '--json', file, ...more, '--metadata', m, '--workspace', workspace, '--repo', repo], { env: e, encoding: 'utf8' });
  const outside = cli(rel([...BASE, done()]), env, badMeta);
  assert.equal(outside.status, 1, 'local crate outside the workspace');
  assert.match(outside.stdout, /::error file=tools\/elsewhere\/Cargo\.toml/);
  const noMeta = spawnSync(process.execPath, [script, '--json', rel([...BASE, done()]), '--workspace', workspace, '--repo', repo], { env, encoding: 'utf8' });
  assert.equal(noMeta.status, 2, '--metadata is required');
  const two = cli(rel([BASE[0], BASE[1], BASE[3], done()]), env, okMeta, ['--json', rel([BASE[2], done()])]);
  assert.equal(two.status, 0, `two passes, union is complete: ${two.stdout}`);
  const twoBad = cli(rel([...BASE, done()]), env, okMeta, ['--json', rel([msg('clippy::disallowed_methods', [['crates/kernel/src/lib.rs', 40]]), done()])]);
  assert.equal(twoBad.status, 1, 'a use only the second pass sees');
  assert.equal(cli(rel([...BASE, done()]), env, okMeta, ['--json', rel([done(false)])]).status, 1, 'second pass failed');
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
