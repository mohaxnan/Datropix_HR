import { describe, expect, it } from 'vitest';
import type { ApiFailure } from '@/lib/apiResult';
import {
  availabilityKey,
  sameYear,
  toBalanceYearInput,
  yearFormError,
  yearFormOf,
  yearInUse,
  yearLastDay,
  yearRefusalKey,
} from './balanceYearModel';
import type { EmployeeBalanceYear } from './leaveTypes';

const view = (extra: Partial<EmployeeBalanceYear> = {}): EmployeeBalanceYear => ({
  employee_id: 'e1',
  company: { kind: 'JOINING_DATE' },
  own: null,
  year_start: '2026-09-15',
  next_year_start: '2027-09-15',
  lines: [],
  ...extra,
});

const failure = (details: Array<{ field: string; code: string }>, code = 'VALIDATION_FAILED'): ApiFailure => ({
  kind: 'error',
  code,
  requestId: null,
  details,
});

describe('balance year form (T-0252 S3)', () => {
  it('starts from his own year, or from the company year', () => {
    expect(yearFormOf(view())).toEqual({ choice: 'COMPANY', start: { month: 1, day: 1 } });
    expect(yearFormOf(view({ company: { kind: 'CUSTOM', month: 4, day: 1 } }))).toEqual({ choice: 'COMPANY', start: { month: 4, day: 1 } });
    expect(yearFormOf(view({ own: { kind: 'CUSTOM', month: 7, day: 1 } }))).toEqual({ choice: 'CUSTOM', start: { month: 7, day: 1 } });
    expect(yearFormOf(view({ own: { kind: 'CALENDAR' } }))).toEqual({ choice: 'CALENDAR', start: { month: 1, day: 1 } });
  });

  it('sends own: null for the company year, the kind otherwise, month and day only for CUSTOM', () => {
    expect(toBalanceYearInput({ choice: 'COMPANY', start: { month: 7, day: 1 } })).toEqual({ own: null });
    expect(toBalanceYearInput({ choice: 'CALENDAR', start: { month: 7, day: 1 } })).toEqual({ own: { kind: 'CALENDAR' } });
    expect(toBalanceYearInput({ choice: 'JOINING_DATE', start: { month: 7, day: 1 } })).toEqual({ own: { kind: 'JOINING_DATE' } });
    expect(toBalanceYearInput({ choice: 'CUSTOM', start: { month: 7, day: 1 } })).toEqual({ own: { kind: 'CUSTOM', month: 7, day: 1 } });
  });

  it('checks the custom day as the server, and knows an unchanged year', () => {
    expect(yearFormError({ choice: 'CUSTOM', start: { month: 2, day: 29 } })).toBe('year.refusal.INVALID_DAY');
    expect(yearFormError({ choice: 'CUSTOM', start: { month: 2, day: 28 } })).toBeNull();
    expect(yearFormError({ choice: 'CALENDAR', start: { month: 2, day: 29 } })).toBeNull();
    expect(sameYear(view(), { choice: 'COMPANY', start: { month: 1, day: 1 } })).toBe(true);
    expect(sameYear(view(), { choice: 'JOINING_DATE', start: { month: 1, day: 1 } })).toBe(false);
    expect(sameYear(view({ own: { kind: 'CUSTOM', month: 7, day: 1 } }), { choice: 'CUSTOM', start: { month: 7, day: 1 } })).toBe(true);
  });

  it('names the last day of the current year and the year in use', () => {
    expect(yearLastDay(view())).toBe('2027-09-14');
    expect(yearLastDay(view({ next_year_start: '2028-01-01' }))).toBe('2027-12-31');
    expect(yearInUse(view())).toEqual({ kind: 'JOINING_DATE' });
    expect(yearInUse(view({ own: { kind: 'CALENDAR' } }))).toEqual({ kind: 'CALENDAR' });
  });

  it('maps the refusals to sentences, the rest to the general message', () => {
    expect(yearRefusalKey(failure([{ field: 'employee_id', code: 'OWN_BALANCE_YEAR' }]))).toBe('year.refusal.OWN_BALANCE_YEAR');
    expect(yearRefusalKey(failure([{ field: 'own', code: 'INVALID_VALUE' }]))).toBe('year.refusal.INVALID_DAY');
    expect(yearRefusalKey(failure([{ field: 'employee_id', code: 'NOT_FOUND' }]))).toBe('year.refusal.EMPLOYEE_NOT_FOUND');
    expect(yearRefusalKey(failure([], 'FORBIDDEN'))).toBeNull();
    expect(yearRefusalKey(failure([], 'NETWORK'))).toBeNull();
  });

  it('reads the request rule of the day count; absent = ACCRUED', () => {
    expect(availabilityKey('FULL_YEAR')).toBe('FULL_YEAR');
    expect(availabilityKey('ACCRUED')).toBe('ACCRUED');
    expect(availabilityKey(null)).toBe('ACCRUED');
    expect(availabilityKey(undefined)).toBe('ACCRUED');
  });
});
