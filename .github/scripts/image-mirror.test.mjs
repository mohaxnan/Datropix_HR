// T-0275: CI pulls third-party images from this repo's GHCR copies (ghcr.io/mohaxnan/ci-mirror/<name>:<tag>),
// made by .github/workflows/mirror-images.yml from the list .github/image-mirror.txt with the same digests.
// Run: node --test .github/scripts/image-mirror.test.mjs
//   1. every list line is <source>/<name>:<tag>@sha256:<64 hex>, names unique;
//   2. every reference to a copy anywhere in the tracked tree is pinned and equals a list line (name, tag, digest);
//   3. the merge gate and the image builds pull only copies: every `image:` key of ci.yml / deploy-staging.yml and
//      every FROM / `# syntax=` of the CI-built Dockerfiles (stage names and ${ARG} excepted).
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
