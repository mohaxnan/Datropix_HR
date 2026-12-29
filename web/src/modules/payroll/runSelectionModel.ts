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
export const ROW_FACTS = ['code', 'department', 'jobTitle', 'location', 'nationality', 'hireDate', 'employmentKind', 'payment', 'workDays'] as const;
export type RowFact = (typeof ROW_FACTS)[number];

/** False when the server does not send this fact at all (an older one): there is no column and no filter for it. */
export function sendsFact(people: Iterable<PayslipEmployee>, fact: RowFact): boolean {
  const field = ({ location: 'work_location_name_ar', hireDate: 'hire_date', employmentKind: 'employment_kind' } as const)[fact as 'location' | 'hireDate' | 'employmentKind'];
  for (const person of people) if (!field || person[field] !== undefined) return true;
  return false;
}

/** The two names of a fact that is a name. */
export function factNames(person: PayslipEmployee, fact: 'department' | 'jobTitle' | 'location'): [string | null | undefined, string | null | undefined] {
  if (fact === 'department') return [person.org_unit_name_ar, person.org_unit_name_en];
  return fact === 'location' ? [person.work_location_name_ar, person.work_location_name_en] : [person.job_title_ar, person.job_title_en];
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
  if (!person || fact === 'workDays') return null;
  if (fact === 'code') return person.employee_code;
  if (fact === 'hireDate') return person.hire_date ? date(person.hire_date) : null;
  if (fact === 'employmentKind') return person.employment_kind ? t(`runSummary.kind.${person.employment_kind}`) : null;
  if (fact === 'payment') return t(`facts.method.${payMethodOf(person)}`);
  if (fact === 'nationality') return person.nationality ? pick(nationalityName(person.nationality, 'ar'), nationalityName(person.nationality, 'en')) : null;
  const [ar, en] = factNames(person, fact);
  return pick(ar ?? en ?? '', en ?? ar ?? '') || null;
}
