#!/usr/bin/env node
// Which heavy CI jobs a change needs (ci-throughput, 2026-12-27). Read by the `changes` job in ci.yml.
//
// The `changes` job already skips every heavy job on a docs-only change (ai-workspace/ or *.md, markdown build
// inputs excepted, T-0106). This script narrows the remaining case, per job family, FAIL CLOSED:
//
//   rust     (jobs rust, rust-test, isolation)  needed unless every non-docs path is a FRONTEND path:
//            web/, packages/, tests/e2e/, root package.json / package-lock.json. Nothing in backend/ or
//            tests/isolation/ reads those (checked: no include_str!/fs read of web/ or packages/ in Rust code).
//   contract (job contract)                     needed when rust is, or when packages/api-client/ or the root
//            package.json / package-lock.json changed (the contract check runs `npm ci` and type-checks the
//            generated client).
//   node     (job node)                         needed unless every non-docs path is under backend/ AND none of
//            them is a backend file the web/packages code reads. Web tests DO read backend sources (e.g.
//            web/src/modules/roles/rolesModel.test.ts reads backend/crates/access/src/catalog.rs), so the list is
//            computed from the tree, never hand-kept: every `backend/<path>` text in a tracked non-markdown file
//            under web/ or packages/ is a reference (a folder reference covers everything below it; a bare
//            `backend/` covers all of backend/). A path built in a way this scan cannot read — a string literal
//            ending in `backend` ('../backend', "backend") or a Windows separator (backend\) — is "unresolved":
//            then every backend change needs node (fail closed). False positives (a path in a comment) only
//            make more PRs run node.
//
// Any path outside the known roots (root files, .github/, infra/, scripts/, mobile/, browser-runner/, ...) needs
// every job family. No changed path at all, or only docs paths, also needs everything (fail closed: the changes job
// handles docs-only itself and calls this script only for a non-docs change).
//
// Usage: node .github/scripts/ci-scope.mjs --repo <dir> --changed <NUL-separated path list> --md-inputs <json>
//   --md-inputs: the output of md-build-inputs.mjs ({ inputs: [...], unresolved: [...] }).
//   stdout: JSON { rust, node, contract, nonDocs, webReadsBackend: { refs, unresolved } }
// Node built-ins only, no npm install.
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';

const FRONTEND = [/^web\//, /^packages\//, /^tests\/e2e\//, /^package\.json$/, /^package-lock\.json$/];
const CONTRACT_INPUTS = [/^packages\/api-client\//, /^package\.json$/, /^package-lock\.json$/];
const BACKEND = /^backend\//;

const REF = /backend\/[A-Za-z0-9_./-]*/g;
// A string literal that ENDS in `backend` (not the possessive "backend's"), or a backslash separator.
const UNRESOLVED = /backend(?:['"`](?![A-Za-z])|\\)/;

/** Same docs rule as the changes job (ci.yml) — keep the two in step. */
export function isDocs(path, md) {
  if (path.includes('\n')) return false;
  if (md.inputs.includes(path)) return false;
  if (md.unresolved.length > 0 && path.endsWith('.md')) return false;
  return path.startsWith('ai-workspace/') || path.endsWith('.md');
}

/** Scans file texts ({ file, text }[]) for backend references. Returns { refs: [...], unresolved: ["file:line"] }. */
export function scanBackendRefs(files) {
  const refs = new Set();
  const unresolved = [];
  for (const { file, text } of files) {
    text.split('\n').forEach((line, i) => {
      for (const m of line.matchAll(REF)) refs.add(m[0].replace(/[./]+$/, ''));
      if (UNRESOLVED.test(line)) unresolved.push(`${file}:${i + 1}`);
    });
  }
  return { refs: [...refs].sort(), unresolved };
}

function referenced(path, refs) {
  return refs.some((r) => path === r || path.startsWith(`${r}/`));
}

/** paths: changed paths; md: md-build-inputs result; web: scanBackendRefs result. */
export function classify(paths, md, web) {
  const nonDocs = paths.filter((p) => !isDocs(p, md));
  // Fail closed (h795-2): no changed path, or only docs paths. The changes job calls this script only when its own
  // docs rule said "not docs-only", so an all-docs list here means the two docs rules drifted apart: run everything.
  if (nonDocs.length === 0) return { rust: true, node: true, contract: true, nonDocs };
  const rust = nonDocs.some((p) => !FRONTEND.some((re) => re.test(p)));
  const contract = rust || nonDocs.some((p) => CONTRACT_INPUTS.some((re) => re.test(p)));
  const node = nonDocs.some(
    (p) => !BACKEND.test(p) || web.unresolved.length > 0 || referenced(p, web.refs),
  );
  return { rust, node, contract, nonDocs };
}

function trackedWebFiles(repo) {
  const out = execFileSync('git', ['-C', repo, 'ls-files', '-z', '--', 'web', 'packages'], {
    encoding: 'utf8',
    maxBuffer: 64 * 1024 * 1024,
  });
  return out
    .split('\0')
    .filter((f) => f && !f.endsWith('.md'))
    .map((file) => {
      const buf = readFileSync(`${repo}/${file}`);
      return buf.includes(0) ? null : { file, text: buf.toString('utf8') }; // skip binary files
    })
    .filter(Boolean);
}

function main(argv) {
  const arg = (name) => {
    const i = argv.indexOf(name);
    if (i < 0 || !argv[i + 1]) throw new Error(`missing ${name}`);
    return argv[i + 1];
  };
  const repo = arg('--repo');
  const paths = readFileSync(arg('--changed'), 'utf8').split('\0').filter(Boolean);
  const md = JSON.parse(readFileSync(arg('--md-inputs'), 'utf8'));
  if (!Array.isArray(md.inputs) || !Array.isArray(md.unresolved)) throw new Error('bad --md-inputs JSON');
  const web = scanBackendRefs(trackedWebFiles(repo));
  const result = classify(paths, md, web);
  process.stdout.write(`${JSON.stringify({ ...result, webReadsBackend: web })}\n`);
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  try {
    main(process.argv.slice(2));
  } catch (err) {
    process.stderr.write(`ci-scope: ${err.message}\n`);
    process.exit(1);
  }
}
