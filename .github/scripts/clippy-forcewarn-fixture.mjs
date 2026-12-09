#!/usr/bin/env node
// Proves the force-warn layer (T-0043 rounds 3-4) on a seeded cargo workspace: .github/scripts/fixtures/clippy-forcewarn
// Runs clippy there the way ci.yml does — a dev pass (--all-targets --all-features) and a production pass (--release,
// one product package, default features) with the same FORCE_WARN_FLAGS — plus `cargo metadata`, then the checker
// with a fixture allow-list that names only allowed/src/lib.rs. Expected:
//   - the allowed crate passes, and EVERY seeded crate fNN is reported by the union of the two passes
//     (each hides its one use of the fixture's disallowed method in a different way; descriptions: private repo)
//   - the plain `-D warnings` run does NOT see them (so the force-warn layer is what catches them)
//   - the round-4 forms f11/f12 are NOT seen by the dev pass alone (so the production pass is what catches them)
//   - the seeded path crates pNN are never seen by clippy, and checkMetadata reports every one of them
// Exit 0 = all expectations hold. Needs cargo (rust job). Usage: node .github/scripts/clippy-forcewarn-fixture.mjs
import { spawnSync } from 'node:child_process';
import { readdirSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseAllowList } from './clippy-allow-guard.mjs';
import { FORCE_WARN_FLAGS, checkHits, checkMetadata, mergeRuns, parseClippyJson } from './clippy-forcewarn-check.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const repo = join(here, '..', '..');
const ws = join(here, 'fixtures', 'clippy-forcewarn');
const prefix = '.github/scripts/fixtures/clippy-forcewarn';
const seeded = readdirSync(ws).filter((d) => /^f\d\d$/.test(d)).sort();
const PROD_ONLY = ['f11', 'f12']; // round-4 forms: compiled only in the production configuration
const PATH_SEEDED = ['p01', 'p02']; // round-4 forms: local crates that are not workspace members

const DEV = ['--workspace', '--all-targets', '--all-features'];
const PROD = ['--release', '-p', 'top'];

function cargo(args) {
  const r = spawnSync('cargo', args, { cwd: ws, encoding: 'utf8', maxBuffer: 1 << 28 });
  if (r.status !== 0) {
    console.error(r.stderr);
    throw new Error(`cargo ${args.join(' ')} exited ${r.status}`);
  }
  return r.stdout;
}
const clippy = (sel, extra) => parseClippyJson(cargo(['clippy', ...sel, '--message-format=json', '--', ...extra]));

const failures = [];
const expect = (ok, what) => {
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${what}`);
  if (!ok) failures.push(what);
};

expect(seeded.length >= 12, `${seeded.length} seeded crates found`);

// 1) baseline: with only -D warnings no seeded use is visible (each form really hides its use)
const plain = clippy(DEV, ['-D', 'warnings']);
expect(plain.finished === true && plain.hits.length === 0, `plain -D warnings run is clean (${plain.hits.length} hit(s)): the forms hide the use`);

// 2) the two force-warn passes + checker over the union
const dev = clippy(DEV, [...FORCE_WARN_FLAGS, '-D', 'warnings']);
const prod = clippy(PROD, [...FORCE_WARN_FLAGS, '-D', 'warnings']);
expect(dev.finished === true && dev.errors === 0, 'dev force-warn pass (with -D warnings) finishes: force-warn hits stay warnings');
expect(prod.finished === true && prod.errors === 0, 'production force-warn pass (--release) finishes');
for (const crate of PROD_ONLY) {
  expect(!dev.hits.some((h) => h.crate === crate), `${crate} is not visible to the dev pass alone (needs the production pass)`);
}
const run = mergeRuns([dev, prod]);
const allowList = parseAllowList(`${prefix}/allowed/src/lib.rs = disallowed_methods sites=1`);
const { violations, allowed } = checkHits({ hits: run.hits, workspace: ws, repo, allowList });
expect(allowed.length === 1 && allowed[0].file === `${prefix}/allowed/src/lib.rs`, 'the allow-listed use passes');
for (const crate of seeded) {
  // hits are attributed to the crate cargo compiled (included / generated sources live elsewhere on disk)
  const own = run.hits.filter((h) => h.crate === crate);
  const v = checkHits({ hits: own, workspace: ws, repo, allowList }).violations.filter((x) => !x.file.endsWith('ci.yml'));
  expect(own.length > 0 && v.length === own.length, `seeded ${crate} is reported: ${v.map((x) => x.why).join('; ') || 'NOT SEEN'}`);
}
expect(violations.length >= seeded.length, `${violations.length} violation(s) for ${seeded.length} seeded crate(s)`);
for (const x of violations) console.log(`  violation  ${x.file}:${x.line}  ${x.why}`);

// 3) local crates outside the workspace: clippy never sees them, the metadata check reports each
for (const crate of PATH_SEEDED) {
  expect(!run.hits.some((h) => h.crate === crate), `${crate} is never linted by clippy (not a workspace member)`);
}
const meta = JSON.parse(cargo(['metadata', '--format-version', '1']));
const outside = checkMetadata(meta, repo);
for (const crate of PATH_SEEDED) {
  const o = outside.find((x) => x.name === crate);
  expect(Boolean(o), `seeded ${crate} is reported by the metadata check: ${o ? `${o.file}: ${o.why}` : 'NOT SEEN'}`);
}
expect(outside.length === PATH_SEEDED.length, `metadata check: ${outside.length} report(s), members are not reported`);

if (failures.length) {
  console.log(`::error title=force-warn fixture::${failures.length} expectation(s) failed`);
  process.exitCode = 1;
} else {
  console.log(`force-warn fixture: all ${seeded.length} seeded forms + ${PATH_SEEDED.length} path forms reported, allowed use passes`);
}
