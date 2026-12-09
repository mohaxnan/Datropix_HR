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
//
// Round 4: force-warn only sees code that the linted build configuration compiles, and only workspace members.
//   - CI runs the force-warn clippy TWICE: the dev pass (--all-targets --all-features) and the production pass
//     (--release, exactly the package/bin/feature selection of backend/Dockerfile). Every --json file is read;
//     the hits are the union (stale check over the union); every run must end with build-finished success.
//   - --metadata <cargo metadata JSON> is required: every local (path) package must be a workspace member,
//     because clippy never runs on a non-member (path dependency outside the workspace, `exclude`, [patch] path).
//
// Usage: CLIPPY_ALLOW_LIST="..." node .github/scripts/clippy-forcewarn-check.mjs --json <file> [--json <file>...]
//          --metadata <file> [--workspace backend] [--repo .]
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
    hits.push({ lint: m[1], sites, crate: msg.target?.name ?? '?', key });
  }
  return { hits, finished, errors };
}

/** Union of several parsed runs (same diagnostic in two passes counts once). finished = every run finished OK. */
export function mergeRuns(runs) {
  const seen = new Set();
  const hits = [];
  for (const r of runs) {
    for (const h of r.hits) {
      if (seen.has(h.key)) continue;
      seen.add(h.key);
      hits.push(h);
    }
  }
  return {
    hits,
    finished: runs.length > 0 && runs.every((r) => r.finished === true),
    errors: runs.reduce((n, r) => n + r.errors, 0),
  };
}

/**
 * `cargo metadata --format-version 1` check: clippy only runs on workspace members, so every local package
 * (source == null: a path dependency, an `exclude`d crate, a [patch] path) must be one. Registry and git
 * packages are out of scope (supply-chain review). Returns [{ file, name, why }].
 */
export function checkMetadata(meta, repo) {
  const members = new Set(meta?.workspace_members ?? []);
  if (members.size === 0 || !Array.isArray(meta?.packages)) {
    return [{ file: '?', name: '?', why: 'cargo metadata has no workspace members / packages (wrong file?)' }];
  }
  const out = [];
  for (const p of meta.packages) {
    if (p.source != null || members.has(p.id)) continue;
    const rel = relative(repo, p.manifest_path ?? '');
    const file = rel && !rel.startsWith('..') && !isAbsolute(rel) ? rel.split(sep).join('/') : `${p.name} (outside the repository)`;
    out.push({ file, name: p.name, why: `local package "${p.name}" is not a workspace member, so clippy never lints it` });
  }
  return out;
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
  const args = { json: [], metadata: null, workspace: 'backend', repo: '.' };
  for (let i = 0; i < argv.length; i += 2) {
    const key = argv[i].replace(/^--/, '');
    if (!['json', 'metadata', 'workspace', 'repo'].includes(key) || argv[i + 1] === undefined) {
      console.error(`unknown or incomplete argument: ${argv[i]}`);
      return 2;
    }
    if (key === 'json') args.json.push(argv[i + 1]);
    else args[key] = argv[i + 1];
  }
  if (args.json.length === 0 || !args.metadata) {
    console.error('--json <file> (one per clippy pass) and --metadata <file> are required');
    return 2;
  }
  let allowList;
  try {
    allowList = parseAllowList(process.env.CLIPPY_ALLOW_LIST);
  } catch (e) {
    console.error(`::error title=clippy allow-list broken::${e.message}`);
    return 1;
  }
  const runs = args.json.map((f) => parseClippyJson(readFileSync(f, 'utf8')));
  runs.forEach((r, i) => {
    if (r.finished !== true || r.errors > 0) {
      console.log(`::error title=clippy force-warn run failed::${args.json[i]}: build-finished=${r.finished}, ${r.errors} error message(s)`);
    }
  });
  const { hits, finished, errors } = mergeRuns(runs);
  if (finished !== true || errors > 0) return 1;
  const repo = resolve(args.repo);
  let meta;
  try {
    meta = JSON.parse(readFileSync(args.metadata, 'utf8'));
  } catch (e) {
    console.log(`::error title=cargo metadata unreadable::${e.message}`);
    return 1;
  }
  const outside = checkMetadata(meta, repo);
  for (const o of outside) console.log(`::error file=${o.file},line=1,title=local crate outside the clippy workspace::${o.why}`);
  const { violations, allowed } = checkHits({ hits, workspace: resolve(args.workspace), repo, allowList });
  for (const a of allowed) console.log(`allowed  ${a.file}:${a.line}  clippy::${a.lint}`);
  for (const v of violations) {
    console.log(`::error file=${v.file},line=${v.line},title=clippy::${v.lint} used outside the allow-list::${v.why}`);
  }
  console.log(
    `force-warn: ${runs.length} pass(es), ${hits.length} hit(s), ${allowed.length} allowed, ${violations.length} violation(s); ` +
      `${outside.length} local package(s) outside the workspace`,
  );
  return violations.length === 0 && outside.length === 0 ? 0 : 1;
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  process.exitCode = main(process.argv.slice(2));
}
