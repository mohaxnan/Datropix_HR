import { nationalityName } from '@/modules/people/nationalities';
import type { PayslipEmployee } from './payrollTypes';

/** One PDF of payslips holds this many people (contract `PayslipsPdfInput`). */
export const MAX_PAYSLIPS_A_FILE = 200;
/** One call adds an entry for this many people (contract `RunEntriesInput`). */
export const MAX_PEOPLE_AN_ENTRY = 500;

/** The list cut into files, in its own order. */
export function payslipParts(ids: readonly string[], size = MAX_PAYSLIPS_A_FILE): string[][] {
  return Array.from({ length: Math.ceil(ids.length / size) }, (_, index) => ids.slice(index * size, (index + 1) * size));
}

/** Who the server refused: `employee_ids[n]` NOT_IN_RUN, `n` = the place in the list that was sent. */
export function peopleAt(details: ReadonlyArray<{ field: string; code: string }>, sent: readonly string[]): string[] {
  return details.flatMap(({ field, code }) => {
    const place = code === 'NOT_IN_RUN' ? /^employee_ids\[(\d+)\]$/.exec(field) : null;
    const id = place ? sent[Number(place[1])] : undefined;
    return id ? [id] : [];
  });
}

/** What can be a column of the run's table; `workDays` is read from the payslip, the rest from the employee. */
export const ROW_FACTS = ['code', 'idNumber', 'department', 'businessUnit', 'jobTitle', 'location', 'nationality', 'hireDate', 'employmentKind', 'bank', 'account', 'payment', 'establishment', 'workDays'] as const;
export type RowFact = (typeof ROW_FACTS)[number];

/** What is read only for a table that shows it (T-0278 S11): each such reading is in the audit log. Always masked. */
export const IDENTITY_FACTS = ['idNumber', 'bank', 'account'] as const satisfies readonly RowFact[];
export type IdentityFact = (typeof IDENTITY_FACTS)[number];
export const isIdentityFact = (id: string): id is IdentityFact => (IDENTITY_FACTS as readonly string[]).includes(id);

/** False when the server does not send this fact at all (an older one): there is no column and no filter for it. */
export function sendsFact(people: Iterable<PayslipEmployee>, fact: RowFact): boolean {
  const field = ({ location: 'work_location_name_ar', hireDate: 'hire_date', employmentKind: 'employment_kind', businessUnit: 'business_unit_name_ar' } as const)[fact as 'location' | 'hireDate' | 'employmentKind' | 'businessUnit'];
  for (const person of people) if (!field || person[field] !== undefined) return true;
  return false;
}

/** The two names of a fact that is a name. */
export function factNames(person: PayslipEmployee, fact: 'department' | 'businessUnit' | 'jobTitle' | 'location'): [string | null | undefined, string | null | undefined] {
  if (fact === 'department') return [person.org_unit_name_ar, person.org_unit_name_en];
  if (fact === 'businessUnit') return [person.business_unit_name_ar, person.business_unit_name_en];
  return fact === 'location' ? [person.work_location_name_ar, person.work_location_name_en] : [person.job_title_ar, person.job_title_en];
}

/** One of his numbers, masked as the server sends it; null = not recorded, or not read. */
export function identityText(person: PayslipEmployee | undefined, fact: IdentityFact, pick: (ar: string, en: string) => string): string | null {
  const identity = person?.identity;
  // The bank as it was typed, else the one the server read from a Saudi IBAN; some have only an English name.
  if (fact === 'bank') return identity ? identity.bank_name || pick(identity.bank_name_ar ?? '', identity.bank_name_en ?? '') || null : null;
  // Of a long account the stars that say nothing are left out.
  return (fact === 'idNumber' ? identity?.id_number_masked : identity?.account_masked?.slice(-8)) ?? null;
}

/** Why there is no number, as a key under `facts.none`. */
export function identityGap(person: PayslipEmployee | undefined, fact: IdentityFact, asked: 'reading' | 'failed' | 'read'): string {
  if (person?.identity_unreadable) return 'unreadable';
  if (!person?.identity) return asked === 'read' ? 'notSent' : asked;
  if (fact === 'idNumber') return 'idNumber';
  if (person.salary_destination === 'CASH') return 'cash';
  if (fact !== 'bank' || !person.identity.account_masked) return 'account';
  // An IBAN says which bank it is of, unless its code is not known to us; of a payroll card nobody recorded one.
  return person.salary_destination === 'BANK_ACCOUNT_KSA' ? 'bankUnknown' : 'bank';
}

/** How he is paid. The server counts cash as "no bank account"; where the salary goes tells the two apart. */
export const payMethodOf = (person: Pick<PayslipEmployee, 'payment_method' | 'salary_destination'>): PayslipEmployee['payment_method'] | 'CASH' =>
  person.salary_destination === 'CASH' ? 'CASH' : person.payment_method;

/** One fact as text; null when it is not recorded. `pick` chooses the language; `date` writes a day. */
export function factText(
  person: PayslipEmployee | undefined,
  fact: RowFact,
  pick: (ar: string, en: string) => string,
  t: (key: string) => string,
  date: (civil: string) => string = (civil) => civil,
): string | null {
  if (!person || fact === 'workDays' || fact === 'establishment') return null;
  if (isIdentityFact(fact)) return identityText(person, fact, pick);
  if (fact === 'code') return person.employee_code;
  if (fact === 'hireDate') return person.hire_date ? date(person.hire_date) : null;
  if (fact === 'employmentKind') return person.employment_kind ? t(`runSummary.kind.${person.employment_kind}`) : null;
  if (fact === 'payment') return t(`facts.method.${payMethodOf(person)}`);
  if (fact === 'nationality') return person.nationality ? pick(nationalityName(person.nationality, 'ar'), nationalityName(person.nationality, 'en')) : null;
  const [ar, en] = factNames(person, fact);
  return pick(ar ?? en ?? '', en ?? ar ?? '') || null;
}
