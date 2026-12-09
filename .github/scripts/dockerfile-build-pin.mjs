// T-0043: what backend/Dockerfile compiles must be exactly what the CI production force-warn pass lints.
//
// Layer 1 (round 6, ALLOW-LIST): the whole Dockerfile must equal one committed canonical copy,
//   .github/scripts/canonical/backend-Dockerfile.txt
// compared line by line after dropping only what Docker itself ignores (comment lines, blank lines, trailing
// spaces/tabs). Parser directives (# syntax= / # escape= / # check= in the leading comment block) are kept, and
// every other byte of every instruction line is compared verbatim (no whitespace folding, no token parsing), so
// two files with the same canonical form build the same thing. ANY other change to the Dockerfile fails CI until
// the canonical copy is updated in the same diff; that file lives under .github/ (owner claude-devops, second
// reviewer claude-security), so every change to the build shape gets that review. Refresh it with:
//   node .github/scripts/dockerfile-build-pin.mjs --print backend/Dockerfile > .github/scripts/canonical/backend-Dockerfile.txt
//
// Layer 2 (round 5, kept): the production clippy pass in ci.yml mirrors the Dockerfile `cargo build` command token
// for token. The parser below extracts those tokens and also refuses the forms a token comparison would not see:
//   - exactly one `cargo` invocation in the whole file, and it is `cargo build` (no `cargo +toolchain`, no second
//     build, no `cargo rustc`/`install`/...);
//   - `cargo` is the first command of its RUN (only BuildKit `--flag` options before it: no `VAR=x cargo`,
//     no `env ...`, no `export`);
//   - no build-affecting variable or config anywhere (ENV, ARG, inline): CARGO_*, RUSTFLAGS, RUSTDOCFLAGS,
//     RUSTC*, RUSTUP_*, a `.cargo/` path or a `config.toml`;
//   - no SHELL / ONBUILD instruction and no heredoc (`<<`), which could hide any of the above.
// Every argument after `cargo build` (including every --config) is returned as-is; the caller compares them with
// the ci.yml production pass, so any extra or changed token is a failure.

const BUILD_AFFECTING = [
  [/\bCARGO_[A-Za-z0-9_]*/, 'a CARGO_* variable (cargo reads CARGO_BUILD_*, CARGO_PROFILE_*, CARGO_ENCODED_RUSTFLAGS ...)'],
  [/\bRUSTFLAGS\b/, 'RUSTFLAGS'],
  [/\bRUSTDOCFLAGS\b/, 'RUSTDOCFLAGS'],
  [/\bRUSTC[A-Za-z0-9_]*/, 'a RUSTC* variable (wrapper / compiler override)'],
  [/\bRUSTUP_[A-Za-z0-9_]*/, 'a RUSTUP_* variable (toolchain override)'],
  [/\.cargo\//, 'a .cargo/ path (cargo config)'],
  [/\bconfig\.toml\b/, 'a config.toml (cargo config)'],
  [/<</, 'a heredoc'],
];

/** Logical Dockerfile instructions: comment lines dropped, `\` continuations joined. */
export function dockerInstructions(text) {
  const out = [];
  let cur = null;
  for (const raw of text.split(/\r?\n/)) {
    if (/^\s*#/.test(raw)) continue; // comment (also between continuation lines)
    if (cur === null && raw.trim() === '') continue;
    const cont = /\\\s*$/.test(raw);
    const part = cont ? raw.replace(/\\\s*$/, '') : raw;
    cur = cur === null ? part : `${cur} ${part}`;
    if (!cont) {
      out.push(cur.replace(/\s+/g, ' ').trim());
      cur = null;
    }
  }
  if (cur !== null && cur.trim() !== '') out.push(cur.replace(/\s+/g, ' ').trim());
  return out;
}

/**
 * Parse the backend Dockerfile build. Returns { args, errors }: args = the tokens after `cargo build` up to the
 * first shell separator, or null when errors is non-empty.
 */
export function dockerBuildPin(text) {
  const errors = [];
  const instr = dockerInstructions(text);

  for (const i of instr) {
    const kw = i.split(' ')[0].toUpperCase();
    if (kw === 'SHELL' || kw === 'ONBUILD') errors.push(`${kw} instruction is not allowed: ${i}`);
    for (const [re, what] of BUILD_AFFECTING) {
      if (re.test(i)) errors.push(`${what} can change what the image compiles; not allowed: ${i}`);
    }
  }

  const cargoRuns = instr.filter((i) => /(^|[\s;&|(`$])cargo(\s|$)/.test(i));
  const cargoCount = cargoRuns.reduce((n, i) => n + (i.match(/(^|[\s;&|(`$])cargo(?=\s|$)/g) ?? []).length, 0);
  if (cargoCount !== 1) {
    errors.push(`exactly one cargo invocation expected, found ${cargoCount}`);
    return { args: null, errors };
  }
  const run = cargoRuns[0];
  const toks = run.split(' ');
  if (toks[0].toUpperCase() !== 'RUN') errors.push(`cargo must be in a RUN instruction: ${run}`);
  const at = toks.indexOf('cargo');
  if (at < 0) {
    errors.push(`cargo must be a plain word: ${run}`);
    return { args: null, errors };
  }
  const before = toks.slice(1, at).filter((t) => !t.startsWith('--'));
  if (before.length) errors.push(`cargo must be the first command of its RUN (found before it: ${before.join(' ')})`);
  if (toks[at + 1] !== 'build') errors.push(`the cargo invocation must be \`cargo build\`, found \`cargo ${toks[at + 1] ?? ''}\``);

  const args = [];
  for (const t of toks.slice(at + 2)) {
    if (/^(&&|\|\||;|\||&)$/.test(t)) break;
    if (/[;&|`]|\$\(/.test(t)) {
      errors.push(`unexpected shell syntax in the cargo build arguments: ${t}`);
      break;
    }
    args.push(t);
  }
  if (!args.includes('--release')) errors.push('the production build must be --release');
  return { args: errors.length ? null : args, errors };
}

// ---------------------------------------------------------------------------------------------------------------
// Layer 1: allow-list (canonical copy).

const DIRECTIVE = /^[ \t]*#[ \t]*(syntax|escape|check)[ \t]*=/i;

/**
 * Canonical lines of a Dockerfile: every line verbatim except (a) trailing spaces/tabs are cut, (b) blank lines and
 * comment lines are dropped — but a parser directive in the leading comment/blank block is KEPT (it can change the
 * frontend or the escape character). Nothing else is normalised.
 */
export function canonicalLines(text) {
  const out = [];
  let header = true;
  for (const raw of text.split(/\r?\n/)) {
    const line = raw.replace(/[ \t]+$/, '');
    const blank = line === '';
    const comment = /^[ \t]*#/.test(line);
    if (header && comment && DIRECTIVE.test(line)) {
      out.push(line);
      continue;
    }
    if (blank || comment) continue;
    header = false;
    out.push(line);
  }
  return out;
}

export const canonicalText = (text) => `${canonicalLines(text).join('\n')}\n`;

/** Lines of a committed canonical file (as written by --print). */
const fileLines = (text) => text.split(/\r?\n/).filter((l, i, a) => !(l === '' && i === a.length - 1));

/** Compare a Dockerfile with its canonical copy. Returns [] when equal, else one error naming the first difference. */
export function checkCanonical(dockerfileText, canonicalFileText) {
  const got = canonicalLines(dockerfileText);
  const want = fileLines(canonicalFileText);
  const n = Math.max(got.length, want.length);
  for (let i = 0; i < n; i++) {
    if (got[i] !== want[i]) {
      return [
        `Dockerfile differs from its canonical copy at canonical line ${i + 1}:\n` +
          `  canonical: ${want[i] === undefined ? '(end of file)' : JSON.stringify(want[i])}\n` +
          `  file:      ${got[i] === undefined ? '(end of file)' : JSON.stringify(got[i])}\n` +
          'Every build-shape change must update .github/scripts/canonical/backend-Dockerfile.txt in the same diff ' +
          '(claude-devops + claude-security review). If the ci.yml production clippy pass no longer matches the ' +
          'cargo build line, update it too.',
      ];
    }
  }
  return [];
}

// CLI:
//   node dockerfile-build-pin.mjs --print <Dockerfile>                     canonical form to stdout
//   node dockerfile-build-pin.mjs --check <Dockerfile> --canonical <file>  exit 0 = same shape (and layer 2 ok)
const isMain = process.argv[1] && import.meta.url === (await import('node:url')).pathToFileURL(process.argv[1]).href;
if (isMain) {
  const { readFileSync } = await import('node:fs');
  const argv = process.argv.slice(2);
  const opt = (name) => {
    const i = argv.indexOf(name);
    return i >= 0 ? argv[i + 1] : undefined;
  };
  if (opt('--print')) {
    process.stdout.write(canonicalText(readFileSync(opt('--print'), 'utf8')));
  } else if (opt('--check') && opt('--canonical')) {
    const file = opt('--check');
    const text = readFileSync(file, 'utf8');
    const errors = [...checkCanonical(text, readFileSync(opt('--canonical'), 'utf8')), ...dockerBuildPin(text).errors];
    for (const e of errors) console.log(`::error file=${file},title=Dockerfile build pin::${e.replace(/\n/g, '%0A')}`);
    if (errors.length) process.exit(1);
    console.log(`${file}: equals its canonical copy; build arguments: ${dockerBuildPin(text).args.join(' ')}`);
  } else {
    console.error('usage: --print <Dockerfile> | --check <Dockerfile> --canonical <file>');
    process.exit(2);
  }
}
