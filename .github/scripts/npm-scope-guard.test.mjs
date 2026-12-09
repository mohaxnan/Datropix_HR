// Unit + fixture tests for npm-scope-guard.mjs (T-0044).
// Run: node --test .github/scripts/npm-scope-guard.test.mjs
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { checkLock, installedName } from './npm-scope-guard.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const repoRoot = join(here, '..', '..');
const script = join(here, 'npm-scope-guard.mjs');

/** A throwaway repo: { 'path': object|string } written as JSON/text. */
function fixture(files) {
  const repo = mkdtempSync(join(tmpdir(), 'npm-scope-guard-'));
  for (const [path, body] of Object.entries(files)) {
    mkdirSync(dirname(join(repo, path)), { recursive: true });
    writeFileSync(join(repo, path), typeof body === 'string' ? body : JSON.stringify(body, null, 2));
  }
  return repo;
}

const lockWith = (packages) => ({ name: 'root', lockfileVersion: 3, requires: true, packages: { '': { name: 'root' }, ...packages } });
const GOOD = {
  'packages/i18n/package.json': { name: '@datropix/i18n' },
  'package-lock.json': lockWith({
    'node_modules/@datropix/i18n': { resolved: 'packages/i18n', link: true },
    'packages/i18n': { name: '@datropix/i18n', version: '0.0.0' },
    'node_modules/react': { version: '19.0.0', resolved: 'https://registry.npmjs.org/react/-/react-19.0.0.tgz' },
  }),
};

const cli = (repo, ...locks) => spawnSync(process.execPath, [script, '--repo', repo, ...locks], { encoding: 'utf8' });
const check = (repo, lockPath = 'package-lock.json') =>
  checkLock(JSON.parse(readFileSync(join(repo, lockPath), 'utf8')), { lockDir: dirname(join(repo, lockPath)), repo, label: lockPath });

test('installedName takes the last node_modules segment', () => {
  assert.equal(installedName('node_modules/@datropix/x'), '@datropix/x');
  assert.equal(installedName('web/node_modules/a/node_modules/@datropix/y'), '@datropix/y');
  assert.equal(installedName('packages/i18n'), '');
});

test('every tracked package-lock.json in this repo passes', () => {
  const locks = execFileSync('git', ['ls-files', '*package-lock.json'], { cwd: repoRoot, encoding: 'utf8' })
    .split('\n').filter(Boolean);
  assert.ok(locks.includes('package-lock.json'));
  const r = cli(repoRoot, ...locks);
  assert.equal(r.status, 0, r.stdout + r.stderr);
  assert.match(r.stdout, /link {5}package-lock\.json: @datropix\/i18n -> packages\/i18n/);
});

test('a workspace link to the right folder passes; other scopes are ignored', () => {
  const r = check(fixture(GOOD));
  assert.deepEqual(r.problems, []);
  assert.deepEqual(r.links, [{ name: '@datropix/i18n', target: 'packages/i18n' }]);
});

test('a registry copy of @datropix/* fails — fixture (the dependency-confusion case)', () => {
  const repo = fixture({
    ...GOOD,
    'package-lock.json': lockWith({
      'node_modules/@datropix/i18n': {
        version: '99.0.0',
        resolved: 'https://registry.npmjs.org/@datropix/i18n/-/i18n-99.0.0.tgz',
        integrity: 'sha512-AAAA',
      },
    }),
  });
  const r = check(repo);
  assert.equal(r.problems.length, 1);
  assert.match(r.problems[0], /not a workspace link.*registry\.npmjs\.org/);
  const out = cli(repo, 'package-lock.json');
  assert.equal(out.status, 1);
  assert.match(out.stdout, /::error file=package-lock\.json,title=@datropix package not a local link::/);
});

test('a nested registry copy (under another package) fails too', () => {
  const repo = fixture({ ...GOOD, 'package-lock.json': lockWith({ 'node_modules/x/node_modules/@datropix/i18n': { version: '1.0.0' } }) });
  assert.equal(check(repo).problems.length, 1);
});

test('an alias that installs @datropix/* under another path name is caught by "name"', () => {
  const repo = fixture({ ...GOOD, 'package-lock.json': lockWith({ 'node_modules/i18n': { name: '@datropix/i18n', version: '1.0.0' } }) });
  assert.equal(check(repo).problems.length, 1);
});

test('links to a URL, an absolute path, outside the repo, a missing folder or a wrong name fail', () => {
  const cases = {
    url: 'git+https://example.invalid/x.git',
    absolute: '/opt/i18n',
    outside: '../elsewhere/i18n',
    missing: 'packages/nope',
    wrongName: 'packages/other',
  };
  for (const [why, resolved] of Object.entries(cases)) {
    const repo = fixture({
      ...GOOD,
      'packages/other/package.json': { name: '@evil/other' },
      'package-lock.json': lockWith({ 'node_modules/@datropix/i18n': { resolved, link: true } }),
    });
    assert.equal(check(repo).problems.length, 1, why);
  }
});

test('a lockfile in a subfolder resolves links relative to itself', () => {
  const repo = fixture({
    'tools/x/package.json': { name: '@datropix/x' },
    'tools/package-lock.json': lockWith({ 'node_modules/@datropix/x': { resolved: 'x', link: true } }),
  });
  assert.deepEqual(check(repo, 'tools/package-lock.json').problems, []);
});

test('lockfileVersion 1 (no packages map), unreadable files and no arguments fail loudly', () => {
  const repo = fixture({ 'package-lock.json': { lockfileVersion: 1, dependencies: {} }, 'bad/package-lock.json': '{ nope' });
  assert.equal(cli(repo, 'package-lock.json').status, 1);
  assert.equal(cli(repo, 'bad/package-lock.json').status, 1);
  assert.equal(cli(repo).status, 1);
});
