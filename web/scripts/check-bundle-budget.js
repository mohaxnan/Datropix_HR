// Build guard for the shipped JavaScript (raw, minified bytes). Fails the build when:
//  1. any JS chunk exceeds CHUNK_BUDGET_BYTES (Vite's own 500 kB warning threshold, so a warning can never ship);
//  2. the entry chunk (the app shell, `index-*.js`) exceeds ENTRY_BUDGET_BYTES;
//  3. the start-up JS (entry + every chunk index.html modulepreloads) exceeds START_UP_BUDGET_BYTES;
//  4. the page table (`pages-*.js`) exceeds PAGES_BUDGET_BYTES;
//  5. mock code (MSW) reached the production build.
// Budgets 2 + 3 = measured size + ~10 %, so a gain stays (T-0134, 2026-12-12: entry 161.0 kB, start-up 494.8 kB;
// re-set 2026-12-27, PR #785, after the top-bar menus left the start-up JS: entry 91.6 kB, start-up 447.9 kB;
// lowered 2027-01-02, after the page table got its own chunk: entry 53.1 kB, start-up 402.0 kB. That chunk, `pages-*.js`
// (46 kB), is fetched beside the session request, so it is not in these numbers and has a budget of its own (q1052-2).
// Its limit went from 51 to 45 kB when the settings pages got their own list, `settingsPages-*.js` (39.3 kB left).
// Remedy when it fails: lazy-load the page or the heavy dependency (web/README.md "Bundle budget").
import { readFileSync, readdirSync, statSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

export const CHUNK_BUDGET_BYTES = 500 * 1000;
export const ENTRY_BUDGET_BYTES = 60 * 1000;
export const START_UP_BUDGET_BYTES = 445 * 1000;
export const PAGES_BUDGET_BYTES = 45 * 1000;

/** Strings only MSW's browser runtime contains; the mock client is `vite --mode mock` only. */
const MOCK_MARKERS = ['mockServiceWorker', '[MSW]'];

const distDir = resolve(dirname(fileURLToPath(import.meta.url)), '../dist');
const assetsDir = join(distDir, 'assets');
const kB = (bytes) => `${(bytes / 1000).toFixed(1)} kB`;

const chunks = readdirSync(assetsDir)
  .filter((name) => name.endsWith('.js'))
  .map((name) => ({ name, bytes: statSync(join(assetsDir, name)).size }))
  .sort((a, b) => b.bytes - a.bytes);

if (chunks.length === 0) {
  console.error('check-bundle-budget: no JS found in dist/assets — run vite build first');
  process.exit(1);
}

const failures = [];
for (const chunk of chunks) {
  if (chunk.bytes > CHUNK_BUDGET_BYTES) failures.push(`${chunk.name} is ${kB(chunk.bytes)} > ${kB(CHUNK_BUDGET_BYTES)} chunk budget`);
  const code = readFileSync(join(assetsDir, chunk.name), 'utf8');
  const marker = MOCK_MARKERS.find((text) => code.includes(text));
  if (marker) failures.push(`${chunk.name} contains mock code ("${marker}") — MSW must never ship`);
}

// What a first visit downloads before anything renders: the entry <script> + its <link rel="modulepreload">s.
const html = readFileSync(join(distDir, 'index.html'), 'utf8');
const entryName = html.match(/<script[^>]+src="\/assets\/([^"]+\.js)"/)?.[1];
const preloadNames = [...html.matchAll(/<link rel="modulepreload"[^>]+href="\/assets\/([^"]+\.js)"/g)].map((m) => m[1]);
const entry = chunks.find((chunk) => chunk.name === entryName);
if (!entry) {
  console.error(`check-bundle-budget: entry script not found in dist/index.html (${entryName ?? 'none'})`);
  process.exit(1);
}
const startUpBytes = [entry.name, ...preloadNames]
  .map((name) => chunks.find((chunk) => chunk.name === name)?.bytes ?? 0)
  .reduce((sum, bytes) => sum + bytes, 0);
if (entry.bytes > ENTRY_BUDGET_BYTES) failures.push(`entry ${entry.name} is ${kB(entry.bytes)} > ${kB(ENTRY_BUDGET_BYTES)} entry budget`);
if (startUpBytes > START_UP_BUDGET_BYTES) {
  failures.push(`start-up JS is ${kB(startUpBytes)} > ${kB(START_UP_BUDGET_BYTES)} (files listed above)`);
}

// Without this file the table is back in the entry, or has another name that nobody checks.
const pages = chunks.filter((chunk) => /^pages-[\w-]+\.js$/.test(chunk.name));
if (pages.length !== 1) failures.push(`expected one pages-*.js (the page table of src/app/pages.tsx), found ${pages.length}`);
for (const { name, bytes } of pages) {
  if (bytes > PAGES_BUDGET_BYTES) failures.push(`page table ${name} is ${kB(bytes)} > ${kB(PAGES_BUDGET_BYTES)} page table budget`);
}

// What the start-up JS is made of, also (above all) when it fails; the build log's `start-up report:` lines break it down.
for (const name of [entry.name, ...preloadNames]) {
  console.log(`check-bundle-budget: start-up ${name} ${kB(chunks.find((chunk) => chunk.name === name)?.bytes ?? 0)}`);
}

if (failures.length > 0) {
  for (const failure of failures) console.error(`check-bundle-budget: ${failure}`);
  process.exit(1);
}
console.log(
  `check-bundle-budget: ${chunks.length} chunk(s), largest ${chunks[0].name} ${kB(chunks[0].bytes)} ≤ ${kB(CHUNK_BUDGET_BYTES)}; ` +
    `entry ${kB(entry.bytes)} ≤ ${kB(ENTRY_BUDGET_BYTES)}; start-up ${kB(startUpBytes)} ≤ ${kB(START_UP_BUDGET_BYTES)} ` +
    `(${preloadNames.length} preloaded); page table ${kB(pages[0].bytes)} ≤ ${kB(PAGES_BUDGET_BYTES)}; no mock code`,
);
