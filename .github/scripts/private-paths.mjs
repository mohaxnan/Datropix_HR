// Public-repo guard (T-0037, hardened by T-0057; ADR-0015, ai-workspace/PRIVATE-REPO.md).
// Files that live ONLY in the private companion repo must never be tracked here. Every pattern is matched
// CASE-INSENSITIVELY against the repo-relative path (Windows and macOS checkouts are case-insensitive, so
// `Conversations/` or `A.DOCX` is the same file to a human). Do not weaken this list; remove the file instead.
// CLI: `git ls-files -z | node .github/scripts/private-paths.mjs` → exit 1 and the list of hits, else exit 0.
// Tests: .github/scripts/private-paths.test.mjs. Fixtures (path names only): fixtures/private-paths-bypass.txt
// (claude-qa T-0037 review m2) and fixtures/private-paths-variants.txt (T-0057 review round: depth, separators,
// word order, file types, Windows aliasing). Probe details live in the private repo only.

import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

// Building blocks. `S` = optional word separator (- _ . space or none); `D` = "any folder depth (0..n) under here";
// `B` = the id/word ends here (no further digit/letter). Rules match at ANY depth under their area, so moving a
// file one folder up or down does not get it past the guard.
const S = '[-_. ]?';
const D = '(?:[^/]*/)*';
// Public ai-workspace files whose name legitimately contains the third-party system name. Add an exact path here
// (with claude-security sign-off) instead of loosening the rule below.
const JISR_PUBLIC = ['decisions/adr-0008_jisr-connector-product\\.md'];

/** [regex source, why] — compiled with the `i` flag. Keep each rule as narrow as its private file family. */
export const RULES = [
  // any folder or file whose name CONTAINS conversation(s), anywhere under ai-workspace (prefix/suffix included)
  [`^ai-workspace/${D}[^/]*conversations?`, 'Owner conversations'],
  // any path under ai-workspace that names the third-party HR system (knowledge, specs, notebooks, analysis, ...)
  [`^ai-workspace/(?!(?:${JISR_PUBLIC.join('|')})$).*jisr`, 'third-party HR system material (see JISR_PUBLIC for exceptions)'],
  // Windows strips a trailing space/dot from a path segment, so `conversations /x` lands in `conversations/` on checkout
  ['^ai-workspace/(?:.*/)?[^/]*[ .](/|$)', 'path segment ends in a space or dot (Windows aliasing)'],
  // Office / rich-text / PDF / mail files never belong in the public tree (Owner material arrives in these forms)
  ['\\.(docx?|docm|dotx?|dotm|xlsx?|xlsm|xlsb|xltx?|xltm|pptx?|pptm|potx?|potm|ppsx?|ppsm|odt|ods|odp|odg|rtf|pages|numbers|key|pdf|eml|msg|mbox|pst|ost)$',
    'Office / PDF / mail document'],
  // archives and compressed files could carry any private file past the name rules
  ['\\.(zip|7z|rar|tar|tgz|tbz2?|txz|gz|bz2|xz|zst|zstd|lz|lz4|lzma|lzo|cab|z|arj|iso|dmg)$', 'archive / compressed file'],
  // non-ASCII (look-alike letters, zero-width characters) in a workspace path defeats every name rule.
  // Trade-off: this also refuses an Arabic FILE NAME under ai-workspace/ (Arabic content inside files is fine).
  ['^ai-workspace/.*[^\\x20-\\x7e]', 'non-ASCII or control character in an ai-workspace path'],
  // ids: any separator (or none) and any number of leading zeros — ADR-0006, adr_6, ADR006, ADR 0006 ...
  [`^ai-workspace/decisions/${D}[^/]*adr${S}0*(6|9|12)([^0-9]|$)`, 'private ADRs 0006 / 0009 / 0012'],
  // task cards directly under tasks/, in a column, or deeper
  [`^ai-workspace/tasks/${D}t${S}0*(3|17|23)([^0-9]|$)`, 'private task cards T-0003 / T-0017 / T-0023'],
  // reports (any sub-folder): both word orders, any date/time prefix, any suffix (-v2, -final, ...)
  [`^ai-workspace/reports/${D}[^/]*(blueprint${S}(review|recheck|summary)|(review|recheck|summary)${S}blueprint)`,
    'blueprint review / recheck / summary'],
  [`^ai-workspace/reports/${D}[^/]*(t${S}0*9${S}security${S}review|security${S}review[^/]*t${S}0*9([^0-9]|$))`,
    'T-0009 security report (open findings)'],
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
