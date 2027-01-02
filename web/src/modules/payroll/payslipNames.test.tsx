import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import { renderScreen } from '@/test/fakeApi';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { useLineLabel } from './payrollUi';

// The name of a line on the payslip screen and in its PDF, for every set of names a payslip can be stored with (q1088-9). What is
// expected is worked out from the lists of the server, in the order of `payslip_pdf::label_of`.

type Name = { ar: string; en: string };
const source = readFileSync(resolve(__dirname, '../../../../backend/crates/payroll/src/payslip_pdf.rs'), 'utf8').replaceAll('\r\n', '\n');
/** A list of the server by code. A code written as a constant has the constant's name. */
function listOf(list: string): Map<string, string[]> {
  const body = new RegExp(`const ${list}: [^=]*=\\s*&\\[([\\s\\S]*?)\\];`).exec(source)![1]!;
  return new Map([...body.matchAll(/\(\s*"?([A-Z_]+)"?,\s*"([^"]+)"(?:,\s*"([^"]+)")?,?\s*\)/g)].map(([, code, ar, en]) => [code!, [ar!, ...(en ? [en] : [])]]));
}
const nameOf = (found: string[] | undefined): Name | undefined => found && { ar: found[0]!, en: found[1]! };
const SYSTEM = listOf('SYSTEM_LABELS');
// The name of the company goes first for its transport allowance (`an_old_payslip_keeps_its_transport_name_beside_a_component`).
const TRANSPORT = nameOf(SYSTEM.get('TRANSPORT'))!;
SYSTEM.delete('TRANSPORT');
const ENTRIES = listOf('ENTRY_LABELS').set('TRANSPORT', [TRANSPORT.ar, TRANSPORT.en]);
const OLD_NAMES = listOf('OLD_NAMES');
const OLD_ITEMS = listOf('OLD_ITEM_NAMES');
const OLD_KPI = listOf('OLD_KPI_NAME');
const OLD_WORDS = listOf('OLD_WORDS');
const OWN: Name = { ar: 'اسم الشركة', en: 'Company name' };

/** `label_of` of the server; null: a name of today that stands in another file of it, which payrollModel.test.ts compares. */
function printed(code: string, words: number, own: boolean): Name | null {
  const today = nameOf(SYSTEM.get(code)) ?? (own ? OWN : nameOf(ENTRIES.get(code)));
  if (own && !SYSTEM.has(code) && !(words < 2 && OLD_NAMES.has(code))) return OWN;
  const named = (words < 2 ? nameOf(OLD_NAMES.get(code)) : undefined) ?? (words < 3 ? nameOf(OLD_ITEMS.get(code)) : undefined) ?? (words < 4 ? nameOf(OLD_KPI.get(code)) : undefined);
  const worded = words === 0 ? OLD_WORDS.get(code)?.[0] : undefined;
  return (worded ? { ar: worded, en: (named ?? today)!.en } : named) ?? today ?? null;
}

const CODES = [...new Set([...SYSTEM.keys(), ...ENTRIES.keys(), ...OLD_NAMES.keys(), ...OLD_ITEMS.keys(), ...OLD_KPI.keys(), ...OLD_WORDS.keys()])]
  // The lines of a salary that changes inside a month come to the web with their own slice.
  .filter((code) => !code.startsWith('SALARY_CHANGE_'));

function shown(locale: 'ar' | 'en', words: number | undefined, own: boolean): Record<string, string> {
  let names: Record<string, string> = {};
  function Names() {
    const labelOf = useLineLabel(own ? CODES.map((code) => ({ code, name_ar: OWN.ar, name_en: OWN.en })) : [], { words });
    names = Object.fromEntries(CODES.map((code) => [code, labelOf(code)]));
    return null;
  }
  renderScreen(<Names />, { client: createMockApiClient([]), locale }).unmount();
  return names;
}

describe('the names of a stored payslip are those of its PDF', () => {
  it('reads every list of the server', () => {
    expect([OLD_NAMES.size, OLD_ITEMS.size, OLD_KPI.size, OLD_WORDS.size]).toEqual([3, 17, 1, 8]);
    expect(SYSTEM.size).toBeGreaterThanOrEqual(19);
  });

  it.each([undefined, 0, 1, 2, 3, 4].flatMap((words) => [false, true].map((own) => ({ words, own }))))('words $words, with a component of the company for each code: $own', ({ words, own }) => {
    for (const locale of ['ar', 'en'] as const) {
      const names = shown(locale, words, own);
      const wanted = CODES.flatMap((code) => {
        const name = printed(code, words ?? 0, own);
        return name ? [[code, name[locale]]] : [];
      });
      expect(Object.fromEntries(wanted.map(([code]) => [code, names[code!]]))).toEqual(Object.fromEntries(wanted));
    }
  });

  it('by example: lateness in the four', () => {
    expect([0, 1, 2, 3].map((words) => shown('ar', words, false).LATE)).toEqual(['حسم التأخير', 'خصم التأخير', 'خصم التأخير', 'تأخير']);
  });

  it('by example: the KPI addition has its new name from 4 on (q1203-1)', () => {
    const kpi = (locale: 'ar' | 'en') => [0, 3, 4].map((words) => shown(locale, words, false).ADD_READY_KPI);
    expect(kpi('ar')).toEqual(['مكافأة مؤشرات الأداء', 'مكافأة مؤشرات الأداء', 'حوافز مؤشرات قياس الأداء الرئيسية (KPIs)']);
    expect(kpi('en')).toEqual(['KPI bonus', 'KPI bonus', 'KPI bonus']);
  });
});
