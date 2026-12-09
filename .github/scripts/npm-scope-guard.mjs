#!/usr/bin/env node
// Guard against dependency confusion on our npm scope (T-0044; claude-security issue 2026-12-08_2300).
// Every @datropix/* package must come from THIS repo (an npm workspace link), never from a registry.
//
// For each package-lock.json given (lockfileVersion 2 or 3, i.e. with a "packages" map) it fails when:
//   - an entry installed under node_modules/ (any depth) is named @datropix/* (by its path or its "name") and is
//     not { "link": true, "resolved": "<relative path inside the repo>" }
//   - such a link points outside the repo, or at a folder whose package.json has another name (or none)
//   - the lockfile has no "packages" map (lockfileVersion 1 cannot be checked → fail loudly)
// A registry tarball (resolved https://…, integrity sha512-…) for @datropix/* is exactly what an attacker who
// claims the scope on npmjs.org would get us to install — so it is never allowed, whatever the version.
//
// Usage: node .github/scripts/npm-scope-guard.mjs [--repo <dir>] <package-lock.json>...
// Node built-ins only, no npm install.
import { existsSync, readFileSync } from 'node:fs';
import { dirname, isAbsolute, join, relative, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

export const SCOPE = '@datropix/';

/** Name a lockfile "packages" key installs, e.g. "a/node_modules/@datropix/x" → "@datropix/x"; "" for no node_modules. */
export function installedName(key) {
  const at = key.lastIndexOf('node_modules/');
  return at === -1 ? '' : key.slice(at + 'node_modules/'.length);
}

/**
 * Checks one parsed lockfile. lockDir = folder of the lockfile, repo = repo root (both absolute).
 * Returns { problems: [string], links: [{ name, target }] }.
 */
export function checkLock(lock, { lockDir, repo, label }) {
  const problems = [];
  const links = [];
  if (!lock || typeof lock.packages !== 'object' || lock.packages === null) {
    return { problems: [`${label}: no "packages" map (lockfileVersion ${lock?.lockfileVersion ?? '?'}); cannot be checked`], links };
  }
  for (const [key, entry] of Object.entries(lock.packages)) {
    if (key === '') continue; // the root project itself
    const byPath = installedName(key);
    const ours = byPath.startsWith(SCOPE) || (byPath !== '' && String(entry?.name ?? '').startsWith(SCOPE));
    if (!ours) continue;
    const name = byPath.startsWith(SCOPE) ? byPath : entry.name;
    const where = `${label}: "${key}"`;
    if (entry?.link !== true) {
      const from = entry?.resolved ? ` (resolved ${entry.resolved})` : entry?.version ? ` (version ${entry.version})` : '';
      problems.push(`${where} is ${name} but not a workspace link${from} — a registry copy of our scope`);
      continue;
    }
    const target = String(entry.resolved ?? '');
    if (target === '' || /^[a-z][a-z0-9+.-]*:/i.test(target) || isAbsolute(target)) {
      problems.push(`${where} links to "${target}", not a relative path in this repo`);
      continue;
    }
    const abs = resolve(lockDir, target);
    const rel = relative(repo, abs);
    if (rel.startsWith('..') || isAbsolute(rel)) {
      problems.push(`${where} links outside the repo ("${target}")`);
      continue;
    }
    const manifest = join(abs, 'package.json');
    if (!existsSync(manifest)) {
      problems.push(`${where} links to "${target}", which has no package.json`);
      continue;
    }
    let actual;
    try {
      actual = JSON.parse(readFileSync(manifest, 'utf8')).name;
    } catch (e) {
      problems.push(`${where} links to "${target}", whose package.json does not parse: ${e.message}`);
      continue;
    }
    if (actual !== name) {
      problems.push(`${where} links to "${target}", whose package.json is named "${actual}", not "${name}"`);
      continue;
    }
    links.push({ name, target });
  }
  return { problems, links };
}

function main(argv) {
  let repo = '.';
  const locks = [];
  for (let i = 0; i < argv.length; i += 1) {
    if (argv[i] === '--repo') { repo = argv[i + 1]; i += 1; } else locks.push(argv[i]);
  }
  if (locks.length === 0) {
    console.error('::error title=npm scope guard::no package-lock.json given');
    return 1;
  }
  repo = resolve(repo);
  let bad = 0;
  for (const lockPath of locks) {
    const abs = resolve(repo, lockPath);
    let lock;
    try {
      lock = JSON.parse(readFileSync(abs, 'utf8'));
    } catch (e) {
      console.log(`::error file=${lockPath},title=npm scope guard::cannot read: ${e.message}`);
      bad += 1;
      continue;
    }
    const { problems, links } = checkLock(lock, { lockDir: dirname(abs), repo, label: lockPath });
    for (const l of links) console.log(`link     ${lockPath}: ${l.name} -> ${l.target}`);
    for (const p of problems) console.log(`::error file=${lockPath},title=@datropix package not a local link::${p}`);
    bad += problems.length;
  }
  console.log(`checked ${locks.length} lockfile(s): ${bad} problem(s)`);
  return bad === 0 ? 0 : 1;
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  process.exitCode = main(process.argv.slice(2));
}
