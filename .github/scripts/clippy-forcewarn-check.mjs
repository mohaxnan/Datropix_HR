#!/usr/bin/env node
// Semantic layer of the T-0043 guard (round 3). The text guard (clippy-allow-guard.mjs) reads source; this one
// reads what clippy itself saw.
//
// CI runs clippy a second time with `--force-warn` for every guarded lint (FORCE_WARN_FLAGS below). force-warn
// cannot be switched off by any allow/expect attribute, [lints] table, -A rustflag, macro, include!, raw
// identifier or any other spelling, so EVERY use of a disallowed method / type shows up as a warning, whatever
// hides it. (Only --cap-lints and the clippy config itself beat it: the text guard owns those.)
// This script reads that run's `--message-format=json` output and fails when a hit is not covered by the
// CLIPPY_ALLOW_LIST of ci.yml (the same list the text guard uses):
//   - every local file in the hit's span chain (the call site AND each macro expansion site) must match an entry
//     that names the lint; a file outside the repo or under target/ (include!, OUT_DIR, generated) never matches
//   - an entry's optional sites=<n> caps the distinct hit locations per file (max=<n> is the text guard's cap)
//   - every entry must be used by at least one hit (a stale entry, or a run without force-warn, fails), and the
//     run must end with build-finished success
//
// Usage: CLIPPY_ALLOW_LIST="..." node .github/scripts/clippy-forcewarn-check.mjs --json <file> [--workspace backend] [--repo .]
// Node built-ins only.
import { readFileSync } from 'node:fs';
import { isAbsolute, relative, resolve, sep } from 'node:path';
import { pathToFileURL } from 'node:url';
import { GUARDED, parseAllowList } from './clippy-allow-guard.mjs';

/** The flags ci.yml passes after `--` (kept here so the test can assert ci.yml uses exactly these). */
export const FORCE_WARN_FLAGS = GUARDED.flatMap((l) => ['--force-warn', `clippy::${l}`]);

/**
 * Parses cargo JSON lines. Returns { hits: [{ lint, sites: [{ file, line, col }] }], finished: bool|null, errors }.
 * sites[0] is the primary span; later entries are the macro expansion sites, outermost last.
 */
export function parseClippyJson(text) {
  const hits = [];
  const seen = new Set();
  let finished = null;
  let errors = 0;
  for (const raw of text.split(/\r?\n/)) {
    if (!raw.startsWith('{')) continue;
    let msg;
    try {
      msg = JSON.parse(raw);
    } catch {
      continue;
    }
    if (msg.reason === 'build-finished') finished = msg.success === true;
    if (msg.reason !== 'compiler-message') continue;
    if (msg.message?.level === 'error') errors += 1;
    const code = msg.message?.code?.code ?? '';
    const m = /^clippy::(.+)$/.exec(code);
    if (!m || !GUARDED.includes(m[1])) continue;
    const primary = (msg.message.spans ?? []).find((s) => s.is_primary) ?? msg.message.spans?.[0];
    if (!primary) continue;
    const sites = [];
    for (let s = primary; s; s = s.expansion?.span) {
      sites.push({ file: s.file_name, line: s.line_start, col: s.column_start });
    }
    const key = `${m[1]}|${sites.map((x) => `${x.file}:${x.line}:${x.col}`).join('>')}`;
    if (seen.has(key)) continue; // same diagnostic from the lib and the test target
    seen.add(key);
    hits.push({ lint: m[1], sites, crate: msg.target?.name ?? '?' });
  }
  return { hits, finished, errors };
}

/**
 * Checks hits against the allow-list. workspace = absolute dir cargo ran in (span paths are relative to it).
 * Returns { violations: [{ file, line, lint, why }], allowed: [{ file, line, lint }] }.
 */
export function checkHits({ hits, workspace, repo, allowList }) {
  const violations = [];
  const allowed = [];
  const perEntryFile = new Map(); // `${entryIdx}|${file}` -> Set of locations
  const used = new Set();
  const toRepo = (name) => {
    const abs = isAbsolute(name) ? name : resolve(workspace, name);
    const rel = relative(repo, abs);
    if (rel === '' || rel.startsWith('..') || isAbsolute(rel)) return { file: name.split(sep).join('/'), outside: true };
    return { file: rel.split(sep).join('/'), outside: false };
  };
  for (const h of hits) {
    const local = h.sites.filter((s) => !s.file.startsWith('<')); // <anon>, <::core::macros> etc.
    const primary = local[0] ?? { file: h.sites[0]?.file ?? '?', line: 0, col: 0 };
    const { file: pfile } = toRepo(primary.file);
    let why = null;
    if (local.length === 0) why = 'hit has no source file (macro-only span)';
    for (const s of local) {
      if (why) break;
      const { file, outside } = toRepo(s.file);
      if (outside) why = `code from outside the repository (${file}): include!/generated code is never allowed`;
      else if (/(^|\/)target\//.test(file)) why = `generated code under target/ (${file}) is never allowed`;
      else {
        const idx = allowList.findLastIndex((e) => e.re.test(file));
        const entry = allowList[idx];
        if (!entry) why = `${file} is not on the allow-list in ci.yml`;
        else if (!entry.lints.includes(h.lint)) why = `allow-list entry "${entry.glob}" does not cover ${h.lint} (${file})`;
        else {
          used.add(idx);
          if (s === local[0]) {
            const k = `${idx}|${file}`;
            if (!perEntryFile.has(k)) perEntryFile.set(k, new Set());
            const set = perEntryFile.get(k);
            set.add(`${s.line}:${s.col}`);
            if (set.size > entry.sites) why = `allow-list entry "${entry.glob}" allows at most sites=${entry.sites} per file`;
          }
        }
      }
    }
    if (why) violations.push({ file: pfile, line: primary.line, lint: h.lint, why });
    else allowed.push({ file: pfile, line: primary.line, lint: h.lint });
  }
  allowList.forEach((e, idx) => {
    if (!used.has(idx)) {
      violations.push({
        file: '.github/workflows/ci.yml',
        line: 1,
        lint: e.lints.join(','),
        why: `allow-list entry "${e.glob}" matched no force-warn hit: stale entry, or the run did not use ${FORCE_WARN_FLAGS.join(' ')}`,
      });
    }
  });
  return { violations, allowed };
}

function main(argv) {
  const args = { json: null, workspace: 'backend', repo: '.' };
  for (let i = 0; i < argv.length; i += 2) {
    const key = argv[i].replace(/^--/, '');
    if (!['json', 'workspace', 'repo'].includes(key) || argv[i + 1] === undefined) {
      console.error(`unknown or incomplete argument: ${argv[i]}`);
      return 2;
    }
    args[key] = argv[i + 1];
  }
  if (!args.json) {
    console.error('--json <file> is required');
    return 2;
  }
  let allowList;
  try {
    allowList = parseAllowList(process.env.CLIPPY_ALLOW_LIST);
  } catch (e) {
    console.error(`::error title=clippy allow-list broken::${e.message}`);
    return 1;
  }
  const { hits, finished, errors } = parseClippyJson(readFileSync(args.json, 'utf8'));
  if (finished !== true || errors > 0) {
    console.log(`::error title=clippy force-warn run failed::build-finished=${finished}, ${errors} error message(s)`);
    return 1;
  }
  const repo = resolve(args.repo);
  const { violations, allowed } = checkHits({ hits, workspace: resolve(args.workspace), repo, allowList });
  for (const a of allowed) console.log(`allowed  ${a.file}:${a.line}  clippy::${a.lint}`);
  for (const v of violations) {
    console.log(`::error file=${v.file},line=${v.line},title=clippy::${v.lint} used outside the allow-list::${v.why}`);
  }
  console.log(`force-warn: ${hits.length} hit(s), ${allowed.length} allowed, ${violations.length} violation(s)`);
  return violations.length === 0 ? 0 : 1;
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  process.exitCode = main(process.argv.slice(2));
}
