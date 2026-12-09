// Public-repo guard (T-0037, hardened by T-0057; ADR-0015, ai-workspace/PRIVATE-REPO.md).
// Files that live ONLY in the private companion repo must never be tracked here. Every pattern is matched
// CASE-INSENSITIVELY against the repo-relative path (Windows and macOS checkouts are case-insensitive, so
// `Conversations/` or `A.DOCX` is the same file to a human). Do not weaken this list; remove the file instead.
// CLI: `git ls-files -z | node .github/scripts/private-paths.mjs` → exit 1 and the list of hits, else exit 0.
// Tests: .github/scripts/private-paths.test.mjs (every bypass candidate from claude-qa's T-0037 review m2 is a fixture).

import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

/** [regex source, why] — compiled with the `i` flag. Keep each rule as narrow as its private file family. */
export const RULES = [
  ['^ai-workspace/conversations/', 'Owner conversations'],
  // knowledge/jisr/** plus any sibling file or folder named jisr* (jisr.md, jisr-notes/, Jisr/...)
  ['^ai-workspace/knowledge/jisr', 'third-party HR system knowledge base'],
  // Office documents never belong in the public tree (Owner interviews arrived as .docx)
  ['\\.(docx?|xlsx?|pptx?|odt|rtf)$', 'Office / rich-text document'],
  // archives could carry any private file past the name rules
  ['\\.(zip|7z|rar|tar|tgz|gz|bz2|xz)$', 'archive'],
  // non-ASCII (look-alike letters, zero-width characters) in a workspace path defeats every name rule
  ['^ai-workspace/.*[^\\x20-\\x7e]', 'non-ASCII or control character in an ai-workspace path'],
  ['^ai-workspace/decisions/adr-00(06|09|12)([^0-9]|$)', 'private ADRs 0006 / 0009 / 0012'],
  ['^ai-workspace/specs/connector-jisr([^a-z0-9]|$)', 'detailed connector spec (any extension, any case)'],
  // task cards T-0003 / T-0017 / T-0023 in any column, any separator after the id (_ - . or end)
  ['^ai-workspace/tasks/[^/]+/t-00(03|17|23)([^0-9]|$)', 'private task cards'],
  ['^ai-workspace/team/notebooks/claude-jisr([^a-z0-9]|$)', 'private notebook'],
  ['^ai-workspace/reports/analysis/[^/]*jisr-map', 'analysis: system map summary'],
  ['^ai-workspace/reports/analysis/[^/]*blueprint-summary', 'analysis: blueprint summary'],
  // any date/time prefix (PROTOCOL §10 names are YYYY-MM-DD_HHMM_…), any suffix (-v2, -final, …)
  ['^ai-workspace/reports/reviews/[^/]*blueprint-(review|recheck)', 'blueprint review / recheck'],
  ['^ai-workspace/reports/security/[^/]*t-0009[_-]security-review', 'T-0009 security report (open findings)'],
];

export const PATTERNS = RULES.map(([source]) => new RegExp(source, 'i'));

/** Returns [{ path, why }] for every path matched by at least one rule. */
export function findPrivate(paths) {
  const hits = [];
  for (const path of paths) {
    const i = PATTERNS.findIndex((re) => re.test(path));
    if (i !== -1) hits.push({ path, why: RULES[i][1] });
  }
  return hits;
}

async function main() {
  const chunks = [];
  for await (const chunk of process.stdin) chunks.push(chunk);
  const paths = Buffer.concat(chunks).toString('utf8').split('\0').filter((p) => p.length > 0);
  if (paths.length === 0) {
    console.error('::error::no paths on stdin (expected `git ls-files -z | node private-paths.mjs`)');
    process.exit(2);
  }
  const hits = findPrivate(paths);
  if (hits.length > 0) {
    console.log('::error title=Private file in public repo::these paths belong in Datropix_HR-private (ai-workspace/PRIVATE-REPO.md):');
    // JSON-quote each path so odd names (newlines, control characters) cannot forge log lines.
    for (const { path, why } of hits) console.log(`${JSON.stringify(path)}  (${why})`);
    process.exit(1);
  }
  console.log(`OK: no private path tracked (${paths.length} files checked, ${RULES.length} case-insensitive rules)`);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  await main();
}
