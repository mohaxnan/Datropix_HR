#!/usr/bin/env node
// Guard: a plain #[allow(clippy::disallowed_*)] must not silently switch off the route / extractor rules
// enforced by backend/clippy.toml (T-0043; issue 2026-12-08_2350, PR #24 review m2).
//
// Fails when the backend switches off clippy's disallowed_methods / disallowed_types lint (or a group that
// contains them: clippy::all, clippy::style) anywhere that is not on the allow-list:
//   - Rust attributes  #[allow(...)] #![allow(...)] #[expect(...)] #[cfg_attr(..., allow(...))], one or many lines
//   - Cargo.toml       [lints.clippy] / [workspace.lints.clippy] entries set to "allow"
//   - other *.toml     (e.g. .cargo/config.toml rustflags) -A / --allow / --cap-lints with those lints
// Groups (clippy::all, clippy::style) and every *.toml switch-off are never allowed, whatever the list says.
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
import { readdirSync, readFileSync } from 'node:fs';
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

/** Lint names (normalised) switched off by one attribute's text, or [] if it switches nothing guarded off. */
function switchedOff(attr) {
  // Only allow(...) / expect(...) switch a lint off (warn/deny/forbid keep it on; -D warnings makes warn fail).
  if (!/\b(?:allow|expect)\s*\(/.test(attr)) return [];
  const found = new Set();
  for (const m of attr.matchAll(/clippy\s*::\s*([a-z_]+)/g)) {
    const name = ALIASES[m[1]] ?? m[1];
    if (GUARDED.includes(name) || GROUPS.includes(name)) found.add(name);
  }
  return [...found];
}

/** Finds every lint switch-off in one Rust source text. Returns [{ line, lint }]. */
export function scanRust(text) {
  const hits = [];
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
    const attr = text.slice(m.index, end === -1 ? text.length : end + 1);
    for (const lint of switchedOff(attr)) hits.push({ line: lineOf(text, m.index), lint });
  }
  return hits;
}

/** Finds lint switch-offs in a TOML file: [*lints.clippy] tables and -A/--allow/--cap-lints flags. */
export function scanToml(text) {
  const hits = [];
  let inClippyLints = false;
  for (const [i, line] of text.split(/\r?\n/).entries()) {
    const header = /^\s*\[\s*([^\]]+?)\s*\]/.exec(line);
    if (header) {
      inClippyLints = /(^|\.)lints\.clippy$/.test(header[1].replace(/\s+/g, ''));
      continue;
    }
    if (inClippyLints) {
      const kv = /^\s*"?([a-z_]+)"?\s*=\s*(.*)$/.exec(line);
      if (kv) {
        const name = ALIASES[kv[1]] ?? kv[1];
        const allowed = /^"allow"|level\s*=\s*"allow"/.test(kv[2].trim());
        if (allowed && (GUARDED.includes(name) || GROUPS.includes(name))) hits.push({ line: i + 1, lint: name });
      }
    }
    if (/--cap-lints/.test(line)) hits.push({ line: i + 1, lint: 'cap-lints' });
    for (const f of line.matchAll(/(?:-A|--allow)[\s="',]*clippy::([a-z_]+)/g)) {
      const name = ALIASES[f[1]] ?? f[1];
      if (GUARDED.includes(name) || GROUPS.includes(name)) hits.push({ line: i + 1, lint: name });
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

/**
 * Scans `root` and checks every hit against the allow-list.
 * Returns { violations: [{ file, line, lint, why }], allowed: [{ file, line, lint }], files }.
 */
export function check({ root, repo, allowList }) {
  const violations = [];
  const allowed = [];
  const files = walk(root, []);
  for (const path of files) {
    const file = relative(repo, path).split(sep).join('/');
    const text = readFileSync(path, 'utf8');
    if (file.endsWith('.toml')) {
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
      if (GROUPS.includes(h.lint)) {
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
