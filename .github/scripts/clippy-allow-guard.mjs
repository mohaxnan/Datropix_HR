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
// Comments and string literals are blanked before scanning (they cannot switch a lint off).
// Groups, `warnings`, macro-built forms, #[path] and every *.toml switch-off are never allowed, whatever the list says.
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
    const m = /^(\S+)\s*=\s*([a-z_,\s]+?)(?:\s+max=(\d+))?$/.exec(line);
    if (!m) throw new Error(`allow-list line ${i + 1} is malformed: "${line}"`);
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
      max: m[3] === undefined ? Infinity : Number(m[3]),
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
  'path-attr': '#[path] can pull source from outside the scanned tree; never allowed in backend/',
  'cap-lints': '--cap-lints switches every lint off; never allowed',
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
    } else if (/[rb]/.test(c) && !/[\w]/.test(text[i - 1] ?? ' ') && /^(?:br|r)#*"/.test(text.slice(i, i + 260))) {
      const head = /^(?:br|r)(#*)"/.exec(text.slice(i, i + 260));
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
  for (const m of attr.matchAll(/clippy\s*::\s*([a-z_]+)/g)) {
    const name = ALIASES[m[1]] ?? m[1];
    if (GUARDED.includes(name) || GROUPS.includes(name)) found.add(name);
  }
  // `warnings` (the rustc group) is a bare word, not a clippy:: path: allow(warnings) beats -D warnings.
  if (/(?<![:\w])warnings\b/.test(attr)) found.add('warnings');
  // A lint list built from macro metavariables: allow(clippy::$l), allow($($t)*), ...
  if (/\$/.test(attr)) found.add('macro-built');
  return [...found];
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
    if (/^path\s*=/.test(body)) hits.push({ line, lint: 'path-attr' });
    for (const lint of switchedOff(attr)) hits.push({ line, lint });
  }
  // Outside attributes: lint names or allow(...)/expect(...) lists handed to a macro that builds the attribute.
  const outside = text.split('').map((ch, k) => (inAttr[k] && ch !== '\n' ? ' ' : ch)).join('');
  for (const g of outside.matchAll(GUARDED_NAME)) hits.push({ line: lineOf(text, g.index), lint: 'bare-lint-name' });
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

/**
 * Finds lint switch-offs in a TOML file: any `lints.clippy.<lint> = "allow"` (table header, dotted key or inline
 * table, any nesting), `lints.rust.warnings = "allow"`, and -A/--allow/--cap-lints flags (rustflags).
 */
export function scanToml(text) {
  const hits = [];
  let table = [];
  for (const [i, line] of text.split(/\r?\n/).entries()) {
    const code = line.replace(/\s#.*$/, '');
    const header = /^\s*\[\[?\s*([^\]]+?)\s*\]\]?/.exec(code);
    if (header) {
      table = splitKey(header[1]);
      continue;
    }
    const kv = /^\s*([A-Za-z0-9_\-."' ]+?)\s*=\s*(.*)$/.exec(code);
    if (kv) {
      const key = [...table, ...splitKey(kv[1])];
      const pairs = kv[2].trim().startsWith('{') ? flattenInline(kv[2], key, []) : [[key, kv[2].trim()]];
      for (const [path, value] of pairs) {
        const lint = tomlSwitchOff(path, value);
        if (lint) hits.push({ line: i + 1, lint });
      }
    }
    if (/--cap-lints/.test(line)) hits.push({ line: i + 1, lint: 'cap-lints' });
    for (const f of line.matchAll(/(?:-A|--allow)[\s="',]*(?:clippy::([a-z_]+)|(warnings)\b)/g)) {
      const name = f[2] ?? ALIASES[f[1]] ?? f[1];
      if (GUARDED.includes(name) || GROUPS.includes(name) || name === 'warnings') hits.push({ line: i + 1, lint: name });
    }
  }
  return hits;
}

function walk(dir, out) {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    if (entry.name === 'target' || entry.name === '.git' || entry.name === 'node_modules') continue;
    const path = join(dir, entry.name);
    if (entry.isDirectory()) walk(path, out);
    else if (entry.isFile() && /\.(rs|toml)$/.test(entry.name)) out.push(path);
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
  for (const path of files) {
    const file = relative(repo, path).split(sep).join('/');
    const text = readFileSync(path, 'utf8');
    if (file.endsWith('.toml') || /(^|\/)\.cargo\/config$/.test(file)) {
      if (/(^|\/)clippy\.toml$/.test(file)) continue; // the rules themselves; changes are reviewed as config
      for (const h of scanToml(text)) {
        violations.push({ ...h, file, why: 'switching the lint off in a .toml file is never allowed' });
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
