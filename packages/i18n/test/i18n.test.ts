import { describe, expect, it } from 'vitest';
import {
  DEFAULT_LOCALE,
  LAZY_NAMESPACES,
  NAMESPACES,
  SUPPORTED_LOCALES,
  directionOf,
  intlLocaleTag,
  isSupportedLocale,
  resources,
} from '../src/index.ts';
import { adminResources } from '../src/admin.ts';
import { approvalsResources } from '../src/approvals.ts';
import { custodyResources } from '../src/custody.ts';
import { disciplineResources } from '../src/discipline.ts';
import { lettersResources } from '../src/letters.ts';
import { meResources } from '../src/me.ts';
import { eosResources } from '../src/eos.ts';
import { leaveResources } from '../src/leave.ts';
import { loansResources } from '../src/loans.ts';
import { payrollResources } from '../src/payroll.ts';
import { peopleResources } from '../src/people.ts';
import { timeResources } from '../src/time.ts';
import { todayResources } from '../src/today.ts';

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

  const lazy = {
    people: peopleResources,
    approvals: approvalsResources,
    leave: leaveResources,
    time: timeResources,
    today: todayResources,
    admin: adminResources,
    payroll: payrollResources,
    eos: eosResources,
    loans: loansResources,
    custody: custodyResources,
    discipline: disciplineResources,
    letters: lettersResources,
    me: meResources,
  } as const;

  // Product/language names, and pure templates whose words come from other (Arabic) strings.
  // `digits.WESTERN` is the digit sample itself ("0123", ux spec), the same in every language.
  const allowedLatin = new Set([
    'common:app.productName',
    'common:language.en',
    'admin:audit.detail.title',
    'admin:settings.value.digits.WESTERN',
  ]);

  it.each(Object.keys(lazy) as Array<keyof typeof lazy>)(
    'lazy namespace "%s" has identical keys in ar and en, non-empty, Arabic in ar',
    (ns) => {
      const ar = flattenKeys(lazy[ns].ar);
      const en = flattenKeys(lazy[ns].en);
      expect([...ar.keys()].sort()).toEqual([...en.keys()].sort());
      for (const [key, value] of [...ar, ...en]) {
        expect(typeof value, key).toBe('string');
        expect((value as string).trim(), key).not.toBe('');
        expect(key, key).not.toMatch(/_(one|other|few|many|two|zero)$/);
      }
      for (const [key, value] of ar) {
        if (allowedLatin.has(`${ns}:${key}`)) continue;
        expect(value as string, `${ns}:${key}`).toMatch(/[؀-ۿ]/);
      }
    },
  );

  it('lists every lazy namespace', () => {
    expect([...LAZY_NAMESPACES].sort()).toEqual(Object.keys(lazy).sort());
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
    for (const ns of NAMESPACES) {
      for (const [key, value] of flattenKeys(resources.ar[ns])) {
        if (allowedLatin.has(`${ns}:${key}`)) continue;
        expect(value as string, `${ns}:${key}`).toMatch(/[؀-ۿ]/);
      }
    }
  });

  it('keys never contain a dot (i18next reads dots as nesting)', () => {
    for (const ns of NAMESPACES) {
      const walk = (value: unknown) => {
        if (!value || typeof value !== 'object') return;
        for (const [key, child] of Object.entries(value)) {
          expect(key, `${ns}: ${key}`).not.toContain('.');
          walk(child);
        }
      };
      walk(resources.en[ns]);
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
