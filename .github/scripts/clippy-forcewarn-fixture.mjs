#!/usr/bin/env node
// Proves the force-warn layer (T-0043 round 3) on a seeded cargo workspace: .github/scripts/fixtures/clippy-forcewarn
// Runs clippy there with the same FORCE_WARN_FLAGS as ci.yml, then checkHits with a fixture allow-list that names
// only allowed/src/lib.rs. Expected: the allowed crate passes, and EVERY seeded crate fNN is reported (each hides
// its one use of the fixture's disallowed method in a different way; descriptions: private repo).
// Also proves that the plain `-D warnings` run does NOT see them (so the force-warn layer is what catches them).
// Exit 0 = all expectations hold. Needs cargo (rust job). Usage: node .github/scripts/clippy-forcewarn-fixture.mjs
import { spawnSync } from 'node:child_process';
import { readdirSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseAllowList } from './clippy-allow-guard.mjs';
import { FORCE_WARN_FLAGS, checkHits, parseClippyJson } from './clippy-forcewarn-check.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const repo = join(here, '..', '..');
const ws = join(here, 'fixtures', 'clippy-forcewarn');
const prefix = '.github/scripts/fixtures/clippy-forcewarn';
const seeded = readdirSync(ws).filter((d) => /^f\d\d$/.test(d)).sort();

function clippy(extra) {
  const r = spawnSync('cargo', ['clippy', '--workspace', '--all-targets', '--message-format=json', '--', ...extra], {
    cwd: ws,
    encoding: 'utf8',
    maxBuffer: 1 << 28,
  });
  if (r.status !== 0) {
    console.error(r.stderr);
    throw new Error(`cargo clippy ${extra.join(' ')} exited ${r.status}`);
  }
  return parseClippyJson(r.stdout);
}

const failures = [];
const expect = (ok, what) => {
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${what}`);
  if (!ok) failures.push(what);
};

expect(seeded.length >= 10, `${seeded.length} seeded crates found`);

// 1) baseline: with only -D warnings no seeded use is visible (each form really hides its use)
const plain = clippy(['-D', 'warnings']);
expect(plain.finished === true && plain.hits.length === 0, `plain -D warnings run is clean (${plain.hits.length} hit(s)): the forms hide the use`);

// 2) force-warn run + checker
const run = clippy([...FORCE_WARN_FLAGS, '-D', 'warnings']);
expect(run.finished === true && run.errors === 0, 'force-warn run (with -D warnings) finishes: force-warn hits stay warnings');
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

if (failures.length) {
  console.log(`::error title=force-warn fixture::${failures.length} expectation(s) failed`);
  process.exitCode = 1;
} else {
  console.log(`force-warn fixture: all ${seeded.length} seeded forms reported, allowed use passes`);
}
