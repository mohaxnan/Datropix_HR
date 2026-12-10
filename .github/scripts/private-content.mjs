// Content half of the public-repo guard (T-0065, closes the "renamed copy" gap of T-0057).
// The name rules in private-paths.mjs are a block-list: a private file copied under an unrelated name passes them.
// This module compares CONTENT: `private-content.sha256` (next to this file) lists the sha256 of every file of the
// private companion repo (ai-workspace/PRIVATE-REPO.md). A tracked public file whose normalised content has one of
// those hashes is a private file, whatever its name.
//
// What leaks: only opaque hashes (and their count). Files shorter than MIN_BYTES after normalisation are NOT listed,
// because a short text could be confirmed by guessing it. Catches exact copies (modulo line endings, a UTF-8 BOM,
// trailing whitespace and trailing blank lines); an edited copy is not caught — that is the documented limit.
//
// Regenerate (whenever the private repo gains or changes files; run from the public checkout, never commit the
// private files themselves):
//   node .github/scripts/private-content.mjs --generate <private repo dir> --public . --out .github/scripts/private-content.sha256
// `--public` drops hashes that equal any blob in the public repo's history (HEAD): such content is already public
// (e.g. pre-split copies of public files kept in the private repo) and prints how many were dropped.

import { createHash } from 'node:crypto';
import { lstatSync, readFileSync, writeFileSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

export const MIN_BYTES = 200;
export const DEFAULT_LIST = join(dirname(fileURLToPath(import.meta.url)), 'private-content.sha256');

/** Normalise what an editor or git (autocrlf) changes without anyone meaning to; binary (NUL byte) stays raw. */
export function normalise(buf) {
  if (buf.includes(0)) return buf;
  let s = buf.toString('utf8');
  if (s.charCodeAt(0) === 0xfeff) s = s.slice(1);
  s = s.replace(/\r\n?/g, '\n').split('\n').map((l) => l.replace(/[ \t]+$/, '')).join('\n').replace(/\n+$/, '');
  return Buffer.from(s, 'utf8');
}

/** sha256 hex of the normalised content, or null when it is too short to list safely. */
export function contentHash(buf) {
  const n = normalise(buf);
  if (n.length < MIN_BYTES) return null;
  return createHash('sha256').update(n).digest('hex');
}

/** Reads a hash list: `#` comments, one 64-hex hash per line. Throws on anything else (fail closed). */
export function readList(file) {
  const set = new Set();
  const lines = readFileSync(file, 'utf8').split('\n').map((l) => l.replace(/\r$/, ''));
  lines.forEach((l, i) => {
    if (l === '' || l.startsWith('#')) return;
    if (!/^[0-9a-f]{64}$/.test(l)) throw new Error(`${file}:${i + 1}: not a sha256 hex line`);
    set.add(l);
  });
  if (set.size === 0) throw new Error(`${file}: no hashes (an empty list would pass everything)`);
  return set;
}

/** Hashes of regular files only (symlinks, submodules and missing paths are skipped: they carry no content here). */
export function hashFiles(root, paths) {
  const out = [];
  for (const path of paths) {
    const full = join(root, path);
    let st;
    try { st = lstatSync(full); } catch { continue; }
    if (!st.isFile()) continue;
    const h = contentHash(readFileSync(full));
    if (h) out.push({ path, hash: h });
  }
  return out;
}

/** [{ path, why }] for every path whose content is on the list. */
export function findPrivateContent(root, paths, list) {
  return hashFiles(root, paths).filter(({ hash }) => list.has(hash))
    .map(({ path }) => ({ path, why: 'content equals a file of the private repo (private-content.sha256)' }));
}

function gitLsFiles(dir) {
  const r = spawnSync('git', ['-C', dir, 'ls-files', '-z'], { encoding: 'utf8', maxBuffer: 1 << 26 });
  if (r.status !== 0) throw new Error(`git ls-files failed in ${dir}: ${r.stderr}`);
  return r.stdout.split('\0').filter(Boolean);
}

/** Content hashes of every blob reachable from HEAD in `dir` (the public history: already public by definition). */
export function historyHashes(dir) {
  const git = (args, input) => {
    const r = spawnSync('git', ['-C', dir, ...args], { input, maxBuffer: 1 << 30 });
    if (r.status !== 0) throw new Error(`git ${args[0]} failed in ${dir}: ${r.stderr}`);
    return r.stdout;
  };
  const objects = git(['rev-list', '--objects', '--no-object-names', 'HEAD']).toString('utf8').trim().split('\n');
  const typed = git(['cat-file', '--batch-check=%(objectname) %(objecttype)'], objects.join('\n') + '\n')
    .toString('utf8').trim().split('\n');
  const blobs = typed.filter((l) => l.endsWith(' blob')).map((l) => l.split(' ')[0]);
  const buf = git(['cat-file', '--batch'], blobs.join('\n') + '\n');
  const out = new Set();
  let at = 0;
  for (let k = 0; k < blobs.length; k++) {
    const nl = buf.indexOf(0x0a, at);
    const size = Number(buf.subarray(at, nl).toString('utf8').split(' ')[2]);
    const h = contentHash(buf.subarray(nl + 1, nl + 1 + size));
    if (h) out.add(h);
    at = nl + 1 + size + 1;
  }
  return out;
}

/** Builds the list text. Returns { text, listed, dropped, short }. */
export function generate(privateDir, publicDir) {
  const priv = hashFiles(privateDir, gitLsFiles(privateDir));
  const pub = publicDir ? historyHashes(publicDir) : new Set();
  const all = [...new Set(priv.map((x) => x.hash))];
  const kept = all.filter((h) => !pub.has(h)).sort();
  const text = [
    '# sha256 of the normalised content of each private-repo file (T-0065). Opaque: no names, no content.',
    `# Generated by private-content.mjs --generate; files under ${MIN_BYTES} bytes and content already in public history are left out.`,
    ...kept, '',
  ].join('\n');
  return { text, listed: kept.length, dropped: all.length - kept.length, short: gitLsFiles(privateDir).length - priv.length };
}

function main(argv) {
  const i = argv.indexOf('--generate');
  if (i === -1 || !argv[i + 1]) {
    console.error('usage: private-content.mjs --generate <private repo dir> [--public <dir>] [--out <file>]');
    process.exit(2);
  }
  const pubAt = argv.indexOf('--public');
  const outAt = argv.indexOf('--out');
  const res = generate(resolve(argv[i + 1]), pubAt === -1 ? null : resolve(argv[pubAt + 1]));
  if (outAt === -1) process.stdout.write(res.text);
  else writeFileSync(argv[outAt + 1], res.text);
  console.error(`listed ${res.listed} hashes; dropped ${res.dropped} (content already in public history); skipped ${res.short} (non-regular or under ${MIN_BYTES} bytes)`);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) main(process.argv.slice(2));
