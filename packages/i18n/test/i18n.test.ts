import { describe, expect, it } from 'vitest';
import {
  DEFAULT_LOCALE,
  NAMESPACES,
  SUPPORTED_LOCALES,
  directionOf,
  intlLocaleTag,
  isSupportedLocale,
  resources,
} from '../src/index.ts';

function flattenKeys(value: unknown, prefix = ''): Map<string, unknown> {
  const out = new Map<string, unknown>();
  if (value && typeof value === 'object') {
    for (const [key, child] of Object.entries(value)) {
      const path = prefix ? `${prefix}.${key}` : key;
      for (const [k, v] of flattenKeys(child, path)) out.set(k, v);
    }
  } else {
    out.set(prefix, value);
  }
  return out;
}

describe('resources', () => {
  it.each(NAMESPACES)('namespace "%s" has identical keys in ar and en', (ns) => {
    const ar = [...flattenKeys(resources.ar[ns]).keys()].sort();
    const en = [...flattenKeys(resources.en[ns]).keys()].sort();
    expect(ar).toEqual(en);
  });

  it.each(SUPPORTED_LOCALES)('%s strings are non-empty strings', (locale) => {
    for (const ns of NAMESPACES) {
      for (const [key, value] of flattenKeys(resources[locale][ns])) {
        expect(typeof value, `${locale}:${ns}.${key}`).toBe('string');
        expect((value as string).trim(), `${locale}:${ns}.${key}`).not.toBe('');
      }
    }
  });

  it('Arabic strings actually contain Arabic script (except product/language names)', () => {
    const allowedLatin = new Set(['app.productName', 'language.en']);
    for (const [key, value] of flattenKeys(resources.ar.common)) {
      if (allowedLatin.has(key)) continue;
      expect(value as string, key).toMatch(/[؀-ۿ]/);
    }
  });
});

describe('locale helpers', () => {
  it('defaults to Arabic', () => {
    expect(DEFAULT_LOCALE).toBe('ar');
  });

  it('maps direction', () => {
    expect(directionOf('ar')).toBe('rtl');
    expect(directionOf('en')).toBe('ltr');
  });

  it('validates locales', () => {
    expect(isSupportedLocale('ar')).toBe(true);
    expect(isSupportedLocale('en')).toBe(true);
    expect(isSupportedLocale('fr')).toBe(false);
    expect(isSupportedLocale(null)).toBe(false);
  });

  it('pins Western digits by default and formats numbers with them in Arabic', () => {
    expect(intlLocaleTag('ar')).toBe('ar-SA-u-nu-latn');
    expect(new Intl.NumberFormat(intlLocaleTag('ar')).format(1234)).toMatch(/1.?234/);
  });

  it('can switch to Arabic-Indic digits', () => {
    expect(new Intl.NumberFormat(intlLocaleTag('ar', 'arab')).format(5)).toBe('٥');
  });
});
