// Offline checks of the local file storage (T-0111 F0): compose rules, and check.sh against a stub server. No Docker.
//   node --test infra/docker/storage/tests/static.test.mjs
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFile, execFileSync } from 'node:child_process';
import { createServer } from 'node:http';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const repo = join(dirname(fileURLToPath(import.meta.url)), '..', '..', '..', '..');
const read = (path) => readFileSync(join(repo, path), 'utf8');
const code = (text) => text.split('\n').filter((l) => !l.trim().startsWith('#')).join('\n');
const service = code(read('infra/docker/storage/service.yml'));
const demo = code(read('infra/docker/demo/compose.yml'));
const dev = code(read('infra/docker/docker-compose.yml'));
const storageOf = (text) => text.slice(text.indexOf('\n  storage:\n'), text.indexOf('\nnetworks:\n'));

test('SeaweedFS pinned by tag and digest, limited, unprivileged, telemetry off', () => {
  assert.match(service, /image: ghcr\.io\/chrislusf\/seaweedfs:\d+\.\d+@sha256:[0-9a-f]{64}$/m);
  assert.match(service, /mem_limit: \d+m$/m);
  assert.match(service, /user: "1000:1000"/);
  assert.match(service, /cap_drop: \[ALL\]/);
  assert.match(service, /no-new-privileges:true/);
  for (const flag of ['master.telemetry', 'webdav', 'admin.ui', 'mq.broker', 'vector', 's3.autoCreateBucket']) {
    assert.ok(service.includes(`- -${flag}=false`), flag);
  }
});

test('no key, no start: SeaweedFS without keys would serve everyone', () => {
  assert.match(service, /if \[ -z "\$\$AWS_ACCESS_KEY_ID" \] \|\| \[ -z "\$\$AWS_SECRET_ACCESS_KEY" \]/);
  assert.ok(service.indexOf('exit 1') < service.indexOf('exec /entrypoint.sh'));
  assert.match(storageOf(demo), /AWS_SECRET_ACCESS_KEY: \$\{DEMO_S3_SECRET_KEY:\?/);
  assert.match(storageOf(dev), /AWS_SECRET_ACCESS_KEY: \$\{LOCAL_S3_SECRET_KEY:-\}/); // empty → the guard above stops it
});

test('demo and dev: same service, only the S3 port, loopback, own network, named volume', () => {
  for (const [name, text, volume] of [['demo', demo, 'demo-storage'], ['dev', dev, 'datropix-storage']]) {
    const part = storageOf(text);
    assert.match(part, /file: (\.\.\/)?storage\/service\.yml/, name);
    const ports = [...part.matchAll(/- "([^"]+)"/g)].map((m) => m[1]);
    assert.equal(ports.length, 1, name);
    assert.match(ports[0], /^127\.0\.0\.1:\$\{[A-Z0-9_]+:-\d+\}:8333$/, name);
    assert.match(part, /networks: \[storage\]/, name);
    assert.ok(part.includes(`- ${volume}:/data`), name);
    assert.match(text.slice(text.indexOf('\nvolumes:\n')), new RegExp(`^  ${volume}:$`, 'm'), name);
  }
  assert.match(storageOf(dev), /profiles: \[files\]/); // the database alone stays the default
});

test('keys: generated into gitignored files, never printed; demo-down needs no key', () => {
  const up = read('scripts/demo-up.sh');
  assert.match(up, /set_if_missing DEMO_S3_ACCESS_KEY "\$\(gen\)"/);
  assert.match(up, /set_if_missing DEMO_S3_SECRET_KEY "\$\(gen\)\$\(gen\)"/);
  assert.match(read('scripts/demo-down.sh'), /DEMO_S3_ACCESS_KEY=x DEMO_S3_SECRET_KEY=x/);
  for (const path of ['scripts/demo-up.sh', 'infra/docker/storage/dev-keys.sh', 'infra/docker/storage/check.sh']) {
    for (const line of read(path).split('\n').filter((l) => /\becho\b/.test(l) && !/>>"\$env_file"/.test(l))) {
      assert.doesNotMatch(line.slice(line.search(/\becho\b/)), /\$\{?(secret|access|[A-Z0-9_]*S3_(ACCESS|SECRET)[A-Z_]*)\b/, `${path}: ${line.trim()}`);
    }
  }
  // $2 is the value in set_if_missing: it may only go into the file.
  assert.doesNotMatch(read('infra/docker/storage/dev-keys.sh').replace(/^.*; \} >"\$env_file\.tmp"; then$/m, ''), /(echo|printf)[^\n]*\$2/);
  for (const file of ['infra/docker/.env', 'infra/docker/demo/.env']) execFileSync('git', ['check-ignore', '-q', file], { cwd: repo });
});

test('demo-up: api and worker both get storage, the test scanner and the local key, and only with APP_ENV=local', () => {
  const up = code(read('scripts/demo-up.sh'));
  for (const name of ['ENDPOINT', 'REGION', 'BUCKET', 'ACCESS_KEY_ID', 'SECRET_ACCESS_KEY']) {
    assert.match(up, new RegExp(`^export .*\\bFILES_S3_${name}=`, 'm'), name);
  }
  for (const name of ['worker', 'api']) {
    // The whole start command: its continued lines up to nohup.
    const start = up.match(new RegExp(`^APP_ENV=local (?:.*\\\\\\n)+  nohup "\\$\\(bin ${name}\\)"`, 'm'))?.[0] ?? '';
    for (const part of ['FILES_SCANNER=test ', 'SECRETS_KEK=local ', 'SECRETS_LOCAL_KEK_FILE="$kek_file" ']) {
      assert.ok(start.includes(part), `${name}: ${part}`);
    }
  }
  // Never exported: nothing else that demo-up starts inherits the test scanner.
  assert.equal(up.split('FILES_SCANNER').length - 1, 2);
});

// A stand-in S3 server: accepts a request whose signature names the right key. It does NOT verify signatures (the
// live check in CI job keycloak-live does, against the real image); it proves check.sh notices an open storage.
async function runCheck(args, { open = false, corrupt = false } = {}) {
  const objects = new Map();
  const server = createServer((req, res) => {
    const chunks = [];
    req.on('data', (c) => chunks.push(c));
    req.on('end', () => {
      const path = req.url.split('?')[0];
      const reply = (status, body) => { res.writeHead(status); res.end(body); };
      const signed = /^AWS4-HMAC-SHA256 Credential=stubaccess\/\d{8}\/us-east-1\/s3\/aws4_request/.test(req.headers.authorization ?? '');
      if (!signed && !open) return reply(403);
      if (req.method === 'PUT') { objects.set(path, Buffer.concat(chunks)); return reply(200); }
      if (req.method === 'DELETE') { objects.delete(path); return reply(204); }
      if (!objects.has(path)) return reply(req.url.includes('list-type') ? 200 : 404);
      return reply(200, corrupt ? 'other bytes' : objects.get(path));
    });
  });
  await new Promise((done) => server.listen(0, '127.0.0.1', done));
  const tmp = mkdtempSync(join(tmpdir(), 'storage-check-'));
  const env = join(tmp, 'env');
  writeFileSync(env, `DEMO_S3_ACCESS_KEY=stubaccess\nDEMO_S3_SECRET_KEY=stubsecretvalue\nDEMO_S3_PORT=${server.address().port}\n`);
  try {
    return await new Promise((done) => {
      execFile('bash', ['infra/docker/storage/check.sh', ...args], {
        cwd: repo, env: { ...process.env, DEMO_S3_PORT: '', STORAGE_CHECK_ENV_FILE: env.replaceAll('\\', '/') },
      }, (error, stdout, stderr) => done({ code: error ? error.code : 0, out: stdout + stderr }));
    });
  } finally {
    server.close();
    server.closeAllConnections();
    rmSync(tmp, { recursive: true, force: true });
  }
}

test('check.sh fails on an open storage, and never prints a key', async () => {
  const result = await runCheck(['demo'], { open: true });
  assert.equal(result.code, 1, result.out);
  assert.match(result.out, /ok {3}upload with the key/);
  assert.match(result.out, /FAIL download without a key is refused: expected HTTP 403, got 200/);
  assert.doesNotMatch(result.out, /stubsecretvalue|stubaccess/);
});

test('check.sh: signed requests pass on a closed storage; changed bytes and a lost object are noticed', async () => {
  const closed = await runCheck(['demo']);
  // The stub does not verify signatures, so exactly the wrong-secret line fails here; the live run covers it.
  assert.deepEqual(closed.out.match(/^FAIL .*$/gm), ['FAIL download with a wrong secret is refused: expected HTTP 403, got 200'], closed.out);
  assert.match((await runCheck(['demo'], { corrupt: true })).out, /FAIL downloaded bytes equal the uploaded bytes/);
  const lost = await runCheck(['demo', 'verify']);
  assert.equal(lost.code, 1);
  assert.match(lost.out, /FAIL the kept object is still there: expected HTTP 200, got 404/);
});
