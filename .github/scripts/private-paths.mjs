// Public-repo guard (T-0037, hardened by T-0057 and T-0065; ADR-0015, ai-workspace/PRIVATE-REPO.md).
// Files that live ONLY in the private companion repo must never be tracked here. Two layers:
//   1. NAMES — every rule below is matched CASE-INSENSITIVELY against the repo-relative path (Windows and macOS
//      checkouts are case-insensitive, so `Conversations/` or `A.DOCX` is the same file to a human).
//   2. CONTENT — private-content.mjs: a tracked file whose content equals a private-repo file (hash list) fails,
//      whatever its name (closes "renamed copy").
// Do not weaken either layer; remove the file instead.
// CLI:
//   git ls-files -z | node .github/scripts/private-paths.mjs            the tree: names + content (cwd = repo root)
//   node .github/scripts/private-paths.mjs --history <rev range>         every path and blob ADDED in those commits
//                                                                       (a file added then deleted in a PR still lands
//                                                                       in history on a merge commit)
//   --hashes <file> overrides the hash list (tests). Exit 1 = hit, 2 = usage / unreadable list, 0 = clean.
// Tests: private-paths.test.mjs. Fixtures (path names only): fixtures/private-paths-bypass.txt (T-0037 m2),
// fixtures/private-paths-variants.txt (T-0057 + T-0065 review rounds). Probe details live in the private repo only.

import { spawnSync } from 'node:child_process';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { DEFAULT_LIST, contentHash, findPrivateContent, readList } from './private-content.mjs';

// Building blocks.
// `S` = any run (0..n) of non-alphanumeric characters inside a path segment: `ADR-0006`, `adr - 0006`, `ADR__6`,
//       `adr+0006`, `T--0017` are the same id to a human (claude-qa F1 on #74).
// `D` = any folder depth (0..n), so moving a file one folder up or down does not get it past the guard.
// `R` = scope of the document-family rules: every path EXCEPT the code roots. Private material is documents; the
//       code roots legitimately name the third-party system (connector crate) or a chat feature. Anything else —
//       ai-workspace/, docs/, a new top-level folder, a root file — is in scope (T-0065, residual gap 2).
const S = '[^a-z0-9/]*';
const D = '(?:[^/]*/)*';
const CODE_ROOTS = ['backend', 'web', 'packages', 'browser-runner', 'mobile', 'contracts', 'tests', 'infra', '\\.github'];
const R = `(?!(?:${CODE_ROOTS.join('|')})/)`;
// Public files whose path legitimately contains the third-party system name. Add an exact path here (with
// claude-security sign-off) instead of loosening the rule below.
const JISR_PUBLIC = ['ai-workspace/decisions/adr-0008_jisr-connector-product\\.md'];

/** [regex source, why] — compiled with the `i` flag. Keep each rule as narrow as its private file family. */
export const RULES = [
  // any folder or file whose name CONTAINS conversation(s), anywhere outside the code roots
  [`^${R}${D}[^/]*conversations?`, 'Owner conversations'],
  // any path outside the code roots that names the third-party HR system (knowledge, specs, notebooks, analysis, ...)
  [`^${R}(?!(?:${JISR_PUBLIC.join('|')})$).*jisr`, 'third-party HR system material (see JISR_PUBLIC for exceptions)'],
  // Windows strips a trailing space/dot from a path segment, so `conversations /x` lands in `conversations/` on checkout
  [`^${R}(?:.*/)?[^/]*[ .](/|$)`, 'path segment ends in a space or dot (Windows aliasing)'],
  // Office / rich-text / PDF / mail files never belong in the public tree (Owner material arrives in these forms)
  ['\\.(docx?|docm|dotx?|dotm|xlsx?|xlsm|xlsb|xltx?|xltm|pptx?|pptm|potx?|potm|ppsx?|ppsm|odt|ods|odp|odg|rtf|pages|numbers|key|pdf|eml|msg|mbox|pst|ost)$',
    'Office / PDF / mail document'],
  // archives and compressed files could carry any private file past the name rules
  ['\\.(zip|7z|rar|tar|tgz|tbz2?|txz|gz|bz2|xz|zst|zstd|lz|lz4|lzma|lzo|cab|z|arj|iso|dmg)$', 'archive / compressed file'],
  // non-ASCII (look-alike letters, zero-width characters) in a document path defeats every name rule.
  // Trade-off: this also refuses an Arabic FILE NAME outside the code roots (Arabic content inside files is fine).
  [`^${R}.*[^\\x20-\\x7e]`, 'non-ASCII or control character in a document path'],
  // ids: any separators (or none), any number of leading zeros, any prefix — ADR-0006, adr_6, ADR006, adr - 0006 ...
  [`^${R}${D}[^/]*adr${S}0*(6|9|12)([^0-9]|$)`, 'private ADRs 0006 / 0009 / 0012'],
  // task cards in any `tasks/` folder outside the code roots, at any depth, with a prefix (`card-T-0003`,
  // `copy of T-0023`): the `t` must start a word, so `test-3` / `part-17` are not ids. Not outside `tasks/`:
  // public daily reports legitimately carry these ids in their names (e.g. `..._t0001-t0003-blocked.md`).
  [`^${R}${D}tasks/${D}[^/]*?(?<![a-z0-9])t${S}0*(3|17|23)([^0-9]|$)`, 'private task cards T-0003 / T-0017 / T-0023'],
  // reports: both word orders, any date/time prefix, any suffix (-v2, -final, ...)
  [`^${R}${D}[^/]*(blueprint${S}(review|recheck|summary)|(review|recheck|summary)${S}blueprint)`,
    'blueprint review / recheck / summary'],
  [`^${R}${D}[^/]*(t${S}0*9${S}(security${S}review|review${S}security)|(security${S}review|review${S}security)[^/]*t${S}0*9([^0-9]|$))`,
    'T-0009 security report (open findings)'],
];

export const PATTERNS = RULES.map(([source]) => new RegExp(source, 'i'));

/** Returns [{ path, why }] for every path matched by at least one name rule. */
export function findPrivate(paths) {
  const hits = [];
  for (const path of paths) {
    const i = PATTERNS.findIndex((re) => re.test(path));
    if (i !== -1) hits.push({ path, why: RULES[i][1] });
  }
  return hits;
}

/**
 * Every (path, new blob) ADDED or CHANGED by the commits of `range` (merge commits included, against each parent).
 * Returns { paths: Set, blobs: Map<sha, path> }; symlinks and submodules give a path but no blob.
 */
export function historyEntries(range, cwd = '.') {
  const log = spawnSync('git', ['log', '-z', '-m', '--format=', '--raw', '--no-renames', '--no-abbrev', range],
    { cwd, maxBuffer: 1 << 28 });
  if (log.status !== 0) throw new Error(`git log ${range} failed: ${log.stderr}`);
  const parts = log.stdout.toString('utf8').split('\0');
  const paths = new Set();
  const blobs = new Map();
  for (let k = 0; k + 1 < parts.length; k += 2) {
    const meta = parts[k].replace(/^\n+/, '');
    const m = /^:(\d{6}) (\d{6}) [0-9a-f]+ ([0-9a-f]+) ([A-Z])\d*$/.exec(meta);
    if (!m) throw new Error(`unexpected git log --raw record: ${JSON.stringify(meta)}`);
    const [, , newMode, newSha, status] = m;
    if (status === 'D') continue;
    paths.add(parts[k + 1]);
    if (newMode.startsWith('100')) blobs.set(newSha, parts[k + 1]);
  }
  return { paths, blobs };
}

/** Content of each blob via one `git cat-file --batch` call. Returns Map<sha, Buffer>. */
function readBlobs(shas, cwd = '.') {
  const out = new Map();
  if (shas.length === 0) return out;
  const r = spawnSync('git', ['cat-file', '--batch'], { cwd, input: shas.join('\n') + '\n', maxBuffer: 1 << 30 });
  if (r.status !== 0) throw new Error(`git cat-file failed: ${r.stderr}`);
  const buf = r.stdout;
  let at = 0;
  for (const sha of shas) {
    const nl = buf.indexOf(0x0a, at);
    const header = buf.subarray(at, nl).toString('utf8');
    const m = /^([0-9a-f]+) blob (\d+)$/.exec(header);
    if (!m || m[1] !== sha) throw new Error(`git cat-file: unexpected header ${JSON.stringify(header)}`);
    const size = Number(m[2]);
    out.set(sha, buf.subarray(nl + 1, nl + 1 + size));
    at = nl + 1 + size + 1;
  }
  return out;
}

/** Name + content hits for every path/blob added in `range`. */
export function findPrivateInHistory(range, list, cwd = '.') {
  const { paths, blobs } = historyEntries(range, cwd);
  const hits = findPrivate([...paths]);
  const content = readBlobs([...blobs.keys()], cwd);
  for (const [sha, buf] of content) {
    const h = contentHash(buf);
    if (h && list.has(h)) hits.push({ path: blobs.get(sha), why: 'content equals a file of the private repo (private-content.sha256)' });
  }
  return { hits, paths: paths.size, blobs: blobs.size };
}

function report(hits, okLine) {
  if (hits.length > 0) {
    console.log('::error title=Private file in public repo::these paths belong in Datropix_HR-private (ai-workspace/PRIVATE-REPO.md):');
    // JSON-quote each path so odd names (newlines, control characters) cannot forge log lines.
    for (const { path, why } of hits) console.log(`${JSON.stringify(path)}  (${why})`);
    process.exit(1);
  }
  console.log(okLine);
}

async function main(argv) {
  const hashesAt = argv.indexOf('--hashes');
  let list;
  try {
    list = readList(hashesAt === -1 ? DEFAULT_LIST : argv[hashesAt + 1]);
  } catch (e) {
    console.error(`::error::cannot read the private-content hash list: ${e.message}`);
    process.exit(2);
  }
  const histAt = argv.indexOf('--history');
  if (histAt !== -1) {
    const range = argv[histAt + 1];
    if (!range || range.startsWith('-')) {
      console.error('::error::--history needs a revision range (e.g. HEAD^1..HEAD^2)');
      process.exit(2);
    }
    const { hits, paths, blobs } = findPrivateInHistory(range, list);
    report(hits, `OK: no private path or content added in ${range} (${paths} paths, ${blobs} blobs, ${RULES.length} name rules, ${list.size} hashes)`);
    return;
  }
  const chunks = [];
  for await (const chunk of process.stdin) chunks.push(chunk);
  const paths = Buffer.concat(chunks).toString('utf8').split('\0').filter((p) => p.length > 0);
  if (paths.length === 0) {
    console.error('::error::no paths on stdin (expected `git ls-files -z | node private-paths.mjs`)');
    process.exit(2);
  }
  const hits = [...findPrivate(paths), ...findPrivateContent('.', paths, list)];
  report(hits, `OK: no private path tracked (${paths.length} files checked, ${RULES.length} case-insensitive name rules, ${list.size} content hashes)`);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  await main(process.argv.slice(2));
}
