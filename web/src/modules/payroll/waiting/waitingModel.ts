import type { Schemas, operations } from '@datropix/api-client';
import { PERMISSION } from '@/lib/permissions';
import { EOS_PATHS } from '@/modules/eos/paths';
import { TIME_PATHS } from '@/modules/time/paths';
import { PAYROLL_PATHS } from '../paths';

/** Money that waits (T-0231): attendance differences no locked salary has settled, and net pay nobody has yet. Rules without React. */

export type OpenDifference = Schemas['OpenAttendanceDifference'];
export type OpenDifferenceState = Schemas['OpenDifferenceState'];
export type OpenDifferenceSum = Schemas['OpenDifferenceSum'];
export type OpenDifferencePage = Schemas['OpenAttendanceDifferencePage'];
export type OpenSalary = Schemas['OpenSalary'];
export type OpenSalaryStatus = Schemas['OpenSalaryStatus'];
export type OpenSalaryPage = Schemas['OpenSalaryPage'];
export type OpenDifferencesQuery = NonNullable<operations['listOpenAttendanceDifferences']['parameters']['query']>;
export type OpenSalariesQuery = NonNullable<operations['listOpenSalaries']['parameters']['query']>;

export const DIFFERENCE_STATES: readonly OpenDifferenceState[] = [
  'UNDECIDED',
  'NO_RUN',
  'NOT_IN_RUN',
  'PASSED',
  'CONSENT_MISSING',
  'OVER_LIMIT',
  'FINAL_SETTLEMENT',
  'AFTER_SETTLEMENT',
  'IN_RUN',
  'NOT_PRICED',
];
export const SALARY_STATUSES: readonly OpenSalaryStatus[] = ['DUE', 'NOT_RECEIVED', 'CARRIED'];

/**
 * Slice 2: an ADDED difference may go to another salary or be marked settled outside. Not while a run holds it (IN_RUN: the
 * server refuses), and not before HR decided it (UNDECIDED has no salary). The right is checked beside it; the own record in the dialog.
 */
export const mayMove = ({ state, salary_month }: Pick<OpenDifference, 'state' | 'salary_month'>): boolean =>
  salary_month !== null && state !== 'IN_RUN' && state !== 'UNDECIDED';

/** Why the server refused a move, as `move.refused.<code>`; null = another failure, said as it is. */
export const MOVE_REFUSALS = [
  'STALE_VERSION',
  'SAME_MONTH',
  'NOT_ADDED',
  'IN_RUN',
  'ALREADY_PAID',
  'IN_SETTLEMENT',
  'PAYROLL_BUSY',
  'MONTH_NOT_OPEN',
  'RECOVERY_OFF',
  'NOT_ON_SHEET',
  'OWN_RECORD',
] as const;
export type MoveRefusal = (typeof MOVE_REFUSALS)[number];

export function moveRefusal(details: ReadonlyArray<{ code: string }>): MoveRefusal | null {
  return MOVE_REFUSALS.find((code) => details.some((detail) => detail.code === code)) ?? null;
}

/** These refusals mean the difference changed under the dialog: it is read again before anything else. */
export const READ_AGAIN: ReadonlySet<MoveRefusal> = new Set(['STALE_VERSION', 'SAME_MONTH', 'MONTH_NOT_OPEN']);

/** Below zero = taken from the employee; null = it cannot be priced (yet). */
export type Side = 'pay' | 'take' | 'none';
export const sideOf = ({ amount }: Pick<OpenDifference, 'amount'>): Side => (amount === null || amount === 0 ? 'none' : amount > 0 ? 'pay' : 'take');

/** The months the words of a state name. */
export function monthsOf(item: Pick<OpenDifference, 'salary_month' | 'run_month'>): { month: string | null; runMonth: string | null } {
  return { month: item.salary_month, runMonth: item.run_month ?? item.salary_month };
}

/** Where the next step of one difference is done, and the right it needs there; null = nothing in the system settles it. */
export interface Step {
  href: string;
  label: 'sheet' | 'newRun' | 'run' | 'settlement';
  /** Every one of these rights; the link is not offered without them (the server decides again). */
  needs: readonly string[];
}

export function stepOf(item: OpenDifference): Step | null {
  switch (item.state) {
    case 'UNDECIDED':
    case 'AFTER_SETTLEMENT': // Left as it is, or recorded there as settled when it really was.
      return { href: TIME_PATHS.sheet(item.legal_entity_id, item.month), label: 'sheet', needs: [PERMISSION.timeSheetManage] };
    case 'NO_RUN':
      return item.salary_month
        ? { href: PAYROLL_PATHS.newRun(item.legal_entity_id, item.salary_month), label: 'newRun', needs: [PERMISSION.payrollRunManage] }
        : null;
    case 'NOT_IN_RUN':
    case 'PASSED':
    case 'CONSENT_MISSING':
    case 'OVER_LIMIT':
    case 'IN_RUN':
      return item.run_id ? { href: PAYROLL_PATHS.run(item.run_id), label: 'run', needs: [PERMISSION.payrollRunRead] } : null;
    case 'FINAL_SETTLEMENT':
      // It takes the day by itself, also one that exists already: nothing is entered by hand.
      return { href: EOS_PATHS.list, label: 'settlement', needs: [PERMISSION.eosRead] };
    default:
      return null;
  }
}

const ID = /^[0-9a-f-]{36}$/i;
const MONTH = /^\d{4}-(0[1-9]|1[0-2])$/;

/** The filters of `/payroll/open-differences`, kept in the address. Invalid values are dropped. */
export interface DifferenceFilters {
  entity: string;
  employee: string;
  month: string;
  state: OpenDifferenceState | '';
  q: string;
}

export function readDifferenceFilters(search: string): DifferenceFilters {
  const params = new URLSearchParams(search);
  const id = (key: string) => (ID.test(params.get(key) ?? '') ? params.get(key)! : '');
  const state = params.get('state') ?? '';
  const month = params.get('month') ?? '';
  return {
    entity: id('entity'),
    employee: id('employee'),
    month: MONTH.test(month) ? month : '',
    state: (DIFFERENCE_STATES as readonly string[]).includes(state) ? (state as OpenDifferenceState) : '',
    q: (params.get('q') ?? '').slice(0, 100),
  };
}

export const differenceQuery = (filters: DifferenceFilters): OpenDifferencesQuery => ({
  legal_entity_id: filters.entity || undefined,
  employee_id: filters.employee || undefined,
  month: filters.month || undefined,
  state: filters.state || undefined,
  q: filters.q.trim() || undefined,
});

/** The filters of `/payroll/open-payments`, kept in the address. */
export interface SalaryFilters {
  entity: string;
  month: string;
  status: OpenSalaryStatus | '';
  /** Whole days, '' = any. */
  minDays: string;
  q: string;
}

export function readSalaryFilters(search: string): SalaryFilters {
  const params = new URLSearchParams(search);
  const entity = params.get('entity') ?? '';
  const month = params.get('month') ?? '';
  const status = params.get('status') ?? '';
  const minDays = params.get('min_days') ?? '';
  return {
    entity: ID.test(entity) ? entity : '',
    month: MONTH.test(month) ? month : '',
    status: (SALARY_STATUSES as readonly string[]).includes(status) ? (status as OpenSalaryStatus) : '',
    minDays: /^\d{1,4}$/.test(minDays) ? String(Number(minDays)) : '',
    q: (params.get('q') ?? '').slice(0, 100),
  };
}

export const salaryQuery = (filters: SalaryFilters): OpenSalariesQuery => ({
  legal_entity_id: filters.entity || undefined,
  month: filters.month || undefined,
  status: filters.status || undefined,
  min_days: filters.minDays === '' ? undefined : Number(filters.minDays),
  q: filters.q.trim() || undefined,
});

/** `?key=value` of the filters that are set, in a fixed order. */
export function filtersSearch(filters: object, names: Record<string, string> = {}): string {
  const query = new URLSearchParams();
  for (const [key, value] of Object.entries(filters)) if (typeof value === 'string' && value.trim() !== '') query.set(names[key] ?? key, value.trim());
  const text = query.toString();
  return text ? `?${text}` : '';
}

export const hasFilter = (filters: object): boolean => Object.values(filters).some((value) => typeof value === 'string' && value.trim() !== '');
