// T-0275: CI pulls third-party images from this repo's GHCR copies (ghcr.io/mohaxnan/ci-mirror/<name>:<tag>),
// made by .github/workflows/mirror-images.yml from the list .github/image-mirror.txt with the same digests.
// Run: node --test .github/scripts/image-mirror.test.mjs
//   1. every list line is <source>/<name>:<tag>@sha256:<64 hex>, names unique;
//   2. every reference to a copy anywhere in the tracked tree is pinned and equals a list line (name, tag, digest);
//   3. the merge gate and the image builds pull only copies: every `image:` key of ci.yml / deploy-staging.yml and
//      every FROM / `# syntax=` of the CI-built Dockerfiles (stage names and ${ARG} excepted).
//   4. token handling (T-0116 s697-1..3): no workflow has `secrets.<name>` (the job token is `github.token`); a job
//      with `packages: write` runs only on push / workflow_dispatch / schedule; every `docker login` step sets its own
//      DOCKER_CONFIG; mirror-images verifies only on pull_request; deploy-staging deletes its GHCR config after the builds.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..', '..');
const read = (rel) => readFileSync(join(root, rel), 'utf8');
const MIRROR = 'ghcr.io/mohaxnan/ci-mirror/';
const LINE = /^([a-z0-9.-]+\/(?:[a-z0-9._-]+\/)*)([a-z0-9._-]+):([A-Za-z0-9._-]+)@sha256:([0-9a-f]{64})$/;

const entries = read('.github/image-mirror.txt').split(/\r?\n/).map((l) => l.trim()).filter((l) => l && !l.startsWith('#'));
const byName = new Map();

test('list: every line is <source>/<name>:<tag>@sha256:<digest>, never the mirror itself, names unique', () => {
  assert.ok(entries.length >= 5, `only ${entries.length} images listed`);
  for (const e of entries) {
    const m = e.match(LINE);
    assert.ok(m, `bad line: ${e}`);
    assert.ok(!e.startsWith(MIRROR), `the mirror cannot be its own source: ${e}`);
    assert.ok(!byName.has(m[2]), `name listed twice: ${m[2]}`);
    byName.set(m[2], { tag: m[3], digest: m[4] });
  }
});

const COPY = new RegExp(`${MIRROR.replace(/[./]/g, '\\$&')}[^\\s"'\`)\\\\]*`, 'g');

test('every reference to a copy in the tracked tree is pinned and equals a list line', () => {
  const files = execFileSync('git', ['ls-files', '-z'], { cwd: root, encoding: 'utf8' }).split('\0').filter(Boolean)
    .filter((f) => !f.startsWith('ai-workspace/') && f !== '.github/scripts/image-mirror.test.mjs');
  let refs = 0;
  for (const f of files) {
    let text;
    try { text = read(f); } catch { continue; }
    if (!text.includes(MIRROR)) continue;
    for (const [ref] of text.matchAll(COPY)) {
      // Prose may name the namespace itself (`ghcr.io/mohaxnan/ci-mirror/…`, `<name>:<tag>`); an image never has '<' or '…'.
      if (/^ghcr\.io\/mohaxnan\/ci-mirror\/(?:$|…|<)/.test(ref)) continue;
      refs += 1;
      const m = ref.match(/^ghcr\.io\/mohaxnan\/ci-mirror\/([a-z0-9._-]+):([A-Za-z0-9._-]+)@sha256:([0-9a-f]{64})$/);
      assert.ok(m, `${f}: copy not pinned by tag AND digest: ${ref}`);
      const want = byName.get(m[1]);
      assert.ok(want, `${f}: ${m[1]} is not in .github/image-mirror.txt`);
      assert.equal(`${m[2]}@${m[3]}`, `${want.tag}@${want.digest}`, `${f}: ${ref} differs from the list`);
    }
  }
  assert.ok(refs >= 8, `only ${refs} pinned references to copies found`);
});

const copyOnly = (where, image) => assert.ok(image.startsWith(MIRROR), `${where}: pulls ${image}, not the GHCR copy`);

test('merge gate + deploy build: every workflow image: key uses a copy', () => {
  for (const wf of ['.github/workflows/ci.yml', '.github/workflows/deploy-staging.yml']) {
    for (const [, image] of read(wf).matchAll(/^[ \t]+image:[ \t]+(\S+)/gm)) copyOnly(wf, image);
  }
  assert.ok((read('.github/workflows/ci.yml').match(/^[ \t]+image:[ \t]+/gm) ?? []).length >= 2);
});

test('CI-built Dockerfiles: every FROM and # syntax= uses a copy (stage names and ${ARG} excepted)', () => {
  for (const df of ['backend/Dockerfile', '.github/scripts/canonical/backend-Dockerfile.txt',
    'backend/bins/bootstrap-migrate/tests/acceptance.Dockerfile']) {
    const text = read(df);
    const stages = new Set([...text.matchAll(/^FROM\s+\S+\s+AS\s+(\S+)/gim)].map((m) => m[1].toLowerCase()));
    const syntax = text.match(/^#\s*syntax\s*=\s*(\S+)/im);
    if (syntax) copyOnly(df, syntax[1]);
    let froms = 0;
    for (const [, image] of text.matchAll(/^FROM\s+(?:--platform=\S+\s+)?(\S+)/gim)) {
      froms += 1;
      if (stages.has(image.toLowerCase()) || image.startsWith('${')) continue;
      copyOnly(df, image);
    }
    assert.ok(froms >= 2, `${df}: no FROM found`);
  }
});

test('seed: a public image in a service or a FROM is caught', () => {
  const bad = 'public.ecr.aws/docker/library/postgres:17.6-alpine@sha256:' + 'a'.repeat(64);
  assert.throws(() => copyOnly('seed', bad));
  assert.doesNotThrow(() => copyOnly('seed', `${MIRROR}postgres:17.6-alpine@sha256:${'a'.repeat(64)}`));
  // The reference scanner stops where a YAML/shell/Markdown token ends, so the digest stays part of the match.
  assert.deepEqual([...`image: "${MIRROR}x:1@sha256:${'b'.repeat(64)}" \\`.matchAll(COPY)].map((m) => m[0]),
    [`${MIRROR}x:1@sha256:${'b'.repeat(64)}`]);
});

// --- Token handling (T-0116 s697-1..3) --------------------------------------------------------------------------
const WORKFLOWS = execFileSync('git', ['ls-files', '.github/workflows/*.yml'], { cwd: root, encoding: 'utf8' })
  .split(/\r?\n/).filter(Boolean);

// jobsOf(text): [{ name, body }] for every job under the top-level `jobs:` key (two-space job keys).
const jobsOf = (text) => {
  const at = text.search(/^jobs:\s*$/m);
  if (at < 0) return [];
  const parts = text.slice(at).split(/^ {2}([A-Za-z0-9_-]+):[ \t]*$/m);
  const jobs = [];
  for (let i = 1; i < parts.length; i += 2) jobs.push({ name: parts[i], body: parts[i + 1] });
  return jobs;
};
// stepsOf(body): the text of every step (`      - name:` / `      - uses:` starts one).
const stepsOf = (body) => body.split(/^(?= {6}- (?:name|uses):)/m).slice(1);

// A job that may write packages never runs for pull_request: its `if:` names only push / dispatch / schedule.
const writeJobProblems = (wf, text) => jobsOf(text).flatMap(({ name, body }) => {
  if (!/^\s+packages:\s*write\b/m.test(body)) return [];
  const cond = body.match(/^ {4}if:\s*(.+)$/m)?.[1] ?? '';
  const events = [...cond.matchAll(/github\.event_name\s*==\s*'([a-z_]+)'/g)].map((m) => m[1]);
  const ok = events.length > 0 && !/pull_request|!=/.test(cond)
    && events.every((e) => ['push', 'workflow_dispatch', 'schedule'].includes(e));
  return ok ? [] : [`${wf} job ${name}: packages: write without an if: limited to push / workflow_dispatch / schedule`];
});

// Public-repo rule I3 (AREA.md): no repository secrets; the job token is `github.token`.
const secretProblems = (wf, text) => [...text.matchAll(/secrets\.[A-Za-z_][A-Za-z0-9_]*/g)].map((m) => `${wf}: ${m[0]}`);

// A `docker login` step keeps the token out of ~/.docker/config.json: DOCKER_CONFIG is set in that step.
const loginProblems = (wf, text) => jobsOf(text).flatMap(({ name, body }) => stepsOf(body)
  .filter((s) => /docker login/.test(s) && !/DOCKER_CONFIG/.test(s))
  .map((s) => `${wf} job ${name}: docker login without a step-local DOCKER_CONFIG: ${s.split('\n')[0].trim()}`));

test('workflows: packages are written only off pull_request, no secrets.*, every docker login uses its own config', () => {
  assert.ok(WORKFLOWS.includes('.github/workflows/mirror-images.yml'));
  const problems = WORKFLOWS.flatMap((wf) => {
    const text = read(wf);
    return [...writeJobProblems(wf, text), ...secretProblems(wf, text), ...loginProblems(wf, text)];
  });
  assert.deepEqual(problems, []);
});

test('mirror-images: pull requests only verify (packages: read, MODE=verify); writes run off pull_request', () => {
  const jobs = new Map(jobsOf(read('.github/workflows/mirror-images.yml')).map((j) => [j.name, j.body]));
  const verify = jobs.get('verify');
  const mirror = jobs.get('mirror');
  assert.ok(verify && mirror, 'jobs verify + mirror expected');
  assert.match(verify, /^ {4}if:.*github\.event_name == 'pull_request'/m);
  assert.match(verify, /^\s+packages:\s*read\b/m);
  assert.doesNotMatch(verify, /packages:\s*write|MODE:\s*write/);
  assert.match(verify, /MODE:\s*verify/);
  assert.match(mirror, /MODE:\s*write/);
  for (const [name, body] of jobs) {
    if (name !== 'verify') assert.doesNotMatch(body.match(/^ {4}if:.*$/m)?.[0] ?? 'if: (none)', /pull_request|none/, name);
  }
});

test('deploy-staging build: the GHCR docker config is removed (if: always) before any later step', () => {
  const build = jobsOf(read('.github/workflows/deploy-staging.yml')).find((j) => j.name === 'build');
  assert.ok(build, 'job build expected');
  const steps = stepsOf(build.body);
  const rm = steps.findIndex((s) => /rm -rf "\$RUNNER_TEMP\/ghcr-docker-config"/.test(s));
  assert.ok(rm > 0, 'removal step expected');
  assert.match(steps[rm], /if:\s*always\(\)/);
  steps.forEach((s, i) => {
    if (/ghcr-docker-config/.test(s) && i !== rm) assert.ok(i < rm, `step after the removal uses the GHCR config: ${s.split('\n')[0]}`);
  });
  assert.ok(steps.slice(0, rm).filter((s) => /DOCKER_CONFIG: \$\{\{ runner\.temp \}\}\/ghcr-docker-config/.test(s)).length >= 3);
});

test('seed: write-on-PR, secrets.* and a docker login without its own config are caught', () => {
  const wf = (job) => `on: [pull_request]\njobs:\n  x:\n${job}`;
  assert.equal(writeJobProblems('s', wf('    permissions:\n      packages: write\n')).length, 1);
  assert.equal(writeJobProblems('s', wf("    if: github.event_name != 'schedule'\n    permissions:\n      packages: write\n")).length, 1);
  assert.equal(writeJobProblems('s', wf("    if: github.event_name == 'push' || github.event_name == 'pull_request'\n    permissions:\n      packages: write\n")).length, 1);
  assert.equal(writeJobProblems('s', wf("    if: github.event_name == 'push'\n    permissions:\n      packages: write\n")).length, 0);
  assert.equal(secretProblems('s', 'password: ${{ secrets.GITHUB_TOKEN }}').length, 1);
  assert.equal(secretProblems('s', '# no secrets.* here; token: ${{ github.token }}').length, 0);
  const step = (env) => wf(`    steps:\n      - name: login\n${env}        run: docker login ghcr.io\n`);
  assert.equal(loginProblems('s', step('')).length, 1);
  assert.equal(loginProblems('s', step('        env:\n          DOCKER_CONFIG: /tmp/c\n')).length, 0);
});
