import { type MonthDay, addDays, isMonthDay } from '@datropix/date-utils';
import type { ApiFailure } from '@/lib/apiResult';
import type { BalanceYear, EmployeeBalanceYear, EmployeeBalanceYearInput, LeaveAvailability } from './leaveTypes';

/**
 * T-0252 S3: an employee's leave (balance) year. The company cuts the years one way (setting `leave.balance_year`);
 * HR may give one employee his own. Year ends are history lines the daily job writes; the screen only reads them.
 */

/** What the edit form offers: the company's year again, or one of the three own kinds. */
export type YearChoice = 'COMPANY' | BalanceYear['kind'];

export interface YearFormValues {
  choice: YearChoice;
  /** The first day for `CUSTOM`. */
  start: MonthDay;
}

export const DEFAULT_START: MonthDay = { month: 1, day: 1 };

/** The form filled from what is stored: his own year when he has one, else "the company's". */
export function yearFormOf(view: EmployeeBalanceYear): YearFormValues {
  const own = view.own;
  if (!own) return { choice: 'COMPANY', start: view.company.kind === 'CUSTOM' ? startOf(view.company) : DEFAULT_START };
  return { choice: own.kind, start: own.kind === 'CUSTOM' ? startOf(own) : DEFAULT_START };
}

function startOf(year: Extract<BalanceYear, { kind: 'CUSTOM' }>): MonthDay {
  return { month: year.month, day: year.day };
}

/** The PUT body: `own: null` gives him the company's year again. */
export function toBalanceYearInput(values: YearFormValues): EmployeeBalanceYearInput {
  switch (values.choice) {
    case 'COMPANY':
      return { own: null };
    case 'CUSTOM':
      return { own: { kind: 'CUSTOM', month: values.start.month, day: values.start.day } };
    case 'CALENDAR':
      return { own: { kind: 'CALENDAR' } };
    case 'JOINING_DATE':
      return { own: { kind: 'JOINING_DATE' } };
  }
}

/** Client check before sending (the server decides): a custom first day every year has. */
export function yearFormError(values: YearFormValues): string | null {
  return values.choice === 'CUSTOM' && !isMonthDay(values.start) ? 'year.refusal.INVALID_DAY' : null;
}

/** The same year as stored: nothing to send. */
export function sameYear(view: EmployeeBalanceYear, values: YearFormValues): boolean {
  return JSON.stringify(toBalanceYearInput(values).own ?? null) === JSON.stringify(view.own ?? null);
}

/** The last day of the year he is in today (the day before the next one starts). */
export function yearLastDay(view: Pick<EmployeeBalanceYear, 'next_year_start'>): string {
  return addDays(view.next_year_start, -1);
}

/** The year in use: his own when set, else the company's. */
export function yearInUse(view: Pick<EmployeeBalanceYear, 'company' | 'own'>): BalanceYear {
  return view.own ?? view.company;
}

/**
 * A refusal of the PUT → the key of its sentence (`leave:`), or null for the general save message. `employee_id`
 * OWN_BALANCE_YEAR: one's own year; `own` INVALID_VALUE: a custom day not every year has.
 */
export function yearRefusalKey(failure: ApiFailure): string | null {
  for (const { field, code } of failure.details) {
    if (code === 'OWN_BALANCE_YEAR') return 'year.refusal.OWN_BALANCE_YEAR';
    if (field === 'own' && code === 'INVALID_VALUE') return 'year.refusal.INVALID_DAY';
    if (field.startsWith('employee') && code === 'NOT_FOUND') return 'year.refusal.EMPLOYEE_NOT_FOUND';
  }
  return failure.code === 'OWN_BALANCE_YEAR' ? 'year.refusal.OWN_BALANCE_YEAR' : null;
}

/** The request form's balance line under the rule that gave it (T-0252 S2/S3, u666-6). */
export function availabilityKey(availability: LeaveAvailability | null | undefined): 'ACCRUED' | 'FULL_YEAR' {
  return availability === 'FULL_YEAR' ? 'FULL_YEAR' : 'ACCRUED';
}
