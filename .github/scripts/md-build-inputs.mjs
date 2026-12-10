#!/usr/bin/env node
// Markdown files that are build / test inputs (T-0106, claude-security amendment 1 on PR #191).
//
// The `changes` job in ci.yml skips rust / node / contract / isolation on a pull request whose every changed path
// is under ai-workspace/ or ends in .md ("docs-only"). That is only safe for markdown nothing compiles in.
// Some markdown IS compiled in: backend/crates/db/SYSTEM_FUNCTIONS.md is read with include_str! by
// backend/crates/db/tests/catalog.rs and tests/isolation/src/catalog.rs (the definer closed world, I-COV-3).
// A PR changing only that file must run the heavy jobs.
//
// So the list is not hand-kept: this script finds every include_str! / include_bytes! in every tracked
// *.rs file, resolves its path literal against the file's folder, and prints the .md ones. Fail closed: an
// include whose argument is not one plain string literal (concat!, env!, a constant, an escape, an absolute
// path) is reported as "unresolved"; the changes job then treats EVERY .md as a build input.
// False positives (an include written inside a comment) only make more PRs run the heavy jobs.
//
// Usage: node .github/scripts/md-build-inputs.mjs [--repo <dir>]
//   stdout: JSON { "inputs": ["<repo-relative .md path>", ...], "unresolved": ["<file>:<line>", ...] }
// Node built-ins only, no npm install.
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join, posix } from 'node:path';
import { pathToFileURL } from 'node:url';

// include_str!, include_bytes! (word boundary, so my_include_str! does not count), any opening delimiter.
// Not include!: it parses the file as Rust source, so a markdown file cannot be one (and the seeded clippy fixture
// f10 uses include!(concat!(env!("OUT_DIR"), …)) on purpose).
const MACRO = /\binclude_(?:str|bytes)!\s*([([{])/g;
const CLOSE = { '(': ')', '[': ']', '{': '}' };
const PLAIN = /^"([^"\\]*)"/; // a string literal without escapes
const RAW = /^r(#*)"([\s\S]*?)"\1/; // r"…", r#"…"#, …

function lineOf(text, index) {
  let line = 1;
  for (let i = 0; i < index; i += 1) if (text.charCodeAt(i) === 10) line += 1;
  return line;
}

/**
 * Scans one Rust source. file = repo-relative POSIX path, text = its content.
 * Returns { inputs: [repo-relative .md paths], unresolved: ["file:line"] }.
 */
export function scanSource(file, text) {
  const inputs = [];
  const unresolved = [];
  for (const m of text.matchAll(MACRO)) {
    const close = CLOSE[m[1]];
    const rest = text.slice(m.index + m[0].length).replace(/^\s+/, '');
    const lit = PLAIN.exec(rest) ?? RAW.exec(rest);
    const value = lit ? lit[lit.length - 1] : null;
    const after = lit ? rest.slice(lit[0].length).replace(/^\s+/, '') : '';
    const ok = value !== null && value !== '' && !value.startsWith('/') && !/^[A-Za-z]:/.test(value)
      && !value.includes('\\') && new RegExp(`^,?\\s*\\${close}`).test(after);
    if (!ok) {
      unresolved.push(`${file}:${lineOf(text, m.index)}`);
      continue;
    }
    if (!value.endsWith('.md')) continue; // the docs-only rule in ci.yml matches `*.md` exactly
    const resolved = posix.normalize(posix.join(posix.dirname(file), value));
    if (resolved.startsWith('../')) {
      unresolved.push(`${file}:${lineOf(text, m.index)}`); // points outside the repo: cannot be matched safely
      continue;
    }
    inputs.push(resolved);
  }
  return { inputs, unresolved };
}

/** Scans every tracked *.rs file of the repo at `repo`. */
export function scanRepo(repo) {
  const files = execFileSync('git', ['-C', repo, 'ls-files', '-z', '--', '*.rs'], { encoding: 'utf8' })
    .split('\0')
    .filter(Boolean);
  const inputs = new Set();
  const unresolved = [];
  for (const file of files) {
    const result = scanSource(file, readFileSync(join(repo, file), 'utf8'));
    for (const p of result.inputs) inputs.add(p);
    unresolved.push(...result.unresolved);
  }
  return { inputs: [...inputs].sort(), unresolved, scanned: files.length };
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  const args = process.argv.slice(2);
  let repo = '.';
  for (let i = 0; i < args.length; i += 1) {
    if (args[i] === '--repo' && args[i + 1]) repo = args[(i += 1)];
    else {
      console.error(`usage: md-build-inputs.mjs [--repo <dir>] (unknown argument: ${args[i]})`);
      process.exit(2);
    }
  }
  const result = scanRepo(repo);
  if (result.scanned === 0) {
    console.error('md-build-inputs: no tracked *.rs file found (wrong --repo?)');
    process.exit(2);
  }
  process.stdout.write(`${JSON.stringify({ inputs: result.inputs, unresolved: result.unresolved })}\n`);
}
