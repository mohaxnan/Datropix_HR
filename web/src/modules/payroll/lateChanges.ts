import type { ApiFailure } from '@/lib/apiResult';
import type { PayrollRun, Payslip } from './payrollTypes';

/** Why the pay of a person is different now; the reasons of a 409 `run: INPUTS_CHANGED` at sending (T-0217) and at the lock (T-0219). */
export const LATE_REASONS = [
  'EMPLOYEE_ADDED',
  'EMPLOYEE_REMOVED',
  'EMPLOYMENT_DATES_CHANGED',
  'WAGE_CHANGED',
  'ATTENDANCE_CHANGED',
  'LEAVE_CHANGED',
  'LOAN_CHANGED',
  'PENALTY_CHANGED',
  'CUSTODY_DAMAGE_CHANGED',
  'GOSI_CHANGED',
  'SETTLED_BY_HAND',
  'PAY_CHANGED',
] as const;
export type LateReason = (typeof LATE_REASONS)[number];

export interface LatePerson {
  code: string;
  /** Empty: the server did not name the person, but the new calculation changed the net. */
  reasons: LateReason[];
}

const isReason = (code: string): code is LateReason => (LATE_REASONS as readonly string[]).includes(code);

/** Who changed after the calculation, each person once; null for any other refusal. */
export function latePeopleOf(failure: ApiFailure): LatePerson[] | null {
  if (!failure.details.some((detail) => detail.field === 'run' && detail.code === 'INPUTS_CHANGED')) return null;
  const people = new Map<string, Set<LateReason>>();
  for (const { field, code } of failure.details) {
    if (!field.startsWith('employee:')) continue;
    const employee = field.slice('employee:'.length);
    // A reason this version does not know is still a reason.
    people.set(employee, (people.get(employee) ?? new Set()).add(isReason(code) ? code : 'PAY_CHANGED'));
  }
  return [...people].map(([code, reasons]) => ({ code, reasons: [...reasons] }));
}

/** A person before and after the new calculation; null = not in the run then. */
export interface LateDifference extends LatePerson {
  before: number | null;
  after: number | null;
}

/** The people the server named, then everybody else whose net moved with the new calculation. */
export function lateDifferences(people: readonly LatePerson[], before: readonly Payslip[], after: readonly Payslip[]): LateDifference[] {
  const nets = (slips: readonly Payslip[]) => new Map(slips.map((slip) => [slip.employee_code, slip.net_amount]));
  const old = nets(before);
  const now = nets(after);
  const named = new Set(people.map((person) => person.code));
  const others = [...new Set([...old.keys(), ...now.keys()])]
    .filter((code) => !named.has(code) && old.get(code) !== now.get(code))
    .map((code): LatePerson => ({ code, reasons: [] }));
  return [...people, ...others].map((person) => ({ ...person, before: old.get(person.code) ?? null, after: now.get(person.code) ?? null }));
}

/** A refused lock also comes for entries or an attendance sheet changed after the calculation; then nobody is named. */
export function lockRefusalOf(failure: ApiFailure): LatePerson[] | null {
  const entries = failure.details.some((detail) => detail.field === 'run' && (detail.code === 'ENTRIES_CHANGED' || detail.code === 'ATTENDANCE_CHANGED'));
  return latePeopleOf(failure) ?? (entries ? [] : null);
}

/** Somebody kept saving changes while the run was checked: nothing was done, the same press can be tried again (T-0223). */
export const isRunBusy = (failure: ApiFailure | null) =>
  failure?.details.some((detail) => detail.field === 'run' && detail.code === 'PAYROLL_BUSY') ?? false;

/**
 * Sending or locking refused because the pay changed. `refused`: who and why, until the run is
 * calculated again (`count` = how often it was refused or asked for; `sheet` = the attendance sheet
 * changed, so nobody is named). `compared`: what that
 * calculation changed; `differences` is null when it could not be read.
 */
export type LateChanges =
  | { step: 'refused'; at: 'send' | 'lock'; people: LatePerson[]; count: number; sheet?: boolean; /** The calculation that was refused. */ calculatedAt: string | null }
  | { step: 'compared'; differences: LateDifference[] | null; netBefore: number; calculatedAt: string | null };

/** A refusal is about one calculation: true once the run on screen holds a newer one. */
export const calculatedSince = (run: Pick<PayrollRun, 'calculated_at'>, refusedAt: string | null): boolean =>
  run.calculated_at !== null && run.calculated_at !== undefined && (refusedAt === null || Date.parse(run.calculated_at) > Date.parse(refusedAt));

/** What still fits the run as it is now: not after somebody else calculated it, changed an entry or sent it. */
export function lateNow(late: LateChanges | null, run: PayrollRun): LateChanges | null {
  if (!late || run.status !== 'CALCULATED') return null;
  if (late.step === 'refused') return run.needs_recalculation && !calculatedSince(run, late.calculatedAt) ? late : null;
  return run.calculated_at === late.calculatedAt && !run.needs_recalculation ? late : null;
}
