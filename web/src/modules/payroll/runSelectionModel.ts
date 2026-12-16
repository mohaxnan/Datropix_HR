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
export const ROW_FACTS = ['department', 'jobTitle', 'payment', 'workDays'] as const;
export type RowFact = (typeof ROW_FACTS)[number];

/** One fact as text; null when it is not recorded. `pick` chooses the language. */
export function factText(
  person: PayslipEmployee | undefined,
  fact: RowFact,
  pick: (ar: string, en: string) => string,
  t: (key: string) => string,
): string | null {
  if (!person || fact === 'workDays') return null;
  if (fact === 'payment') return t(`facts.method.${person.payment_method}`);
  const [ar, en] = fact === 'department' ? [person.org_unit_name_ar, person.org_unit_name_en] : [person.job_title_ar, person.job_title_en];
  return pick(ar ?? en ?? '', en ?? ar ?? '') || null;
}

const COLUMNS_KEY = 'datropix.payroll.run-columns';

/** The columns chosen last time in this browser; storage may be blocked. */
export function loadShownFacts(): RowFact[] {
  try {
    const stored: unknown = JSON.parse(window.localStorage.getItem(COLUMNS_KEY) ?? '[]');
    return Array.isArray(stored) ? ROW_FACTS.filter((fact) => stored.includes(fact)) : [];
  } catch {
    return [];
  }
}

export function saveShownFacts(shown: readonly RowFact[]): void {
  try {
    window.localStorage.setItem(COLUMNS_KEY, JSON.stringify(shown));
  } catch {
    // Without storage the choice lasts as long as the page.
  }
}
