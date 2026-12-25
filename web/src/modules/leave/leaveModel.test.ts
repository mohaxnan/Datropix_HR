import { describe, expect, it } from 'vitest';
import {
  EMPTY_LEAVE_FORM,
  accrualBalanceOf,
  needsMoreThan,
  convertTyped,
  formatDaysX100,
  leaveTypeChoices,
  leaveTypeLabel,
  monthDays,
  monthRange,
  parseDaysX100,
  requestableTypes,
  typesForEmployee,
  serverFieldErrors,
  shiftMonth,
  toCivil,
  toLeaveRequestInput,
  toTypeVersionInput,
  typeToVersionValues,
  validateAdjust,
  validateHoliday,
  validateLeaveForm,
  validateTypeVersion,
  weekday,
} from './leaveModel';
import { defaultLeaveTypes } from '@/mocks/leaveHandlers';
import { calendarRows } from './TeamCalendarPage';
import type { LeaveRequest } from './leaveTypes';

describe('days in hundredths', () => {
  it('formats and parses whole, half and negative days (Arabic digits too)', () => {
    expect(formatDaysX100(2100)).toBe('21');
    expect(formatDaysX100(1250)).toBe('12.5');
    expect(formatDaysX100(-325)).toBe('-3.25');
    expect(formatDaysX100(7)).toBe('0.07');
    expect(parseDaysX100('2.5')).toBe(250);
    expect(parseDaysX100('-1')).toBe(-100);
    expect(parseDaysX100('٣')).toBe(300);
    expect(parseDaysX100('1.234')).toBeNull();
    expect(parseDaysX100('abc')).toBeNull();
  });

  it('validates an adjustment: required, a number, not zero, at most 366 days', () => {
    expect(validateAdjust({ leave_type_code: '', days: '' })).toEqual({
      leave_type_code: 'leave:form.required',
      days: 'leave:form.required',
    });
    expect(validateAdjust({ leave_type_code: 'ANNUAL', days: '0' }).days).toBe('leave:adjust.daysRange');
    expect(validateAdjust({ leave_type_code: 'ANNUAL', days: '400' }).days).toBe('leave:adjust.daysRange');
    expect(validateAdjust({ leave_type_code: 'ANNUAL', days: 'x' }).days).toBe('leave:adjust.daysInvalid');
    expect(validateAdjust({ leave_type_code: 'ANNUAL', days: '-2.5' })).toEqual({});
  });
});

describe('balance on the last day (T-0252 S2)', () => {
  const items = [
    { leave_type_code: 'ANNUAL', balance_rule: 'ACCRUAL', available_x100: 450 },
    { leave_type_code: 'SICK', balance_rule: 'SICK_TIERS', available_x100: 12_000 },
  ];
  it('reads only the ACCRUAL balance of the chosen type', () => {
    expect(accrualBalanceOf(items, 'ANNUAL')?.available_x100).toBe(450);
    expect(accrualBalanceOf(items, 'SICK')).toBeUndefined();
    expect(accrualBalanceOf([], 'ANNUAL')).toBeUndefined();
  });
  it('warns only when the counted days need more than that balance', () => {
    expect(needsMoreThan(5, 450)).toBe(true);
    expect(needsMoreThan(4, 450)).toBe(false);
    expect(needsMoreThan(null, 450)).toBe(false);
    expect(needsMoreThan(5, undefined)).toBe(false);
  });
});

describe('request form', () => {
  it('reads Gregorian and Hijri dates and converts between them', () => {
    expect(toCivil('2027-03-07', 'GREGORIAN')).toBe('2027-03-07');
    expect(toCivil('2027-02-30', 'GREGORIAN')).toBeNull();
    const hijri = convertTyped('2027-03-07', 'GREGORIAN', 'HIJRI');
    expect(hijri).toMatch(/^1448-09-\d\d$/);
    expect(toCivil(hijri, 'HIJRI')).toBe('2027-03-07');
    expect(convertTyped(hijri, 'HIJRI', 'GREGORIAN')).toBe('2027-03-07');
    expect(convertTyped('oops', 'GREGORIAN', 'HIJRI')).toBe('oops');
  });

  it('checks required fields, order, length and the note', () => {
    expect(validateLeaveForm(EMPTY_LEAVE_FORM)).toEqual({
      leave_type_code: 'leave:form.required',
      start_date: 'leave:form.required',
      end_date: 'leave:form.required',
    });
    const base = { ...EMPTY_LEAVE_FORM, leave_type_code: 'ANNUAL', start_date: '2027-03-10', end_date: '2027-03-07' };
    expect(validateLeaveForm(base).end_date).toBe('leave:error.BEFORE_START_DATE');
    expect(validateLeaveForm({ ...base, end_date: '2028-04-01' }).end_date).toBe('leave:error.SPAN_TOO_LONG');
    expect(validateLeaveForm({ ...base, calendar: 'HIJRI', start_date: '1448-13-01' }).start_date).toBe('leave:form.hijriInvalid');
    expect(validateLeaveForm({ ...base, end_date: '2027-03-11', note: 'x'.repeat(501) }).note).toBe('leave:form.noteTooLong');
  });

  it('builds the request body in Gregorian whatever calendar was typed', () => {
    const hijri = { ...EMPTY_LEAVE_FORM, leave_type_code: 'ANNUAL', calendar: 'HIJRI' as const };
    const start = convertTyped('2027-03-07', 'GREGORIAN', 'HIJRI');
    const end = convertTyped('2027-03-11', 'GREGORIAN', 'HIJRI');
    expect(toLeaveRequestInput({ ...hijri, start_date: start, end_date: end, note: '  ' })).toEqual({
      leave_type_code: 'ANNUAL',
      start_date: '2027-03-07',
      end_date: '2027-03-11',
      note: null,
    });
    expect(toLeaveRequestInput({ ...hijri, start_date: start, end_date: end, note: 'x' }, 'emp-1')).toMatchObject({ employee_id: 'emp-1' });
  });

  it('maps server codes to messages and ignores unknown fields', () => {
    expect(
      serverFieldErrors(
        [
          { field: 'leave_type_code', code: 'INSUFFICIENT_BALANCE' },
          { field: 'start_date', code: 'WHATEVER' },
          { field: 'other', code: 'OVERLAPS' },
        ],
        ['leave_type_code', 'start_date'] as const,
      ),
    ).toEqual({ leave_type_code: 'leave:error.INSUFFICIENT_BALANCE', start_date: 'leave:form.invalid' });
  });

  it('offers enabled types, without those for the other gender', () => {
    const types = defaultLeaveTypes();
    types[6] = { ...types[6]!, enabled: false };
    const codes = (gender?: string) => requestableTypes(types, gender).map((t) => t.code);
    expect(codes('FEMALE')).not.toContain('PATERNITY');
    expect(codes('MALE')).toContain('PATERNITY');
    expect(codes()).not.toContain('EXAM');
  });

  it('records for one person by his gender; an unreadable record drops the one-gender types (u645-12)', () => {
    const types = defaultLeaveTypes();
    const codes = (gender: string | null | undefined) => typesForEmployee(types, gender).map((t) => t.code);
    expect(codes('MALE')).toContain('PATERNITY');
    expect(codes('MALE')).not.toContain('MATERNITY');
    expect(codes('FEMALE')).toContain('MATERNITY');
    expect(codes(undefined)).not.toContain('PATERNITY');
    expect(codes(undefined)).not.toContain('MATERNITY');
    expect(codes(undefined)).toContain('UNPAID');
  });
});

describe('months', () => {
  it('knows month ranges, days, shifts and weekdays', () => {
    expect(monthRange('2027-02')).toEqual({ from: '2027-02-01', to: '2027-02-28' });
    expect(monthRange('2026-12')).toEqual({ from: '2026-12-01', to: '2026-12-31' });
    expect(monthDays('2028-02')).toHaveLength(29);
    expect(shiftMonth('2026-12', 1)).toBe('2027-01');
    expect(shiftMonth('2027-01', -1)).toBe('2026-12');
    expect(shiftMonth('2027-01', -13)).toBe('2025-12');
    expect(weekday('2027-03-07')).toBe(0);
    expect(weekday('2026-12-11')).toBe(5);
  });

  it('groups the requests that touch a month by employee', () => {
    const request = (id: string, employee: string, start: string, end: string) =>
      ({ id, employee_id: employee, start_date: start, end_date: end }) as LeaveRequest;
    const rows = calendarRows(
      [
        request('1', 'b', '2026-11-28', '2026-12-02'),
        request('2', 'a', '2026-12-10', '2026-12-12'),
        request('3', 'a', '2027-01-01', '2027-01-03'),
        request('4', 'b', '2026-12-20', '2026-12-21'),
      ],
      '2026-12',
      (id) => (id === 'a' ? 'Ahmad' : 'Badr'),
    );
    expect(rows.map((r) => [r.name, r.requests.map((q) => q.id)])).toEqual([
      ['Ahmad', ['2']],
      ['Badr', ['1', '4']],
    ]);
  });
});

describe('leave types and holidays', () => {
  it('turns a type into its next version and back into a contract body', () => {
    const annual = defaultLeaveTypes()[0]!;
    const values = typeToVersionValues(annual, '2027-01-01');
    expect(values).toMatchObject({ effective_from: '2027-01-01', annual_days: '21', annual_days_after: '30', pay_percent: '100' });
    expect(validateTypeVersion(values)).toEqual({});
    expect(toTypeVersionInput({ ...values, annual_days: '25', pay_percent: '75' })).toMatchObject({
      annual_days: 25,
      annual_days_after: 30,
      threshold_years: 5,
      pay_bp: 7500,
      pay_tiers: null,
      gender: null,
    });
    expect(validateTypeVersion({ ...values, annual_days: '', pay_percent: '120', min_days: '9', max_days: '3' })).toEqual({
      annual_days: 'leave:form.required',
      pay_percent: 'leave:types.payRange',
      min_days: 'leave:error.GREATER_THAN_MAX',
    });
    const sick = typeToVersionValues(defaultLeaveTypes()[1]!, '2027-01-01');
    expect(toTypeVersionInput(sick).pay_tiers).toHaveLength(3);
    expect(toTypeVersionInput(sick).annual_days).toBeNull();
  });

  it('validates a holiday', () => {
    expect(validateHoliday({ holiday_date: '', code: 'eid', name_ar: '', name_en: 'Eid' })).toEqual({
      holiday_date: 'leave:form.required',
      code: 'leave:holidays.codeInvalid',
      name_ar: 'leave:form.required',
    });
    expect(validateHoliday({ holiday_date: '2027-03-10', code: 'EID_AL_FITR', name_ar: 'عيد الفطر', name_en: 'Eid' })).toEqual({});
  });
});

describe('private leave types (T-0247)', () => {
  const types = [
    { code: 'ANNUAL', name_ar: 'إجازة سنوية', name_en: 'Annual leave', private: false },
    { code: 'IDDAH', name_ar: 'إجازة عدة', name_en: 'Iddah leave', private: true },
    { code: 'DIALYSIS', name_ar: 'إجازة غسيل كلوي', name_en: 'Dialysis leave', private: true },
  ];
  const pickAr = (ar: string) => ar;
  const pickEn = (_ar: string, en: string) => en;

  it('reads the masked code as the plain word, loaded types or not', () => {
    expect(leaveTypeLabel('private', types, pickAr, 'إجازة')).toBe('إجازة');
    expect(leaveTypeLabel('private', [], pickEn, 'Leave')).toBe('Leave');
  });

  it('keeps the real name for the circle (and for any type it is shown)', () => {
    expect(leaveTypeLabel('IDDAH', types, pickAr, 'إجازة')).toBe('إجازة عدة');
    expect(leaveTypeLabel('ANNUAL', types, pickEn, 'Leave')).toBe('Annual leave');
  });

  it('leaves an unknown code as it is and gives nothing for no code', () => {
    expect(leaveTypeLabel('OTHER', types, pickEn, 'Leave')).toBe('OTHER');
    expect(leaveTypeLabel(null, types, pickEn, 'Leave')).toBe('');
    expect(leaveTypeLabel(undefined, types, pickEn, 'Leave')).toBe('');
  });

  it('folds the private types into one condition choice, as the facts carry them', () => {
    expect(leaveTypeChoices(types, { ar: 'إجازة', en: 'Leave' })).toEqual([
      { code: 'ANNUAL', label_ar: 'إجازة سنوية', label_en: 'Annual leave' },
      { code: 'private', label_ar: 'إجازة', label_en: 'Leave' },
    ]);
    expect(leaveTypeChoices(types.slice(0, 1), { ar: 'إجازة', en: 'Leave' })).toEqual([
      { code: 'ANNUAL', label_ar: 'إجازة سنوية', label_en: 'Annual leave' },
    ]);
  });
});
