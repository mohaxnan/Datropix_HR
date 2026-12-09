#!/usr/bin/env node
// Guard: a plain #[allow(clippy::disallowed_*)] must not silently switch off the route / extractor rules
// enforced by backend/clippy.toml (T-0043; issue 2026-12-08_2350, PR #24 review m2).
//
// Fails when the backend switches off clippy's disallowed_methods / disallowed_types lint (or a group that
// contains them: clippy::all, clippy::style) anywhere that is not on the allow-list:
//   - Rust attributes  #[allow(...)] #![allow(...)] #[expect(...)] #[cfg_attr(..., allow(...))], one or many lines
//   - Cargo.toml       [lints.clippy] / [workspace.lints.clippy] entries set to "allow"
//   - Cargo.toml       any `lints.clippy.<lint> = "allow"` spelling: table header, dotted key, inline table
//   - other *.toml     (e.g. .cargo/config.toml rustflags) -A / --allow / --cap-lints with those lints;
//                      the repo-root .cargo/config[.toml] is scanned too (cargo reads config from parent dirs)
//   - the rustc group `warnings` (allow(warnings), lints.rust.warnings = "allow", -A warnings)
//   - attributes whose lint list comes from macro metavariables ($...), and guarded lint names / allow(...) lists
//     written outside an attribute (handed to a macro that builds the attribute)
//   - #[path = ...] (could pull in source from outside the scanned tree)
//   - include!(), #[cfg_attr(.., path = ..)], cfg(clippy) / cfg!(clippy), raw identifiers (clippy::r#...)
//   - config files: any clippy.toml / .clippy.toml other than <root>/clippy.toml, any .cargo/config[.toml],
//     CLIPPY_* / RUSTC_BOOTSTRAP / rustc wrappers / [env] / proc-macro = true in a toml; TOML strings are decoded
//     (escapes, multi-line, literal) and multi-line arrays joined before the scan
// Comments and string literals are blanked before scanning (they cannot switch a lint off).
// Groups, `warnings`, macro-built forms, #[path], include!, cfg(clippy) and every *.toml switch-off are never
// allowed, whatever the list says.
// This is the TEXT layer. The root fix is the semantic layer (round 3): clippy --force-warn in the rust job,
// checked by clippy-forcewarn-check.mjs against the same allow-list. The text layer stays because it is the only
// one that sees config files (clippy.toml, .cargo/config*, --cap-lints) and code clippy never compiles (cfg(clippy)).
//
// The allow-list is NOT in this file: it lives in .github/workflows/ci.yml (env CLIPPY_ALLOW_LIST of the step
// that runs this script), so a new entry is a visible diff to the workflow, which needs claude-devops +
// claude-security sign-off. One entry per line:   <glob> = <lint>[, <lint>] [max=<n>]
//   glob  repo-relative, `**` any depth, `*` inside one path segment (same syntax as OWNERSHIP.md)
//   lint  disallowed_methods | disallowed_types
//   max   optional: at most n switch-offs of these lints in each matching file
// Lines that are empty or start with # are ignored.
//
// Usage: CLIPPY_ALLOW_LIST="..." node .github/scripts/clippy-allow-guard.mjs [--root <dir>] [--repo <dir>]
//   --root  directory to scan (default: backend)   --repo  repo root that globs are relative to (default: .)
// Node built-ins only, no npm install.
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { join, relative, sep } from 'node:path';
import { pathToFileURL } from 'node:url';
import { globToRegExp } from './touched-areas.mjs';

export const GUARDED = ['disallowed_methods', 'disallowed_types'];
export const GROUPS = ['all', 'style'];
// Old (renamed) lint names still switch the lint off, with only a rename warning.
const ALIASES = { disallowed_method: 'disallowed_methods', disallowed_type: 'disallowed_types' };

/** Parses the allow-list text. Throws on any malformed line or an empty list (a broken list must fail loudly). */
export function parseAllowList(text) {
  const entries = [];
  for (const [i, raw] of (text ?? '').split(/\r?\n/).entries()) {
    const line = raw.trim();
    if (line === '' || line.startsWith('#')) continue;
    const m = /^(\S+)\s*=\s*([a-z_,\s]+?)((?:\s+(?:max|sites)=\d+)*)$/.exec(line);
    if (!m) throw new Error(`allow-list line ${i + 1} is malformed: "${line}"`);
    const caps = Object.fromEntries([...m[3].matchAll(/(max|sites)=(\d+)/g)].map((c) => [c[1], Number(c[2])]));
    const lints = m[2].split(',').map((s) => s.trim()).filter(Boolean);
    for (const lint of lints) {
      if (!GUARDED.includes(lint)) {
        throw new Error(`allow-list line ${i + 1}: "${lint}" is not one of ${GUARDED.join(', ')} (groups are never allowed)`);
      }
    }
    if (lints.length === 0) throw new Error(`allow-list line ${i + 1} names no lint`);
    entries.push({
      glob: m[1],
      re: globToRegExp(m[1]),
      lints,
      max: caps.max ?? Infinity, // text guard: switch-off attributes per file
      sites: caps.sites ?? Infinity, // force-warn layer: distinct use sites of the lint per file
    });
  }
  if (entries.length === 0) throw new Error('allow-list is empty (CLIPPY_ALLOW_LIST not set?)');
  return entries;
}

function lineOf(text, index) {
  let n = 1;
  for (let i = 0; i < index; i += 1) if (text.charCodeAt(i) === 10) n += 1;
  return n;
}

// Pseudo-lints: switch-off forms that can never be allow-listed (reported under these names).
export const NEVER = {
  warnings: 'the rustc group `warnings` contains every warn-level clippy lint; never allowed',
  'macro-built': 'a lint attribute built from macro metavariables ($...) hides which lint it switches off; never allowed',
  'bare-lint-name': 'a guarded lint name or allow(...) outside an attribute (e.g. passed into a macro); never allowed',
  'path-attr': '#[path] (also inside cfg_attr) can pull source from outside the scanned tree; never allowed in backend/',
  'include-macro': 'include!() pulls source the guard cannot see (other extensions, outside the tree, OUT_DIR); never allowed in backend/',
  'cfg-clippy': 'cfg(clippy) / cfg!(clippy) hides code from clippy; never allowed',
  'cap-lints': '--cap-lints switches every lint off; never allowed',
  'clippy-config': 'only backend/clippy.toml may configure clippy (a nearer clippy.toml / .clippy.toml replaces its rules); never allowed',
  'cargo-config': 'a .cargo/config[.toml] can change rustflags, wrappers or env of the clippy run; not allowed without a guard change',
  'tool-env': 'CLIPPY_* / RUSTC_BOOTSTRAP / rustc wrappers / [env] in a toml can redirect or reconfigure clippy; never allowed',
  'proc-macro': 'a local proc-macro crate runs code at build time and can emit attributes from strings; not allowed without a guard change',
};

const GUARDED_NAME = /\b(disallowed_(?:methods|types|method|type))\b/g;

/**
 * Blanks comments and the contents of string / char literals (keeps length and newlines), so the scan sees only
 * code. Handles nested block comments, escapes, raw strings r#"..."#, byte strings, and lifetimes vs char literals.
 */
export function stripRust(text) {
  const out = text.split('');
  const blank = (from, to) => {
    for (let k = from; k < to && k < out.length; k += 1) if (out[k] !== '\n') out[k] = ' ';
  };
  let i = 0;
  while (i < text.length) {
    const c = text[i];
    const n = text[i + 1];
    if (c === '/' && n === '/') {
      let j = text.indexOf('\n', i);
      if (j === -1) j = text.length;
      blank(i, j);
      i = j;
    } else if (c === '/' && n === '*') {
      let depth = 1;
      let j = i + 2;
      while (j < text.length && depth > 0) {
        if (text[j] === '/' && text[j + 1] === '*') { depth += 1; j += 2; }
        else if (text[j] === '*' && text[j + 1] === '/') { depth -= 1; j += 2; }
        else j += 1;
      }
      blank(i, j);
      i = j;
    } else if (/[rbc]/.test(c) && !/[\w]/.test(text[i - 1] ?? ' ') && /^(?:br|cr|r)#*"/.test(text.slice(i, i + 260))) {
      // raw strings r"..", r#".."#, byte raw br#".."#, C raw cr#".."# (no escapes inside: `\"` does not escape)
      const head = /^(?:br|cr|r)(#*)"/.exec(text.slice(i, i + 260));
      const close = `"${head[1]}`;
      let j = text.indexOf(close, i + head[0].length);
      j = j === -1 ? text.length : j + close.length;
      blank(i + head[0].length, j - close.length);
      i = j;
    } else if (c === '"') {
      let j = i + 1;
      while (j < text.length && text[j] !== '"') j += text[j] === '\\' ? 2 : 1;
      blank(i + 1, j);
      i = j + 1;
    } else if (c === "'") {
      // char literal 'x' / '\n' / '\u{..}' ; otherwise a lifetime or label: leave it.
      const m = /^'(?:\\(?:u\{[0-9a-fA-F]{1,6}\}|x[0-9a-fA-F]{2}|.)|[^\\'\n])'/u.exec(text.slice(i, i + 12));
      if (m) { blank(i + 1, i + m[0].length - 1); i += m[0].length; } else i += 1;
    } else {
      i += 1;
    }
  }
  return out.join('');
}

/** Lint names (normalised) switched off by one allow(...)/expect(...) text, or [] if nothing guarded. */
function switchedOff(attr) {
  // Only allow(...) / expect(...) switch a lint off (warn/deny/forbid keep it on; -D warnings makes warn fail).
  if (!/\b(?:allow|expect)\s*\(/.test(attr)) return [];
  const found = new Set();
  // `r#name` is a raw identifier: rustc resolves clippy::r#disallowed_methods to the same lint.
  for (const m of attr.matchAll(/clippy\s*::\s*(?:r#)?([A-Za-z_]+)/g)) {
    const name = ALIASES[m[1]] ?? m[1];
    if (GUARDED.includes(name) || GROUPS.includes(name)) found.add(name);
  }
  // `warnings` (the rustc group) is a bare word, not a clippy:: path: allow(warnings) beats -D warnings.
  if (/(?<![:\w])warnings\b/.test(attr)) found.add('warnings');
  // A lint list built from macro metavariables: allow(clippy::$l), allow($($t)*), ...
  if (/\$/.test(attr)) found.add('macro-built');
  return [...found];
}

/** Splits `a, b(c, d), e` at top-level commas. */
function topLevelArgs(s) {
  const out = [];
  let depth = 0;
  let cur = '';
  for (const ch of s) {
    if ('([{'.includes(ch)) depth += 1;
    else if (')]}'.includes(ch)) depth -= 1;
    if (ch === ',' && depth === 0) { out.push(cur); cur = ''; } else cur += ch;
  }
  out.push(cur);
  return out.map((a) => a.trim());
}

/**
 * True for `path = ..` and for a `path = ..` among the attributes a (nested) cfg_attr expands to.
 * `#[utoipa::path(get, path = "/x")]` is NOT a #[path] attribute (path= is an argument there).
 */
function hasPathAttr(body) {
  if (/^path\s*=/.test(body)) return true;
  const m = /^cfg_attr\s*\(([\s\S]*)\)\s*\]?\s*$/.exec(body.replace(/\]\s*$/, ''));
  if (!m) return false;
  return topLevelArgs(m[1]).slice(1).some((a) => hasPathAttr(a));
}

/** Finds every lint switch-off in one Rust source text. Returns [{ line, lint }]. */
export function scanRust(source) {
  const text = stripRust(source);
  const hits = [];
  const inAttr = new Array(text.length).fill(false);
  const start = /#\s*!?\s*\[/g;
  let m;
  while ((m = start.exec(text)) !== null) {
    // Take the attribute up to its matching ']' (attributes may span lines and nest brackets).
    let depth = 0;
    let end = -1;
    for (let i = m.index + m[0].length - 1; i < text.length; i += 1) {
      const c = text[i];
      if (c === '[') depth += 1;
      else if (c === ']') {
        depth -= 1;
        if (depth === 0) { end = i; break; }
      }
    }
    const stop = end === -1 ? text.length : end + 1;
    for (let k = m.index; k < stop; k += 1) inAttr[k] = true;
    const attr = text.slice(m.index, stop);
    const body = attr.replace(/^#\s*!?\s*\[\s*/, '');
    const line = lineOf(text, m.index);
    // #[$a] / #[$($t)*]: the whole attribute comes from the macro caller. Passing through a captured `meta`
    // (the usual `$(#[$meta])*` doc/derive idiom) is fine; the caller's own tokens are scanned below.
    if (hasPathAttr(body)) hits.push({ line, lint: 'path-attr' });
    // cfg(clippy) / cfg_attr(not(clippy), ..): the bare cfg name `clippy` (not the clippy:: lint tool path)
    if (/^(?:cfg|cfg_attr)\b/.test(body) && /(?<![:\w])clippy\b(?!\s*::)/.test(body)) hits.push({ line, lint: 'cfg-clippy' });
    for (const lint of switchedOff(attr)) hits.push({ line, lint });
  }
  // Outside attributes: lint names or allow(...)/expect(...) lists handed to a macro that builds the attribute.
  const outside = text.split('').map((ch, k) => (inAttr[k] && ch !== '\n' ? ' ' : ch)).join('');
  for (const g of outside.matchAll(GUARDED_NAME)) hits.push({ line: lineOf(text, g.index), lint: 'bare-lint-name' });
  for (const g of outside.matchAll(/\binclude\s*!/g)) hits.push({ line: lineOf(text, g.index), lint: 'include-macro' });
  for (const g of outside.matchAll(/\bcfg\s*!\s*\([^)]*?(?<![:\w])clippy\b(?!\s*::)/g)) {
    hits.push({ line: lineOf(text, g.index), lint: 'cfg-clippy' });
  }
  for (const a of outside.matchAll(/\b(?:allow|expect)\s*\(([^()]*)\)/g)) {
    if (/(?<![:\w])warnings\b|clippy\s*::\s*(?:all|style)\b/.test(a[1])) {
      hits.push({ line: lineOf(text, a.index), lint: 'bare-lint-name' });
    }
  }
  return hits;
}

/** Parses one TOML inline value `{ a = 1, b.c = { d = "x" } }` into [[keyPath[], scalarText]]. Best effort. */
function flattenInline(value, prefix, out) {
  let i = value.indexOf('{') + 1;
  while (i > 0 && i < value.length) {
    const km = /^\s*([A-Za-z0-9_\-."' ]+?)\s*=\s*/.exec(value.slice(i));
    if (!km) break;
    const key = [...prefix, ...splitKey(km[1])];
    i += km[0].length;
    if (value[i] === '{') {
      let depth = 0;
      let j = i;
      for (; j < value.length; j += 1) {
        if (value[j] === '{') depth += 1;
        else if (value[j] === '}') { depth -= 1; if (depth === 0) break; }
      }
      flattenInline(value.slice(i, j + 1), key, out);
      i = j + 1;
    } else {
      const sm = /^("[^"]*"|'[^']*'|[^,}]*)/.exec(value.slice(i));
      out.push([key, sm[1].trim()]);
      i += sm[0].length;
    }
    const sep = /^\s*,?/.exec(value.slice(i));
    i += sep[0].length;
    if (value[i] === '}') break;
  }
  return out;
}

function splitKey(k) {
  return k.split('.').map((s) => s.trim().replace(/^["']|["']$/g, '')).filter((s) => s !== '');
}

/** True when a flattened TOML key path + value switches a guarded lint off. Returns the lint name or null. */
function tomlSwitchOff(path, value) {
  if (!/^["']allow["']$/.test(value)) return null;
  const p = path[path.length - 1] === 'level' ? path.slice(0, -1) : path;
  const at = p.lastIndexOf('lints');
  if (at === -1 || p.length !== at + 3) return null;
  const [tool, raw] = [p[at + 1], p[at + 2]];
  const name = ALIASES[raw] ?? raw;
  if (tool === 'clippy' && (GUARDED.includes(name) || GROUPS.includes(name))) return name;
  if (tool === 'rust' && name === 'warnings') return 'warnings';
  return null;
}

/** Decodes TOML basic-string escapes (\" \\ \n \t \uXXXX \UXXXXXXXX, line-ending backslash). */
function decodeBasic(s) {
  return s
    .replace(/\\[ \t]*\r?\n\s*/g, '')
    .replace(/\\(u[0-9a-fA-F]{4}|U[0-9a-fA-F]{8}|.)/g, (_, e) => {
      if (e[0] === 'u' || e[0] === 'U') return String.fromCodePoint(parseInt(e.slice(1), 16));
      return { n: '\n', t: '\t', r: '\r', b: '\b', f: '\f', e: '\x1b' }[e] ?? e;
    });
}

/**
 * Turns TOML text into logical lines: comments dropped, every string (basic, literal, multi-line, escaped) decoded
 * and re-emitted as a plain "value" (quotes/backslashes/newlines inside it become spaces), and arrays / inline
 * tables that span lines joined into the line that opened them. Returns [{ line, text }] (line = 1-based start).
 */
export function normalizeToml(text) {
  const out = [];
  let cur = '';
  let curLine = 1;
  let line = 1;
  let depth = 0;
  let i = 0;
  const emitString = (value) => {
    cur += `"${value.replace(/["\\\r\n]/g, ' ')}"`;
  };
  while (i < text.length) {
    const c = text[i];
    const rest3 = text.slice(i, i + 3);
    if (rest3 === '"""' || rest3 === "'''") {
      let j = i + 3;
      while (j < text.length) {
        if (rest3 === '"""' && text[j] === '\\') { j += 2; continue; }
        if (text.startsWith(rest3, j) && !text.startsWith(rest3[0], j + 3)) break;
        j += 1;
      }
      // up to two quote chars may sit right before the closing delimiter: include them
      let body = text.slice(i + 3, j);
      body = body.replace(/^\r?\n/, '');
      emitString(rest3 === '"""' ? decodeBasic(body) : body);
      for (let k = i; k < j + 3 && k < text.length; k += 1) if (text[k] === '\n') line += 1;
      i = j + 3;
    } else if (c === '"') {
      let j = i + 1;
      while (j < text.length && text[j] !== '"' && text[j] !== '\n') j += text[j] === '\\' ? 2 : 1;
      emitString(decodeBasic(text.slice(i + 1, j)));
      i = j + 1;
    } else if (c === "'") {
      let j = text.indexOf("'", i + 1);
      const nl = text.indexOf('\n', i + 1);
      if (j === -1 || (nl !== -1 && nl < j)) j = nl === -1 ? text.length : nl;
      emitString(text.slice(i + 1, j));
      i = j + 1;
    } else if (c === '#') {
      while (i < text.length && text[i] !== '\n') i += 1;
    } else if (c === '\n') {
      line += 1;
      i += 1;
      if (depth > 0) { cur += ' '; continue; }
      out.push({ line: curLine, text: cur });
      cur = '';
      curLine = line;
    } else {
      // brackets only count inside a value (after `=`); a table header [a.b] opens and closes on its line
      if ('[{'.includes(c)) depth += 1;
      else if (']}'.includes(c)) depth = Math.max(0, depth - 1);
      if (c !== '\r') cur += c;
      i += 1;
    }
  }
  out.push({ line: curLine, text: cur });
  return out;
}

/**
 * Finds lint switch-offs in a TOML file: any `lints.clippy.<lint> = "allow"` (table header, dotted key or inline
 * table, any nesting), `lints.rust.warnings = "allow"`, and -A/--allow/--cap-lints flags (rustflags).
 * Strings are decoded and multi-line arrays joined first (normalizeToml), so escapes, '''…''' / """…""" strings
 * and one-element-per-line arrays read the same as the plain form. Also flags CLIPPY_* / RUSTC_BOOTSTRAP,
 * rustc wrappers and an [env] table (they can reconfigure or bypass the clippy run).
 */
export function scanToml(text) {
  const hits = [];
  let table = [];
  for (const { line, text: code } of normalizeToml(text)) {
    if (/CLIPPY_|RUSTC_BOOTSTRAP|rustc-(?:workspace-)?wrapper/.test(code)) hits.push({ line, lint: 'tool-env' });
    if (/cap-lints/.test(code)) hits.push({ line, lint: 'cap-lints' });
    const header = /^\s*\[\[?\s*([^\]]+?)\s*\]\]?/.exec(code);
    if (header) {
      table = splitKey(header[1]);
      if (table[0] === 'env') hits.push({ line, lint: 'tool-env' });
      continue;
    }
    const kv = /^\s*([A-Za-z0-9_\-."' ]+?)\s*=\s*(.*)$/.exec(code);
    if (kv) {
      const key = [...table, ...splitKey(kv[1])];
      if (key[0] === 'env') hits.push({ line, lint: 'tool-env' });
      const pairs = kv[2].trim().startsWith('{') ? flattenInline(kv[2], key, []) : [[key, kv[2].trim()]];
      for (const [path, value] of pairs) {
        const lint = tomlSwitchOff(path, value);
        if (lint) hits.push({ line, lint });
        if (/^proc[-_]macro$/.test(path[path.length - 1]) && value === 'true') hits.push({ line, lint: 'proc-macro' });
      }
    }
    for (const f of code.matchAll(/(?:-A|--allow)[\s="',]*(?:clippy::(?:r#)?([a-z_]+)|(warnings)\b)/g)) {
      const name = f[2] ?? ALIASES[f[1]] ?? f[1];
      if (GUARDED.includes(name) || GROUPS.includes(name) || name === 'warnings') hits.push({ line, lint: name });
    }
  }
  return hits;
}

function isCargoConfig(path) {
  return /(^|[\\/])\.cargo[\\/]config(\.toml)?$/.test(path);
}

function walk(dir, out) {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    if (entry.name === 'target' || entry.name === '.git' || entry.name === 'node_modules') continue;
    const path = join(dir, entry.name);
    if (entry.isDirectory()) walk(path, out);
    else if (entry.isFile() && (/\.(rs|toml)$/.test(entry.name) || isCargoConfig(path))) out.push(path);
  }
  return out;
}

/** Cargo config files cargo also reads from the repo root (it walks up from the cwd): .cargo/config[.toml]. */
function rootCargoConfigs(repo) {
  const dir = join(repo, '.cargo');
  if (!existsSync(dir)) return [];
  return readdirSync(dir, { withFileTypes: true })
    .filter((e) => e.isFile() && /^config(\.toml)?$/.test(e.name))
    .map((e) => join(dir, e.name));
}

/**
 * Scans `root` and checks every hit against the allow-list.
 * Returns { violations: [{ file, line, lint, why }], allowed: [{ file, line, lint }], files }.
 */
export function check({ root, repo, allowList }) {
  const violations = [];
  const allowed = [];
  const files = walk(root, []);
  for (const extra of rootCargoConfigs(repo)) if (!files.includes(extra)) files.push(extra);
  // The one clippy config: <root>/clippy.toml (backend/clippy.toml). Its content = the rules (config review).
  const rulesFile = relative(repo, join(root, 'clippy.toml')).split(sep).join('/');
  for (const path of files) {
    const file = relative(repo, path).split(sep).join('/');
    const text = readFileSync(path, 'utf8');
    if (file.endsWith('.toml') || isCargoConfig(file)) {
      if (file === rulesFile) continue;
      if (/(^|\/)\.?clippy\.toml$/.test(file)) {
        violations.push({ file, line: 1, lint: 'clippy-config', why: NEVER['clippy-config'] });
        continue;
      }
      if (isCargoConfig(file)) violations.push({ file, line: 1, lint: 'cargo-config', why: NEVER['cargo-config'] });
      for (const h of scanToml(text)) {
        violations.push({ ...h, file, why: NEVER[h.lint] ?? 'switching the lint off in a .toml file is never allowed' });
      }
      continue;
    }
    const hits = scanRust(text);
    const entry = allowList.findLast((e) => e.re.test(file));
    let used = 0;
    for (const h of hits) {
      if (NEVER[h.lint]) {
        violations.push({ ...h, file, why: NEVER[h.lint] });
      } else if (GROUPS.includes(h.lint)) {
        violations.push({ ...h, file, why: `clippy::${h.lint} contains the guarded lints; never allowed` });
      } else if (!entry) {
        violations.push({ ...h, file, why: 'file is not on the allow-list in ci.yml' });
      } else if (!entry.lints.includes(h.lint)) {
        violations.push({ ...h, file, why: `allow-list entry "${entry.glob}" does not cover ${h.lint}` });
      } else if (used >= entry.max) {
        violations.push({ ...h, file, why: `allow-list entry "${entry.glob}" allows at most ${entry.max} per file` });
      } else {
        used += 1;
        allowed.push({ ...h, file });
      }
    }
  }
  return { violations, allowed, files: files.length };
}

function main(argv) {
  const args = { root: 'backend', repo: '.' };
  for (let i = 0; i < argv.length; i += 2) {
    const key = argv[i].replace(/^--/, '');
    if (!['root', 'repo'].includes(key) || argv[i + 1] === undefined) {
      console.error(`unknown or incomplete argument: ${argv[i]}`);
      return 2;
    }
    args[key] = argv[i + 1];
  }
  let allowList;
  try {
    allowList = parseAllowList(process.env.CLIPPY_ALLOW_LIST);
  } catch (e) {
    console.error(`::error title=clippy allow-list broken::${e.message}`);
    return 1;
  }
  const { violations, allowed, files } = check({ root: args.root, repo: args.repo, allowList });
  for (const a of allowed) console.log(`allowed  ${a.file}:${a.line}  clippy::${a.lint}`);
  for (const v of violations) {
    console.log(`::error file=${v.file},line=${v.line},title=clippy::${v.lint} switched off::${v.why}`);
  }
  console.log(`scanned ${files} file(s): ${allowed.length} allowed switch-off(s), ${violations.length} violation(s)`);
  return violations.length === 0 ? 0 : 1;
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  process.exitCode = main(process.argv.slice(2));
}
