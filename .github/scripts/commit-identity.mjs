#!/usr/bin/env node
// T-0059: every commit e-mail (author AND committer) must be a GitHub noreply address, so no personal address
// enters the public history. The only other address allowed is the committer `noreply@github.com` (GitHub's
// "web-flow" identity on web-UI merges / edits) — never as author.
//
//   node .github/scripts/commit-identity.mjs [--repo <dir>] --range <git range> [--allow-empty]
//
// <git range>: `A..B`, or `X^!` (the one commit X). Checked with `git log --no-mailmap` (raw headers, a .mailmap
// cannot hide an address). Offending addresses are printed REDACTED (CI logs of a public repo are public too).
// Exit: 0 all noreply · 1 at least one violation · 2 usage / git error / empty range without --allow-empty.
import { spawnSync } from 'node:child_process';
import { pathToFileURL } from 'node:url';

// <id>+<login>@users.noreply.github.com (current form) or <login>@users.noreply.github.com (old form).
// Login: letters, digits, single hyphens, not at the ends, max 39; bots end in [bot].
const NOREPLY = /^(?:[0-9]{1,12}\+)?[a-z0-9](?:[a-z0-9]|-(?=[a-z0-9])){0,38}(?:\[bot\])?@users\.noreply\.github\.com$/i;
export const WEB_FLOW_COMMITTER = 'noreply@github.com';

export function isNoreply(email) {
  return typeof email === 'string' && NOREPLY.test(email);
}

/** Problems for one commit: [{ field: 'author'|'committer', email }]. */
export function checkCommit({ authorEmail, committerEmail }) {
  const problems = [];
  if (!isNoreply(authorEmail)) problems.push({ field: 'author', email: authorEmail });
  const c = (committerEmail ?? '').toLowerCase();
  if (!isNoreply(committerEmail) && c !== WEB_FLOW_COMMITTER) problems.push({ field: 'committer', email: committerEmail });
  return problems;
}

/** Enough to recognise the address, never the address itself: first char of the local part and of the domain. */
export function redact(email) {
  const s = String(email ?? '');
  const at = s.lastIndexOf('@');
  if (at <= 0) return s.length ? `${s[0]}***` : '<empty>';
  const local = s.slice(0, at);
  const domain = s.slice(at + 1);
  const dot = domain.lastIndexOf('.');
  const tld = dot > 0 ? domain.slice(dot) : '';
  return `${local[0]}***@${domain ? domain[0] : ''}***${tld}`;
}

const RS = '\x1e';
const US = '\x1f';
export const LOG_FORMAT = `%H${US}%ae${US}%ce${RS}`;

export function parseLog(text) {
  return text
    .split(RS)
    .map((r) => r.replace(/^\n+/, ''))
    .filter((r) => r.length > 0)
    .map((r) => {
      const [sha, authorEmail, committerEmail] = r.split(US);
      return { sha, authorEmail, committerEmail };
    });
}

// A range is passed to git as ONE argv entry (no shell); still refuse option-looking or odd input.
const RANGE = /^[A-Za-z0-9._/^~-]+(?:\.\.[A-Za-z0-9._/^~-]+|\^!)?$/;

export function run(argv, { cwd = process.cwd(), out = console.log, err = console.error } = {}) {
  let repo = '.';
  let range = null;
  let allowEmpty = false;
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === '--repo') repo = argv[++i];
    else if (a === '--range') range = argv[++i];
    else if (a === '--allow-empty') allowEmpty = true;
    else { err(`usage: unknown argument ${a}`); return 2; }
  }
  if (!range || !RANGE.test(range) || range.startsWith('-')) {
    err(`usage: --range <A..B | X^!> required and must be a plain git range (got ${range ?? 'nothing'})`);
    return 2;
  }
  const git = spawnSync('git', ['-C', repo, 'log', '--no-mailmap', `--format=${LOG_FORMAT}`, range, '--'], {
    cwd, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024,
  });
  if (git.status !== 0) {
    err(`git log failed for range ${range}: ${git.stderr.trim()}`);
    return 2;
  }
  const commits = parseLog(git.stdout);
  if (commits.length === 0) {
    if (allowEmpty) { out(`commit-identity: range ${range} has no commits (allowed)`); return 0; }
    err(`commit-identity: range ${range} has no commits — refusing a vacuous pass`);
    return 2;
  }
  let bad = 0;
  for (const c of commits) {
    for (const p of checkCommit(c)) {
      bad++;
      out(`::error title=non-noreply commit e-mail::${c.sha.slice(0, 12)} ${p.field} e-mail ${redact(p.email)} is not a GitHub noreply address`);
    }
  }
  if (bad > 0) {
    out(`commit-identity: ${bad} non-noreply e-mail(s) in ${commits.length} commit(s) of ${range}. Fix: set git user.email to your <id>+<login>@users.noreply.github.com address, then rewrite these commits (amend / rebase) before merge; see .github/CI.md "Commit identity".`);
    return 1;
  }
  out(`commit-identity: ${commits.length} commit(s) of ${range}: every author and committer e-mail is a GitHub noreply address`);
  return 0;
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  process.exitCode = run(process.argv.slice(2));
}
