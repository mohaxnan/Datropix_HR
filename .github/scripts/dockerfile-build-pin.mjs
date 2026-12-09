// T-0043 round 5: what backend/Dockerfile compiles must be exactly what the CI production force-warn pass lints.
//
// The production clippy pass in ci.yml mirrors the Dockerfile `cargo build` command token for token. That only
// holds if nothing else in the Dockerfile can change what the build compiles. This parser is FAIL-CLOSED: it
// returns the build arguments only when the Dockerfile has the one simple shape we understand, and an error for
// anything that could change the compiled configuration and that a token comparison would not see:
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
