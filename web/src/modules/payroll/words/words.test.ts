import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { dirname, join, relative, resolve } from 'node:path';
import { payrollResources } from '@datropix/i18n/payroll';
import { describe, expect, it } from 'vitest';
import { TABLE_PATHS, WORD_PARTS, type WordPart, type Words, partOf, wordsOf } from './table';

// A page loads only the parts of the payroll words that it imports. This test walks the imports of every page and dialog
// that is loaded on its own, and finds words of a part that does not come with it: the reader would see a raw key.

const SRC = resolve(import.meta.dirname, '../../..');
const files = new Map(
  readdirSync(SRC, { recursive: true, encoding: 'utf8' })
    .filter((name) => /\.tsx?$/.test(name) && !/\.test\.tsx?$|\.d\.ts$|^mocks[\\/]|^test[\\/]/.test(name))
    .map((name) => [join(SRC, name), readFileSync(join(SRC, name), 'utf8')] as const),
);
const HOOK = join(SRC, 'modules/payroll/usePayrollTranslation.ts');
const show = (file: string) => relative(SRC, file).replaceAll('\\', '/');

function fileOf(from: string, path: string): string[] {
  const at = path.startsWith('@/') ? join(SRC, path.slice(2)) : path.startsWith('.') ? resolve(dirname(from), path) : null;
  const found = at ? ['', '.ts', '.tsx', '/index.ts', '/index.tsx'].map((end) => at + end).find((file) => files.has(file)) : undefined;
  return found ? [found] : [];
}
const importsOf = new Map(
  [...files].map(([file, code]) => [
    file,
    [...code.matchAll(/^\s*(?:import|export)\s+(?!type\b)(?:[^;'"]*?from\s*)?['"]([^'"]+)['"]/gm)].flatMap((match) => fileOf(file, match[1]!)),
  ]),
);
const pages = [...new Set([...files].flatMap(([file, code]) => [...code.matchAll(/import\(\s*['"]([^'"]+)['"]/g)].flatMap((match) => fileOf(file, match[1]!))))];

/** A file and everything that comes with it. */
function withImports(start: string): Set<string> {
  const all = new Set([start]);
  // A Set visits what is added while it is walked.
  for (const file of all) for (const next of importsOf.get(file) ?? []) all.add(next);
  return all;
}

const ar = payrollResources.ar as Words;
const exists = (path: string) => {
  let at: string | Words | undefined = ar;
  for (const step of path.split('.')) at = typeof at === 'object' ? at[step] : undefined;
  return at !== undefined;
};
const leaves = (words: Words, at = ''): string[] =>
  Object.entries(words).flatMap(([key, value]) => (typeof value === 'string' ? [at + key] : leaves(value, `${at}${key}.`)));
const keys = leaves(ar);

/** The parts whose words a file names: whole keys, and the written start of a key that is put together. */
function partsNamed(file: string): Map<WordPart, string> {
  const named = new Map<WordPart, string>();
  if (!file.startsWith(join(SRC, 'modules/payroll')) && !importsOf.get(file)!.includes(HOOK)) return named;
  if (file.startsWith(join(SRC, 'modules/payroll/words'))) return named;
  for (const [, text] of files.get(file)!.matchAll(/['"`]([A-Za-z]\w*\.[\w.]*)(?=['"`$])/g)) {
    if (!exists(text!.split('.')[0]!)) continue;
    const meant = keys.filter((key) => key === text || key.startsWith(text!) || key.startsWith(`${text}.`));
    for (const key of meant) if (!named.has(partOf(key))) named.set(partOf(key), text!);
  }
  return named;
}
const namedIn = new Map([...files.keys()].map((file) => [file, partsNamed(file)]));

describe('the parts of the payroll words', () => {
  it('hold every word once, in both languages', () => {
    for (const locale of ['ar', 'en'] as const) {
      const whole = payrollResources[locale] as Words;
      const split = WORD_PARTS.flatMap((part) => leaves(wordsOf(whole, part)));
      expect(split.sort()).toEqual(leaves(whole).sort());
    }
  });

  it('are named by paths that still exist', () => {
    expect(TABLE_PATHS.filter((path) => !exists(path))).toEqual([]);
  });

  it('come with every page that shows them', () => {
    const payrollPages = pages.filter((page) => withImports(page).has(HOOK));
    expect(payrollPages.length).toBeGreaterThan(40);
    const missing = payrollPages.flatMap((page) => {
      const all = withImports(page);
      return WORD_PARTS.filter((part) => part !== 'base' && !all.has(join(SRC, `modules/payroll/words/${part}.ts`))).flatMap((part) => {
        const user = [...all].find((file) => namedIn.get(file)!.has(part));
        return user ? [`${show(page)}: add import '@/modules/payroll/words/${part}' (${show(user)} shows "${namedIn.get(user)!.get(part)}")`] : [];
      });
    });
    expect(missing).toEqual([]);
  });

  it('are never loaded whole: only tests and mock data read payrollResources', () => {
    expect([...files].filter(([, code]) => /^import (?!type).*@datropix\/i18n\/payroll['"]/m.test(code)).map(([file]) => show(file))).toEqual([]);
    expect(existsSync(HOOK)).toBe(true);
  });
});
