// T-0059 tests: node --test .github/scripts/commit-identity.test.mjs
// Seeded commits are made in a throw-away repo under the OS temp dir with RESERVED example addresses
// (example.com / example.org, RFC 2606) — never a real person's address.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { isNoreply, checkCommit, redact, parseLog, run, WEB_FLOW_COMMITTER } from './commit-identity.mjs';

const OK = '181655620+mohaxnan@users.noreply.github.com';

test('noreply forms are accepted (id+login, old login-only form, bots, any letter case)', () => {
  for (const e of [
    OK,
    'claude-qa@users.noreply.github.com',
    '41898282+github-actions[bot]@users.noreply.github.com',
    '49699333+dependabot[bot]@users.noreply.github.com',
    '187505376+MOHAM-ALT@USERS.NOREPLY.GITHUB.COM',
    'a@users.noreply.github.com',
  ]) assert.equal(isNoreply(e), true, e);
});

test('everything else is rejected, including look-alikes', () => {
  for (const e of [
    'someone@example.com',
    'noreply@github.com', // web-flow: committer only, see below
    'someone@users.noreply.github.com.example.com',
    'someone@users-noreply.github.com',
    'someone@noreply.github.com',
    '@users.noreply.github.com',
    '-lead@users.noreply.github.com',
    'trail-@users.noreply.github.com',
    'dou--ble@users.noreply.github.com',
    'abc+login@users.noreply.github.com', // the id part must be digits
    '123+@users.noreply.github.com',
    'two words@users.noreply.github.com',
    `${'a'.repeat(40)}@users.noreply.github.com`, // GitHub logins are at most 39 chars
    'someone@users.noreply.github.com\nX',
    '',
    undefined,
  ]) assert.equal(isNoreply(e), false, String(e));
});

test('author must be noreply; committer may also be GitHub web-flow (noreply@github.com), author may not', () => {
  assert.deepEqual(checkCommit({ authorEmail: OK, committerEmail: OK }), []);
  assert.deepEqual(checkCommit({ authorEmail: OK, committerEmail: WEB_FLOW_COMMITTER }), []);
  assert.deepEqual(checkCommit({ authorEmail: OK, committerEmail: 'NoReply@GitHub.com' }), []);
  assert.deepEqual(checkCommit({ authorEmail: WEB_FLOW_COMMITTER, committerEmail: WEB_FLOW_COMMITTER }),
    [{ field: 'author', email: WEB_FLOW_COMMITTER }]);
  assert.deepEqual(checkCommit({ authorEmail: 'a@example.com', committerEmail: 'b@example.org' }),
    [{ field: 'author', email: 'a@example.com' }, { field: 'committer', email: 'b@example.org' }]);
});

test('redact never prints the address', () => {
  assert.equal(redact('jane.doe@example.com'), 'j***@e***.com');
  assert.equal(redact('x@localhost'), 'x***@l***');
  assert.equal(redact('no-at-sign'), 'n***');
  assert.equal(redact(''), '<empty>');
  assert.ok(!redact('jane.doe@example.com').includes('jane'));
  assert.ok(!redact('jane.doe@example.com').includes('example'));
});

test('parseLog reads the record/unit-separated format', () => {
  const text = `aaa\x1fa@x\x1fb@y\x1e\nbbb\x1fc@x\x1fd@y\x1e\n`;
  assert.deepEqual(parseLog(text), [
    { sha: 'aaa', authorEmail: 'a@x', committerEmail: 'b@y' },
    { sha: 'bbb', authorEmail: 'c@x', committerEmail: 'd@y' },
  ]);
});

// ---- seeded repository ------------------------------------------------------------------------------------
function git(dir, args, env = {}) {
  const r = spawnSync('git', ['-C', dir, ...args], {
    encoding: 'utf8',
    env: { ...process.env, GIT_CONFIG_NOSYSTEM: '1', GIT_CONFIG_GLOBAL: join(dir, '.no-global'), ...env },
  });
  assert.equal(r.status, 0, `git ${args.join(' ')}: ${r.stderr}`);
  return r.stdout.trim();
}
function commit(dir, n, { author, committer }) {
  writeFileSync(join(dir, `f${n}.txt`), `${n}\n`);
  git(dir, ['add', `f${n}.txt`]);
  git(dir, ['-c', 'commit.gpgsign=false', 'commit', '-q', '-m', `c${n}`], {
    GIT_AUTHOR_NAME: 'Seed', GIT_AUTHOR_EMAIL: author, GIT_COMMITTER_NAME: 'Seed', GIT_COMMITTER_EMAIL: committer,
  });
  return git(dir, ['rev-parse', 'HEAD']);
}
function capture(argv) {
  const lines = [];
  const code = run(argv, { out: (s) => lines.push(s), err: (s) => lines.push(s) });
  return { code, text: lines.join('\n') };
}

test('seeded repo: noreply commits pass; a seeded non-noreply author or committer goes red, redacted', (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'commit-identity-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  git(dir, ['init', '-q', '-b', 'main']);
  const base = commit(dir, 0, { author: OK, committer: OK });
  const good = commit(dir, 1, { author: OK, committer: WEB_FLOW_COMMITTER });

  let r = capture(['--repo', dir, '--range', `${base}..${good}`]);
  assert.equal(r.code, 0, r.text);
  assert.match(r.text, /1 commit\(s\).*every author and committer e-mail is a GitHub noreply address/);

  const badAuthor = commit(dir, 2, { author: 'seeded.person@example.com', committer: OK });
  const badCommitter = commit(dir, 3, { author: OK, committer: 'seeded.ci@example.org' });
  r = capture(['--repo', dir, '--range', `${base}..${badCommitter}`]);
  assert.equal(r.code, 1, r.text);
  assert.match(r.text, new RegExp(`${badAuthor.slice(0, 12)} author e-mail s\\*\\*\\*@e\\*\\*\\*\\.com`));
  assert.match(r.text, new RegExp(`${badCommitter.slice(0, 12)} committer e-mail s\\*\\*\\*@e\\*\\*\\*\\.org`));
  assert.ok(!r.text.includes('seeded.person'), 'address must be redacted');
  assert.ok(!r.text.includes('example.com'), 'domain must be redacted');
  assert.match(r.text, /2 non-noreply e-mail\(s\) in 3 commit\(s\)/);

  // X^! = exactly one commit (used for workflow_dispatch / unknown push base)
  r = capture(['--repo', dir, '--range', `${badAuthor}^!`]);
  assert.equal(r.code, 1, r.text);
  r = capture(['--repo', dir, '--range', `${good}^!`]);
  assert.equal(r.code, 0, r.text);

  // .mailmap cannot launder an address (git log --no-mailmap)
  writeFileSync(join(dir, '.mailmap'), `Seed <${OK}> <seeded.person@example.com>\n`);
  r = capture(['--repo', dir, '--range', `${badAuthor}^!`]);
  assert.equal(r.code, 1, r.text);
});

test('empty range: exit 2 unless --allow-empty; bad input: exit 2', (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'commit-identity-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  git(dir, ['init', '-q', '-b', 'main']);
  const a = commit(dir, 0, { author: OK, committer: OK });
  assert.equal(capture(['--repo', dir, '--range', `${a}..${a}`]).code, 2);
  assert.equal(capture(['--repo', dir, '--range', `${a}..${a}`, '--allow-empty']).code, 0);
  assert.equal(capture(['--repo', dir]).code, 2);
  assert.equal(capture(['--repo', dir, '--range', '--all']).code, 2);
  assert.equal(capture(['--repo', dir, '--range', 'a b']).code, 2);
  assert.equal(capture(['--repo', dir, '--range', 'nosuchref..HEAD']).code, 2);
  assert.equal(capture(['--repo', dir, '--range', `${a}^!`, '--bogus']).code, 2);
});
