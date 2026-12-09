// T-0059 tests: node --test .github/scripts/commit-identity.test.mjs
// Seeded commits are made in a throw-away repo under the OS temp dir with RESERVED example addresses
// (example.com / example.org, RFC 2606) — never a real person's address.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { isNoreply, isPrintableEmail, checkCommit, redact, parseLog, run, WEB_FLOW_COMMITTER } from './commit-identity.mjs';

// Fictional accounts only (ids 1/2, logins example-*). Real GitHub bot accounts ([bot]) are allowed below.
const OK = '1+example-user@users.noreply.github.com';

test('noreply forms are accepted (id+login, old login-only form, bots, any letter case)', () => {
  for (const e of [
    OK,
    'example-old-form@users.noreply.github.com',
    '41898282+github-actions[bot]@users.noreply.github.com',
    '49699333+dependabot[bot]@users.noreply.github.com',
    '2+Example-User@USERS.NOREPLY.GITHUB.COM',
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

// F2 (claude-security, PR #118): the text after the last '.' is printed only when it is a short TLD shape.
test('redact prints no domain tail beyond a short known-shape TLD, and no control/odd first chars', () => {
  assert.equal(redact('s@e.seeded-surname'), 's***@e***.***');
  assert.equal(redact('s@e.verylongtldxx'), 's***@e***.***'); // 13 letters > 10
  assert.equal(redact('s@e.c0m'), 's***@e***.***');
  assert.equal(redact('s@e.co'), 's***@e***.co');
  assert.equal(redact('s@example.ORG'), 's***@e***.org');
  assert.equal(redact('\x1fx@\x1ey.com'), '****@****.com');
  for (const e of ['s@e.seeded-surname', 'a@b.c.d.private-part', '\x1fx@\x1ey.com']) {
    const m = redact(e);
    assert.ok(!m.includes('seeded') && !m.includes('surname') && !m.includes('private'), m);
    assert.ok(/^[\x20-\x7e]*$/.test(m), `mask must be printable: ${JSON.stringify(m)}`);
  }
});

const H1 = 'a'.repeat(40);
const H2 = 'b'.repeat(40);

test('parseLog reads the record/unit-separated format', () => {
  const text = `${H1}\x1fa@x\x1fb@y\x1e\n${H2}\x1fc@x\x1fd@y\x1e\n`;
  assert.deepEqual(parseLog(text, 2), { commits: [
    { sha: H1, authorEmail: 'a@x', committerEmail: 'b@y' },
    { sha: H2, authorEmail: 'c@x', committerEmail: 'd@y' },
  ] });
});

// F1 (claude-security, PR #118): anything the parser cannot read with confidence → { error }, never commits.
test('parseLog fails closed: wrong field count, non-sha, control chars, count mismatch; error has no raw data', () => {
  const cases = [
    `${H1}\x1fa@x\x1e`, // 2 fields
    `${H1}\x1fa@x\x1fb@y\x1fc@z\x1e`, // 4 fields
    `personal@addr\x1fa@x\x1fb@y\x1e`, // forged record: sha is not 40-hex
    `${H1}\x1fa@x\x7f\x1fb@y\x1e`, // DEL in e-mail
    `${H1}\x1fa b@x\x1fb@y\x1e`, // space
    `${H1}\x1f\x1fb@y\x1e`, // empty e-mail
    `${H1}\x1fa@x\x1fb@é\x1e`, // non-ASCII
  ];
  for (const text of cases) {
    const r = parseLog(text, 1);
    assert.ok(r.error && !r.commits, JSON.stringify(text));
    assert.ok(!/personal|addr|a@x|b@y/.test(r.error), r.error);
  }
  assert.ok(parseLog(`${H1}\x1fa@x\x1fb@y\x1e`, 2).error, 'count mismatch must fail');
  assert.equal(isPrintableEmail('a@x'), true);
  assert.equal(isPrintableEmail('a@x\x1e'), false);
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

// F1 seeded: git keeps \x1e/\x1f inside an ident e-mail; a crafted e-mail must not forge a passing record.
test('seeded repo: separator-smuggling and control-char e-mails fail closed (exit 2), nothing printed raw', (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'commit-identity-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  git(dir, ['init', '-q', '-b', 'main']);
  const base = commit(dir, 0, { author: OK, committer: OK });
  const crafted = [
    // the private-report repro shape: forged 2nd record whose "sha" is the personal address
    `${OK}\x1f${OK}\x1eseeded.hidden@example.com\x1f${OK}\x1f${OK}`,
    // forged 2nd record with a valid-looking sha and exactly 3 fields: only the rev-list count catches it
    `${OK}\x1f${OK}\x1e${'c'.repeat(40)}\x1f${OK}`,
    // a lone control character
    `seeded.hidden\x01@example.com`,
  ];
  let n = 1;
  for (const author of crafted) {
    const sha = commit(dir, n++, { author, committer: OK });
    const r = capture(['--repo', dir, '--range', `${sha}^!`]);
    assert.equal(r.code, 2, `${JSON.stringify(author)} → ${r.text}`);
    assert.match(r.text, /failing closed/);
    assert.ok(!r.text.includes('seeded') && !r.text.includes('hidden') && !r.text.includes('example'), r.text);
    assert.ok(!/[\x00-\x09\x0b-\x1f\x7f]/.test(r.text), 'no control characters in the output');
    // and the whole range including it is not green either
    assert.notEqual(capture(['--repo', dir, '--range', `${base}..${sha}`]).code, 0);
  }
});

// Nit (claude-security, PR #118): test data must not carry a real person's noreply address. Fixture: every
// <id>+<login> noreply literal in this file is a fictional example-* login or a GitHub [bot] account.
test('test data uses fictional noreply identities only', () => {
  const self = readFileSync(join(dirname(fileURLToPath(import.meta.url)), 'commit-identity.test.mjs'), 'utf8');
  const found = [...self.matchAll(/([0-9]{1,12})\+([A-Za-z0-9-]+(?:\[bot\])?)@users\.noreply\.github\.com/gi)];
  assert.ok(found.length > 0);
  for (const [, , login] of found) {
    assert.ok(/^example-/i.test(login) || login.endsWith('[bot]'), `non-fictional noreply login in test data: ${login}`);
  }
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
