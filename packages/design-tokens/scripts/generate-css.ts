// Writes dist/tokens.css from src/tokens.ts. Run: npm run build -w @datropix/design-tokens
import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { buildTokensCss } from '../src/css.ts';

const outputPath = resolve(dirname(fileURLToPath(import.meta.url)), '../dist/tokens.css');
mkdirSync(dirname(outputPath), { recursive: true });
writeFileSync(outputPath, buildTokensCss(), 'utf8');
console.log(`design-tokens: wrote ${outputPath}`);
