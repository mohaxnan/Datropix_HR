import type { Schemas } from '@datropix/api-client';
import { PERMISSION } from '@/lib/permissions';
import type { InsuranceIssue, InsurancePeopleQuery, InsurancePerson } from '../../payrollTypes';

// The list of the employees and their social insurance (T-0291 S-B). Pure: no React, no client.

/** What the list is filtered by in the drawer, in its order, with the values the server takes: one of each. */
export const FILTERS = {
  nationality_group: ['SAUDI', 'GCC', 'OTHER'],
  issue: ['REGISTRATION_ASSUMED', 'REGIME_ASSUMED', 'PENSION_AGE', 'PENSIONER_USUAL_SHARES', 'GCC_UNVERIFIED', 'NO_BIRTH_DATE', 'WAGE_DIFFERS', 'NO_CONTRACT', 'NO_RATE'],
  regime: ['SAUDI_LEGACY', 'SAUDI_NEW', 'NON_SAUDI'],
  registered: ['YES', 'NO', 'NOT_RECORDED'],
  case: ['ACTIVE', 'PENSIONER', 'NOT_RECORDED'],
  basis: ['RECORDED', 'ASSUMED'],
} as const satisfies { [Key in keyof InsurancePeopleQuery]?: ReadonlyArray<NonNullable<InsurancePeopleQuery[Key]>> };

export type FilterKey = keyof typeof FILTERS;
export const FILTER_KEYS = Object.keys(FILTERS) as FilterKey[];
export type Filters = Pick<InsurancePeopleQuery, FilterKey>;

/** How many filters are set. */
export const countOf = (filters: Filters): number => FILTER_KEYS.filter((key) => filters[key] !== undefined).length;

/** Nothing is taken from him until somebody puts this right. */
const STOPS: readonly InsuranceIssue[] = ['NO_CONTRACT', 'NO_RATE'];
export const toneOf = (issue: InsuranceIssue) => (STOPS.includes(issue) ? 'danger' : 'warning');

/** What stands in the row: the worst remark first. */
export const byWeight = (issues: readonly InsuranceIssue[]): InsuranceIssue[] => [...issues.filter((one) => STOPS.includes(one)), ...issues.filter((one) => !STOPS.includes(one))];

export const registeredOf = ({ registered }: InsurancePerson) => (registered === null ? 'NOT_RECORDED' : registered ? 'YES' : 'NO');

/** Two next runs can pay one employee: he has a row in each pay group then. */
export const rowKey = ({ employee, pay_group_id }: InsurancePerson): string => `${employee.id}:${pay_group_id}`;

/** Who stands in the list more than once: his rows are told apart by their month. */
export function twiceIn(people: readonly InsurancePerson[]): ReadonlySet<string> {
  const seen = new Set<string>();
  return new Set(people.filter(({ employee: { id } }) => seen.size === seen.add(id).size).map(({ employee }) => employee.id));
}

/** The next runs of the pay groups are of different months: each row says its own. */
export const severalMonths = (people: readonly InsurancePerson[]): boolean => new Set(people.map(({ month }) => month)).size > 1;

type Role = Pick<Schemas['MyPayGroup'], 'name_ar' | 'name_en' | 'rights'>;
/**
 * The pay groups whose people the server puts into the report: those he may both read and export. Null: everybody he reads.
 * `partly`: the list on screen has more than the report.
 */
export function exportsOnly(can: (code: string) => boolean, roles: readonly Role[]): { groups: readonly Role[]; partly: boolean } | null {
  if (can(PERMISSION.payrollRunExport)) return null;
  const all = can(PERMISSION.payrollRunRead);
  const read = roles.filter(({ rights }) => all || rights.includes('VIEW'));
  const groups = read.filter(({ rights }) => rights.includes('EXPORT'));
  return { groups, partly: all || groups.length < read.length };
}

/** Where the law, the rates and the amounts of the row come from, in the words of the file. */
export const sourceOf = ({ from_payslip }: InsurancePerson) => (from_payslip ? 'source.PAYSLIP' : 'source.RECORD');

/** Basis points as percent; "—" where nothing can be said. Nothing taken is 0%. */
export const percent = (bp: number | null): string => (bp === null ? '—' : `${bp / 100}%`);
