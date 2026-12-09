#!/usr/bin/env node
// T-0059: every commit e-mail (author AND committer) must be a GitHub noreply address, so no personal address
// enters the public history. The only other address allowed is the committer `noreply@github.com` (GitHub's
// "web-flow" identity on web-UI merges / edits) — never as author.
//
//   node .github/scripts/commit-identity.mjs [--repo <dir>] --range <git range> [--allow-empty]
//
// <git range>: `A..B`, or `X^!` (the one commit X). Checked with `git log --no-mailmap` (raw headers, a .mailmap
// cannot hide an address). Offending addresses are printed REDACTED (CI logs of a public repo are public too).
// Exit: 0 all noreply · 1 at least one violation · 2 usage / git error / empty range without --allow-empty /
// output the parser cannot read with confidence (control characters, wrong field count, count mismatch) — fail closed.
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

/** An e-mail the checker can read with confidence: printable ASCII only (\x21-\x7e), non-empty. */
const PRINTABLE = /^[\x21-\x7e]+$/;
export function isPrintableEmail(email) {
  return typeof email === 'string' && PRINTABLE.test(email);
}

/**
 * Enough to recognise the address, never the address itself: first char of the local part and of the domain
 * (only if [A-Za-z0-9], else `*`), plus the TLD only when it is a short known-shape suffix (^\.[a-z]{2,10}$,
 * any case) — anything else after the last dot prints as `***` (T-0059 F2: no domain tail).
 */
export function redact(email) {
  const s = String(email ?? '');
  const ch = (c) => (c && /^[A-Za-z0-9]$/.test(c) ? c : '*');
  const at = s.lastIndexOf('@');
  if (at <= 0) return s.length ? `${ch(s[0])}***` : '<empty>';
  const local = s.slice(0, at);
  const domain = s.slice(at + 1);
  const dot = domain.lastIndexOf('.');
  const tail = dot > 0 ? domain.slice(dot) : '';
  const tld = tail === '' ? '' : /^\.[a-z]{2,10}$/i.test(tail) ? tail.toLowerCase() : '.***';
  return `${ch(local[0])}***@${domain ? ch(domain[0]) : ''}***${tld}`;
}

const RS = '\x1e';
const US = '\x1f';
export const LOG_FORMAT = `%H${US}%ae${US}%ce${RS}`;
const SHA = /^[0-9a-f]{40}$/;

/**
 * Parse `git log --format=LOG_FORMAT`. Fails closed (T-0059 F1): the separators are control characters and git
 * keeps them inside an ident e-mail, so a crafted e-mail could forge extra records/fields. Every record must have
 * exactly 3 fields, a 40-hex sha and printable-ASCII e-mails; with `expectedCount` the record count must match
 * `git rev-list --count`. Returns { commits } or { error } — the error text never contains parsed data.
 */
export function parseLog(text, expectedCount = null) {
  const records = text
    .split(RS)
    .map((r) => r.replace(/^\n+/, ''))
    .filter((r) => r.length > 0);
  const commits = [];
  for (let i = 0; i < records.length; i++) {
    const fields = records[i].split(US);
    if (fields.length !== 3) return { error: `record ${i + 1}: ${fields.length} field(s), expected 3` };
    const [sha, authorEmail, committerEmail] = fields;
    if (!SHA.test(sha)) return { error: `record ${i + 1}: not a 40-hex commit id` };
    for (const [field, email] of [['author', authorEmail], ['committer', committerEmail]]) {
      if (!isPrintableEmail(email)) {
        return { error: `commit ${sha.slice(0, 12)}: ${field} e-mail is empty or has a character outside printable ASCII` };
      }
    }
    commits.push({ sha, authorEmail, committerEmail });
  }
  if (expectedCount !== null && commits.length !== expectedCount) {
    return { error: `parsed ${commits.length} record(s) but the range holds ${expectedCount} commit(s)` };
  }
  return { commits };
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
  const count = spawnSync('git', ['-C', repo, 'rev-list', '--count', range, '--'], { cwd, encoding: 'utf8' });
  const expected = count.status === 0 && /^\d+\s*$/.test(count.stdout) ? Number(count.stdout.trim()) : null;
  if (expected === null) {
    err(`git rev-list --count failed for range ${range}: ${String(count.stderr ?? '').trim()}`);
    return 2;
  }
  const parsed = parseLog(git.stdout, expected);
  if (parsed.error) {
    err(`::error title=commit e-mail not checkable::${parsed.error} — failing closed (exit 2); see .github/CI.md "Commit identity"`);
    return 2;
  }
  const { commits } = parsed;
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
