// Touched-areas report (T-0028, ADR-0014).
// Maps every path a pull request changes to its area owner and second reviewer, using the table in
// ai-workspace/team/OWNERSHIP.md: one glob per row, `**` = any depth, `*` = one path segment,
// the LAST matching row wins. A changed path that matches no row is an error (exit code 1).
//
// CLI: node touched-areas.mjs --ownership <OWNERSHIP.md> --paths <NUL-separated list> --out <report.md>
// No dependencies: Node built-ins only.

import { readFileSync, writeFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';

export const REPORT_MARKER = '<!-- touched-areas-report -->';
const HEADER = /^\|\s*Path pattern\s*\|\s*Owner\s*\|\s*Second reviewer\s*\|\s*$/i;
const SEPARATOR = /^\|[\s:|-]+\|\s*$/;
const AGENT_ID = /^[a-z0-9][a-z0-9-]*$/;
const NO_REVIEWER = new Set(['—', '-', '']);
const MAX_ROWS_IN_REPORT = 300;

// Converts one OWNERSHIP glob into an anchored regular expression over a repo-relative path.
export function globToRegExp(glob) {
  let source = '';
  let i = 0;
  while (i < glob.length) {
    if (glob.startsWith('**/', i)) {
      source += '(?:.*/)?';
      i += 3;
    } else if (glob.startsWith('**', i)) {
      source += '.*';
      i += 2;
    } else if (glob[i] === '*') {
      source += '[^/]*';
      i += 1;
    } else if (glob[i] === '?') {
      source += '[^/]';
      i += 1;
    } else {
      source += glob[i].replace(/[.+^${}()|[\]\\]/g, '\\$&');
      i += 1;
    }
  }
  return new RegExp(`^${source}$`, 's');
}

// Reads the ownership table. Throws on a missing table or a malformed row: a broken table must
// fail the job, never produce a silently empty report.
export function parseOwnership(markdown) {
  const lines = markdown.split(/\r?\n/);
  const start = lines.findIndex((line) => HEADER.test(line.trim()));
  if (start === -1) {
    throw new Error('OWNERSHIP table header "| Path pattern | Owner | Second reviewer |" not found');
  }
  if (!SEPARATOR.test((lines[start + 1] ?? '').trim())) {
    throw new Error(`line ${start + 2}: expected the table separator row`);
  }
  const rows = [];
  for (let n = start + 2; n < lines.length; n += 1) {
    const line = lines[n].trim();
    if (!line.startsWith('|')) break;
    const cells = line.replace(/^\|/, '').replace(/\|$/, '').split('|').map((cell) => cell.trim());
    if (cells.length !== 3) {
      throw new Error(`line ${n + 1}: expected 3 cells, found ${cells.length}`);
    }
    const [rawPattern, owner, rawReviewer] = cells;
    const pattern = rawPattern.replace(/^`(.*)`$/, '$1');
    if (pattern === '' || /\s/.test(pattern)) {
      throw new Error(`line ${n + 1}: invalid path pattern "${rawPattern}"`);
    }
    if (!AGENT_ID.test(owner)) {
      throw new Error(`line ${n + 1}: owner "${owner}" is not an agent id`);
    }
    const secondReviewer = NO_REVIEWER.has(rawReviewer) ? null : rawReviewer;
    if (secondReviewer !== null && !AGENT_ID.test(secondReviewer)) {
      throw new Error(`line ${n + 1}: second reviewer "${rawReviewer}" is not an agent id or "—"`);
    }
    rows.push({ pattern, owner, secondReviewer, regex: globToRegExp(pattern) });
  }
  if (rows.length === 0) {
    throw new Error('OWNERSHIP table has no rows');
  }
  return rows;
}

// Last matching row wins (like CODEOWNERS). Returns null when no row matches.
export function findOwner(rows, path) {
  for (let i = rows.length - 1; i >= 0; i -= 1) {
    if (rows[i].regex.test(path)) return rows[i];
  }
  return null;
}

export function buildReport(rows, paths) {
  const unique = [...new Set(paths)].sort();
  const byOwner = new Map();
  const unowned = [];
  for (const path of unique) {
    const row = findOwner(rows, path);
    if (row === null) {
      unowned.push(path);
      continue;
    }
    if (!byOwner.has(row.owner)) byOwner.set(row.owner, []);
    byOwner.get(row.owner).push({ path, pattern: row.pattern, secondReviewer: row.secondReviewer });
  }
  const groups = [...byOwner.entries()]
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([owner, entries]) => ({ owner, entries }));
  return { total: unique.length, groups, unowned };
}

// Paths come from the pull request, so they are untrusted: keep them inside a code span and
// replace anything that could break out of it or the table (backtick, pipe, control characters).
export function safeCode(text) {
  return `\`${text.replace(/[`|\u0000-\u001f\u007f]/g, '?')}\``;
}

export function renderMarkdown(report) {
  const out = [REPORT_MARKER, '## Touched areas (ADR-0014)', ''];
  if (report.total === 0) {
    out.push('No changed paths.');
    return `${out.join('\n')}\n`;
  }
  out.push(
    `${report.total} changed path(s) in ${report.groups.length} area owner(s). Each owner below signs off ` +
      '("my area and its invariants are intact"). If the owner wrote the PR or is not active yet, the second ' +
      'reviewer signs off instead (ai-workspace/team/OWNERSHIP.md).',
    '',
  );
  let budget = MAX_ROWS_IN_REPORT;
  if (report.unowned.length > 0) {
    out.push(`### ❌ No owner — ${report.unowned.length} path(s) (add a row to OWNERSHIP.md)`, '');
    for (const path of report.unowned.slice(0, budget)) out.push(`- ${safeCode(path)}`);
    budget -= Math.min(budget, report.unowned.length);
    out.push('');
  }
  for (const group of report.groups) {
    const reviewers = [...new Set(group.entries.map((entry) => entry.secondReviewer ?? '—'))].join(', ');
    out.push(`### ${group.owner} — ${group.entries.length} path(s) · second reviewer: ${reviewers}`, '');
    out.push('| Path | Matched pattern | Second reviewer |', '|------|-----------------|-----------------|');
    const shown = group.entries.slice(0, budget);
    for (const entry of shown) {
      out.push(`| ${safeCode(entry.path)} | ${safeCode(entry.pattern)} | ${entry.secondReviewer ?? '—'} |`);
    }
    budget -= shown.length;
    if (shown.length < group.entries.length) {
      out.push(`| … ${group.entries.length - shown.length} more (see the job log) | | |`);
    }
    out.push('');
  }
  return `${out.join('\n')}\n`;
}

function parseArgs(argv) {
  const args = {};
  for (let i = 0; i < argv.length; i += 2) {
    const key = argv[i];
    const value = argv[i + 1];
    if (!['--ownership', '--paths', '--out'].includes(key) || value === undefined) {
      throw new Error(`usage: touched-areas.mjs --ownership <file> --paths <NUL-separated file> --out <file>`);
    }
    args[key.slice(2)] = value;
  }
  for (const key of ['ownership', 'paths', 'out']) {
    if (!args[key]) throw new Error(`missing --${key}`);
  }
  return args;
}

export function main(argv) {
  const args = parseArgs(argv);
  const rows = parseOwnership(readFileSync(args.ownership, 'utf8'));
  const paths = readFileSync(args.paths, 'utf8').split('\0').filter((path) => path !== '');
  const report = buildReport(rows, paths);
  const markdown = renderMarkdown(report);
  writeFileSync(args.out, markdown);
  process.stdout.write(markdown);
  for (const group of report.groups) {
    for (const entry of group.entries) {
      console.log(`${JSON.stringify(entry.path)} -> ${group.owner} (second: ${entry.secondReviewer ?? '—'})`);
    }
  }
  if (report.unowned.length > 0) {
    for (const path of report.unowned) {
      console.error(`::error title=Path has no owner::${JSON.stringify(path)} matches no row in OWNERSHIP.md`);
    }
    return 1;
  }
  return 0;
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  try {
    process.exitCode = main(process.argv.slice(2));
  } catch (error) {
    console.error(`::error title=touched-areas::${error.message}`);
    process.exitCode = 2;
  }
}
