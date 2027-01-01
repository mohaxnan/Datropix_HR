import { payrollResources } from '@datropix/i18n/payroll';
import { nameKey } from '@/modules/payroll/entryName';
import { ENTRY_TYPES, readableCode } from '@/modules/payroll/payrollModel';
import type { EntryKind, EntryName } from '@/modules/payroll/payrollTypes';

/** The name rules of the payroll mock, as backend `entry_names.rs` (T-0180). */

/** The server compares names like this; the form uses the same key to find an offered name. */
export const matchKey = nameKey;

type Problem = { field: string; code: string };

/** The lines the contract or the calculation (with loans and discipline) writes itself. */
const SYSTEM_CODES = [
  'BASIC',
  'HOUSING',
  'OTHER',
  'OVERTIME',
  'ABSENCE',
  'UNPAID_LEAVE',
  'SICK_LEAVE_REDUCED',
  'LATE',
  'GOSI_EMPLOYEE',
  'GOSI_EMPLOYER',
  'LOAN_INSTALLMENT',
  'SALARY_ADVANCE',
  'ADVANCE_RECOVERY',
  'LOAN_PAYOUT',
  'DISCIPLINARY_DEDUCTION',
  'SUSPENSION_UNPAID',
  'DISCIPLINARY_REFUND',
];
/** Everyday names of those lines (a part of the server's list). */
const ALIASES = ['غياب', 'تأخير', 'تأخر', 'سلفة', 'قرض', 'تأمينات', 'إجازة مرضية', 'absence', 'absent', 'late', 'lateness', 'loan', 'insurance', 'gosi'];

/** The printed name of a code; an older free code is readable, as on the PDF. */
export function printedName(code: string): { name_ar: string; name_en: string } {
  const line = (locale: 'ar' | 'en') => (payrollResources[locale].line as Record<string, string>)[code] ?? readableCode(code);
  return { name_ar: line('ar'), name_en: line('en') };
}

export function listedName(kind: EntryKind, name: string): EntryName | null {
  if (kind === 'OVERTIME') return null;
  const key = matchKey(name);
  const code = ENTRY_TYPES[kind].find((candidate) => Object.values(printedName(candidate)).some((label) => matchKey(label) === key));
  return code ? { code, kind, ...printedName(code), listed: true } : null;
}

/** Without punctuation, the Arabic article and the word "deduction". */
function plainWords(name: string): string {
  return matchKey(name)
    .split(/[^\p{L}\p{N}]+/u)
    .map((word) => (word.startsWith('ال') && word.length >= 5 ? word.slice(2) : word))
    .filter((word) => !['', 'حسم', 'خصم', 'deduction'].includes(word))
    .join(' ');
}

const reserved = new Set([...SYSTEM_CODES.flatMap((code) => Object.values(printedName(code))), ...ALIASES].map(plainWords));

export const nameRefusal = {
  code(kind: 'ADDITION' | 'DEDUCTION', code: string): Problem[] {
    if (!/^[A-Z][A-Z0-9_]{0,30}$/.test(code)) return [{ field: 'code', code: 'INVALID_VALUE' }];
    const listed: readonly string[] = ENTRY_TYPES[kind];
    return SYSTEM_CODES.includes(code) && !listed.includes(code) ? [{ field: 'code', code: 'RESERVED_CODE' }] : [];
  },
  name(field: 'name_ar' | 'name_en', name: string): Problem[] {
    if (!name) return [{ field, code: 'REQUIRED' }];
    if ([...name].length > 60) return [{ field, code: 'TOO_LONG' }];
    if (!/[\p{L}\p{N}]/u.test(name)) return [{ field, code: 'INVALID_VALUE' }];
    return reserved.has(plainWords(name)) ? [{ field, code: 'RESERVED_NAME' }] : [];
  },
};
