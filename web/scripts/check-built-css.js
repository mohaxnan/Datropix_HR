// Fails the build if the production CSS contains physical (left/right) properties.
// Guards the RTL-first rule end to end: source lint + this check on what actually ships.
import { readFileSync, readdirSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const assetsDir = resolve(dirname(fileURLToPath(import.meta.url)), '../dist/assets');
const PHYSICAL = /(?:^|[;{\s])(?:margin-left|margin-right|padding-left|padding-right|left|right|float|border-left[\w-]*|border-right[\w-]*|text-align:\s*(?:left|right))\s*:/g;

const cssFiles = readdirSync(assetsDir).filter((name) => name.endsWith('.css'));
if (cssFiles.length === 0) {
  console.error('check-built-css: no CSS found in dist/assets — run vite build first');
  process.exit(1);
}

let problems = 0;
for (const name of cssFiles) {
  const css = readFileSync(join(assetsDir, name), 'utf8');
  for (const match of css.matchAll(PHYSICAL)) {
    problems += 1;
    const start = Math.max(0, (match.index ?? 0) - 60);
    console.error(`check-built-css: ${name}: physical property near "…${css.slice(start, (match.index ?? 0) + 40)}…"`);
  }
}

if (problems > 0) {
  console.error(`check-built-css: ${problems} physical property use(s) — use logical properties (RTL-first).`);
  process.exit(1);
}
console.log(`check-built-css: ${cssFiles.length} file(s), no physical left/right properties`);
