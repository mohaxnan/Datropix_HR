// Fails the build if any JavaScript chunk exceeds the budget (raw, minified bytes).
// Budget = Vite's own 500 kB warning threshold, so a warning can never ship silently.
// Remedy when it fails: lazy-load the page or the heavy dependency (see web/README.md).
import { readdirSync, statSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

export const CHUNK_BUDGET_BYTES = 500 * 1000;

const assetsDir = resolve(dirname(fileURLToPath(import.meta.url)), '../dist/assets');
const chunks = readdirSync(assetsDir)
  .filter((name) => name.endsWith('.js'))
  .map((name) => ({ name, bytes: statSync(join(assetsDir, name)).size }))
  .sort((a, b) => b.bytes - a.bytes);

if (chunks.length === 0) {
  console.error('check-bundle-budget: no JS found in dist/assets — run vite build first');
  process.exit(1);
}

const overBudget = chunks.filter((chunk) => chunk.bytes > CHUNK_BUDGET_BYTES);
const largest = chunks[0];
if (overBudget.length > 0) {
  for (const chunk of overBudget) {
    console.error(`check-bundle-budget: ${chunk.name} is ${(chunk.bytes / 1000).toFixed(1)} kB > 500 kB budget`);
  }
  process.exit(1);
}
console.log(
  `check-bundle-budget: ${chunks.length} chunk(s), largest ${largest.name} ${(largest.bytes / 1000).toFixed(1)} kB ≤ 500 kB`,
);
