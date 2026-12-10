// T-0043: what backend/Dockerfile compiles must be exactly what the CI production force-warn pass lints.
//
// Layer 1 (round 6, ALLOW-LIST): the whole Dockerfile must equal one committed canonical copy,
//   .github/scripts/canonical/backend-Dockerfile.txt
// compared line by line after dropping only what Docker itself ignores (comment lines, blank lines, trailing
// spaces/tabs). Parser directives (# syntax= / # escape= / # check=, only where Docker reads them — T-0066) are kept, and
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
  for (const raw of (text.charCodeAt(0) === 0xfeff ? text.slice(1) : text).split(/\r?\n/)) {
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

// Parser directives exactly as BuildKit reads them (T-0066, claude-qa N1 / claude-security N6-1 on #41): a UTF-8 BOM
// on the first line is dropped; then directives are read ONLY from the run of lines at the very top that each look
// like `# key=value` (leading whitespace allowed) with a known key. The first line that is anything else — a blank
// line, an ordinary comment, an unknown `# key=value`, an instruction — ends the run, and from then on a line
// that looks like a directive is just a comment to Docker. The old check kept directive-looking lines anywhere in
// the leading comment/blank block, so it could disagree with Docker in both directions.
const DIRECTIVE_LINE = /^[ \t]*#[ \t]*([a-zA-Z][a-zA-Z0-9]*)[ \t]*=[ \t]*(.+?)[ \t]*$/;
const KNOWN_DIRECTIVES = new Set(['syntax', 'escape', 'check']);
const stripBom = (text) => (text.charCodeAt(0) === 0xfeff ? text.slice(1) : text);

// Character gate (T-0066 round 2, claude-security on #142). Every normaliser in this file (JS trim(), \s, the
// comment/blank rules) may strip or fold characters that Docker's own reader keeps (example: JS trim() removes
// U+FEFF, Go strings.TrimSpace does not), so a pattern or instruction could compare equal here while Docker reads
// a different one. Fail closed instead of mirroring Go's tables: before any comparison, a pinned file may contain
// only printable ASCII (0x20-0x7E) and tab, plus a UTF-8 BOM at the very start and LF / CRLF line ends. Then the
// only characters any normaliser here can strip are space and tab, which Docker strips too.
// One exception, Dockerfile only: an ordinary comment line (`[ \t]*#` after the first instruction) is
// discarded whole by Docker, so it may carry readable non-ASCII text (the real file has → and — in comments) — but
// still no control or invisible formatting character. .dockerignore gets no exception.
const STRICT_OK = (cp) => cp === 0x09 || (cp >= 0x20 && cp <= 0x7e);
const INVISIBLE = (cp) =>
  cp <= 0x1f || (cp >= 0x7f && cp <= 0x9f) || cp === 0xa0 || cp === 0xad || cp === 0x034f || cp === 0x061c ||
  cp === 0x115f || cp === 0x1160 || cp === 0x1680 || cp === 0x180e || (cp >= 0x2000 && cp <= 0x200f) ||
  (cp >= 0x2028 && cp <= 0x202f) || (cp >= 0x205f && cp <= 0x206f) || cp === 0x3000 || cp === 0x3164 ||
  (cp >= 0xfe00 && cp <= 0xfe0f) || cp === 0xfeff || cp === 0xffa0 || (cp >= 0xfff0 && cp <= 0xfffb) ||
  (cp >= 0xe0000 && cp <= 0xe0fff) || (cp >= 0xd800 && cp <= 0xdfff);
const COMMENT_OK = (cp) => cp === 0x09 || !INVISIBLE(cp);
const cpName = (cp) => `U+${cp.toString(16).toUpperCase().padStart(4, '0')}`;

/**
 * Character errors of a pinned file. `commentLine(i)` (optional) says whether line i (0-based, BOM dropped, split
 * on LF, one trailing CR dropped) is a comment Docker discards whole; such lines use the comment rule.
 */
export function charsetErrors(text, what, commentLine = () => false) {
  const errors = [];
  stripBom(text).split('\n').forEach((raw, i) => {
    const line = raw.endsWith('\r') ? raw.slice(0, -1) : raw;
    const ok = commentLine(i) ? COMMENT_OK : STRICT_OK;
    let col = 0;
    for (const ch of line) {
      col++;
      const cp = ch.codePointAt(0);
      if (!ok(cp)) {
        errors.push(`${what} line ${i + 1} col ${col}: character ${cpName(cp)} is not allowed (only printable ASCII ` +
          'and tab; Docker may read the line differently from this check — fail closed)');
        return;
      }
    }
  });
  return errors;
}

/**
 * Character gate for a committed canonical copy (T-0085, claude-security note on #142). A canonical copy is what
 * --print / --print-ignore write: no BOM, LF line ends, no comment lines, every byte printable ASCII or tab. It gets
 * NO exception at all (stricter than the live files), so a reviewer reading the copy sees exactly the bytes the live
 * file is compared with — no invisible character, look-alike letter or bidi control can hide in it.
 */
export function canonicalCopyErrors(text, what) {
  if (text.charCodeAt(0) === 0xfeff) return [`${what} starts with a BOM (a canonical copy is written by --print: no BOM)`];
  if (text.includes('\r')) return [`${what} contains a CR (a canonical copy is written by --print: LF line ends only)`];
  return charsetErrors(text, what);
}

/**
 * Dockerfile character gate: only comment lines AFTER the first instruction use the comment rule. Lines before it
 * (the directive area — where a look-alike such as `# sуntax=` with a Cyrillic у could pass for a directive to a
 * reader while Docker reads a plain comment) stay strict.
 */
export function dockerfileCharsetErrors(text) {
  const lines = stripBom(text).split('\n');
  const isComment = (l) => /^[ \t]*#/.test(l);
  const firstInstr = lines.findIndex((l) => !isComment(l) && l.replace(/\r$/, '').trim() !== '');
  return charsetErrors(text, 'Dockerfile', (i) => firstInstr >= 0 && i > firstInstr && isComment(lines[i]));
}

/**
 * Splits a Dockerfile into { directives, rest, errors }: `directives` = the effective directive lines (verbatim,
 * trailing whitespace cut), `rest` = the remaining lines. errors: a known directive that Docker IGNORES (after the
 * leading run: the text would mislead a reader and the check) or one given twice (Docker refuses the file).
 */
export function parserDirectives(text) {
  const lines = stripBom(text).split(/\r?\n/).map((l) => l.replace(/[ \t]+$/, ''));
  const directives = [];
  const seen = new Set();
  const errors = [];
  let i = 0;
  for (; i < lines.length; i++) {
    const m = DIRECTIVE_LINE.exec(lines[i]);
    if (!m || !KNOWN_DIRECTIVES.has(m[1].toLowerCase())) break;
    const key = m[1].toLowerCase();
    if (seen.has(key)) errors.push(`parser directive "${key}" is given twice (Docker refuses the file): ${JSON.stringify(lines[i])}`);
    seen.add(key);
    directives.push(lines[i]);
  }
  const rest = lines.slice(i);
  for (const l of rest) {
    const m = DIRECTIVE_LINE.exec(l);
    if (m && KNOWN_DIRECTIVES.has(m[1].toLowerCase())) {
      errors.push(`${JSON.stringify(l)} looks like a parser directive but Docker ignores it (directives must be the ` +
        'first lines, before any blank line, comment or instruction); move it to the top or remove it');
    }
  }
  return { directives, rest, errors };
}

/**
 * Canonical lines of a Dockerfile: the effective parser directives (they can change the frontend or the escape
 * character), then every other line verbatim except (a) trailing spaces/tabs are cut, (b) blank lines and comment
 * lines are dropped. Nothing else is normalised.
 */
export function canonicalLines(text) {
  const { directives, rest } = parserDirectives(text);
  return [...directives, ...rest.filter((line) => line !== '' && !/^[ \t]*#/.test(line))];
}

export const canonicalText = (text) => `${canonicalLines(text).join('\n')}\n`;

// ---------------------------------------------------------------------------------------------------------------
// .dockerignore pin (T-0066): the build context of backend/Dockerfile is backend/, and backend/.dockerignore decides
// what enters it (secrets, local env files). Same allow-list idea: it must equal a committed canonical copy, compared
// as Docker reads it (moby patternmatcher/ignorefile): BOM dropped on line 1, a line whose FIRST character is `#` is
// a comment, every other line is whitespace-trimmed and dropped when empty. Patterns are compared verbatim after
// that (no path cleaning: stricter than Docker, never looser). The character gate above runs first, so trim() can
// only remove space/tab here — the same set Go's strings.TrimSpace removes from printable ASCII.

/** Patterns of a .dockerignore exactly as Docker reads them (in order). */
export function dockerignoreLines(text) {
  const out = [];
  for (const raw of stripBom(text).split('\n')) {
    const line = raw.replace(/\r$/, '');
    if (line.startsWith('#')) continue;
    const t = line.trim();
    if (t !== '') out.push(t);
  }
  return out;
}

export const dockerignoreText = (text) => `${dockerignoreLines(text).join('\n')}\n`;

/**
 * Compare a .dockerignore with its canonical copy. BuildKit prefers `<Dockerfile>.dockerignore` (next to the
 * Dockerfile) over `<context>/.dockerignore`, so such a file would silently replace the pinned one: `perDockerfile`
 * = whether it exists → error.
 */
export function checkDockerignore(ignoreText, canonicalFileText, perDockerfile = null) {
  const errors = [];
  if (perDockerfile) {
    errors.push(`${perDockerfile} exists: BuildKit reads it INSTEAD of the pinned .dockerignore; remove it`);
  }
  const charErrors = [...charsetErrors(ignoreText, '.dockerignore'),
    ...canonicalCopyErrors(canonicalFileText, 'canonical .dockerignore copy')];
  if (charErrors.length) return [...errors, ...charErrors]; // fail closed: never compare normalised text
  const got = dockerignoreLines(ignoreText);
  const want = fileLines(canonicalFileText);
  const n = Math.max(got.length, want.length);
  for (let i = 0; i < n; i++) {
    if (got[i] !== want[i]) {
      errors.push(
        `.dockerignore differs from its canonical copy at pattern ${i + 1}:\n` +
          `  canonical: ${want[i] === undefined ? '(end of file)' : JSON.stringify(want[i])}\n` +
          `  file:      ${got[i] === undefined ? '(end of file)' : JSON.stringify(got[i])}\n` +
          'A change to what enters the build context must update .github/scripts/canonical/backend-dockerignore.txt ' +
          'in the same diff (claude-devops + claude-security review).',
      );
      break;
    }
  }
  return errors;
}

/** Lines of a committed canonical file (as written by --print). */
const fileLines = (text) => text.split(/\r?\n/).filter((l, i, a) => !(l === '' && i === a.length - 1));

/**
 * Compare a Dockerfile with its canonical copy. Returns [] when equal, else the directive errors (if any) and one
 * error naming the first difference.
 */
export function checkCanonical(dockerfileText, canonicalFileText) {
  const charErrors = [...dockerfileCharsetErrors(dockerfileText),
    ...canonicalCopyErrors(canonicalFileText, 'canonical Dockerfile copy')];
  if (charErrors.length) return charErrors; // fail closed: never compare normalised text
  const directiveErrors = parserDirectives(dockerfileText).errors;
  if (directiveErrors.length) return directiveErrors;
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
//   node dockerfile-build-pin.mjs --print-ignore <.dockerignore>           canonical patterns to stdout
//   node dockerfile-build-pin.mjs --check-ignore <.dockerignore> --canonical <file> --dockerfile <Dockerfile>
//                                                                          exit 0 = same patterns, no per-Dockerfile
//                                                                          ignore file (<Dockerfile>.dockerignore)
const isMain = process.argv[1] && import.meta.url === (await import('node:url')).pathToFileURL(process.argv[1]).href;
if (isMain) {
  const { existsSync, readFileSync } = await import('node:fs');
  const argv = process.argv.slice(2);
  const opt = (name) => {
    const i = argv.indexOf(name);
    return i >= 0 ? argv[i + 1] : undefined;
  };
  if (opt('--print')) {
    const text = readFileSync(opt('--print'), 'utf8');
    const errors = [...dockerfileCharsetErrors(text), ...parserDirectives(text).errors];
    for (const e of errors) console.error(`error: ${e}`);
    if (errors.length) process.exit(1);
    process.stdout.write(canonicalText(text));
  } else if (opt('--print-ignore')) {
    const text = readFileSync(opt('--print-ignore'), 'utf8');
    const errors = charsetErrors(text, '.dockerignore');
    for (const e of errors) console.error(`error: ${e}`);
    if (errors.length) process.exit(1);
    process.stdout.write(dockerignoreText(text));
  } else if (opt('--check-ignore') && opt('--canonical') && opt('--dockerfile')) {
    const file = opt('--check-ignore');
    const perDockerfile = `${opt('--dockerfile')}.dockerignore`;
    const errors = checkDockerignore(readFileSync(file, 'utf8'), readFileSync(opt('--canonical'), 'utf8'),
      existsSync(perDockerfile) ? perDockerfile : null);
    for (const e of errors) console.log(`::error file=${file},title=.dockerignore pin::${e.replace(/\n/g, '%0A')}`);
    if (errors.length) process.exit(1);
    console.log(`${file}: equals its canonical copy (${dockerignoreLines(readFileSync(file, 'utf8')).length} patterns); no ${perDockerfile}`);
  } else if (opt('--check') && opt('--canonical')) {
    const file = opt('--check');
    const text = readFileSync(file, 'utf8');
    const errors = [...checkCanonical(text, readFileSync(opt('--canonical'), 'utf8')), ...dockerBuildPin(text).errors];
    for (const e of errors) console.log(`::error file=${file},title=Dockerfile build pin::${e.replace(/\n/g, '%0A')}`);
    if (errors.length) process.exit(1);
    console.log(`${file}: equals its canonical copy; build arguments: ${dockerBuildPin(text).args.join(' ')}`);
  } else {
    console.error('usage: --print <Dockerfile> | --check <Dockerfile> --canonical <file> | --print-ignore <file> | ' +
      '--check-ignore <file> --canonical <file> --dockerfile <Dockerfile>');
    process.exit(2);
  }
}
