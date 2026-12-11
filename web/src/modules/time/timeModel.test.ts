import { describe, expect, it } from 'vitest';
import { readAttendanceQuery } from './paths';
import {
  EMPTY_SHIFT_FORM,
  boardBucket,
  countBuckets,
  csvCell,
  formatDuration,
  isOvernight,
  isoWeekday,
  monthWeeks,
  previewPunchFile,
  saudiDateOf,
  saudiTimeOf,
  serverFieldErrors,
  summaryCsv,
  toCorrectionInput,
  toSaudiInstant,
  toShiftInput,
  validateCorrectionForm,
  validatePunchForm,
  validateShiftForm,
} from './timeModel';
import { monthDays } from '@/modules/leave/leaveModel';

const TOTALS = {
  scheduled_days: 20,
  present_days: 18,
  absent_days: 2,
  leave_days: 1,
  holiday_days: 0,
  weekend_days: 8,
  not_scheduled_days: 0,
  late_days: 3,
  late_minutes: 75,
  early_leave_days: 1,
  early_leave_minutes: 20,
  worked_minutes: 9065,
  missing_punch_days: 1,
};

describe('Saudi time', () => {
  it('builds the +03:00 instant and reads the Saudi clock back', () => {
    const instant = toSaudiInstant('2026-12-10', '08:05');
    expect(instant).toBe('2026-12-10T08:05:00+03:00');
    expect(saudiTimeOf('2026-12-10T05:05:00Z')).toBe('08:05');
    expect(saudiDateOf('2026-12-10T22:30:00Z')).toBe('2026-12-11');
    expect(saudiTimeOf(new Date(instant).toISOString())).toBe('08:05');
  });

  it('formats worked minutes as H:MM', () => {
    expect(formatDuration(0)).toBe('0:00');
    expect(formatDuration(545)).toBe('9:05');
    expect(formatDuration(9065)).toBe('151:05');
  });

  it('knows ISO weekdays (1 = Monday … 7 = Sunday)', () => {
    expect(isoWeekday('2026-12-13')).toBe(7); // Sunday
    expect(isoWeekday('2026-12-14')).toBe(1);
    expect(isoWeekday('2026-12-18')).toBe(5); // Friday
  });
});

describe('shift form', () => {
  it('requires names, a code in the server format, valid times and work days', () => {
    const errors = validateShiftForm({ ...EMPTY_SHIFT_FORM, code: 'morning', grace_minutes: '300', work_days: [] });
    expect(errors).toEqual({
      code: 'time:form.codeFormat',
      name_ar: 'time:form.required',
      name_en: 'time:form.required',
      grace_minutes: 'time:form.graceRange',
      work_days: 'time:form.noWorkDays',
    });
    expect(validateShiftForm({ ...EMPTY_SHIFT_FORM, name_ar: 'أ', name_en: 'A', code: '', start_time: '09:00', end_time: '09:00' }, { editing: true })).toEqual({
      end_time: 'time:form.sameTimes',
    });
  });

  it('marks an end at or before the start as overnight, and sorts work days', () => {
    expect(isOvernight('22:00', '06:00')).toBe(true);
    expect(isOvernight('08:00', '17:00')).toBe(false);
    const input = toShiftInput({ ...EMPTY_SHIFT_FORM, code: ' NIGHT ', name_ar: ' ليلي ', name_en: 'Night', work_days: [7, 3, 1, 3] });
    expect(input).toMatchObject({ code: 'NIGHT', name_ar: 'ليلي', grace_minutes: 15, work_days: [1, 3, 7] });
  });
});

describe('punch + correction forms', () => {
  it('refuses a future punch day and a bad time', () => {
    expect(validatePunchForm({ employee_id: '', date: '2026-12-12', time: '25:00', direction: 'IN' }, '2026-12-11')).toEqual({
      employee_id: 'time:form.required',
      date: 'time:error.IN_THE_FUTURE',
      time: 'time:form.invalid',
    });
  });

  it('needs one of the times and a reason; a check-out before the check-in is the next day', () => {
    expect(validateCorrectionForm({ work_date: '2026-12-10', check_in: '', check_out: '', reason: ' ' }, '2026-12-11')).toEqual({
      check_in: 'time:form.oneTime',
      reason: 'time:form.required',
    });
    expect(toCorrectionInput({ work_date: '2026-12-10', check_in: '22:00', check_out: '06:10', reason: ' forgot ' }, 'e-1')).toEqual({
      work_date: '2026-12-10',
      check_in_at: '2026-12-10T22:00:00+03:00',
      check_out_at: '2026-12-11T06:10:00+03:00',
      reason: 'forgot',
      employee_id: 'e-1',
    });
    expect(toCorrectionInput({ work_date: '2026-12-10', check_in: '', check_out: '17:00', reason: 'x' })).toEqual({
      work_date: '2026-12-10',
      check_in_at: null,
      check_out_at: '2026-12-10T17:00:00+03:00',
      reason: 'x',
    });
  });

  it('maps server field errors (incl. aliases) to known messages', () => {
    expect(
      serverFieldErrors(
        [
          { field: 'check_out_at', code: 'BEFORE_CHECK_IN' },
          { field: 'work_date', code: 'SOMETHING_NEW' },
          { field: 'other', code: 'DUPLICATE' },
        ],
        ['work_date', 'check_in', 'check_out'] as const,
        { check_out_at: 'check_out' },
      ),
    ).toEqual({ check_out: 'time:error.BEFORE_CHECK_IN', work_date: 'time:form.invalid' });
  });
});

describe('punch file preview', () => {
  it('finds the separator and a header, and shows the first lines', () => {
    const preview = previewPunchFile('\uFEFFcode;time;type\r\nE1001;2026-12-10 07:58;IN\r\n\r\nE1001;2026-12-10 17:04;OUT\r\n');
    expect(preview).toMatchObject({ separator: ';', lineCount: 3, header: ['code', 'time', 'type'], problem: null });
    expect(preview.rows).toEqual([
      ['E1001', '2026-12-10 07:58', 'IN'],
      ['E1001', '2026-12-10 17:04', 'OUT'],
    ]);
  });

  it('reads tab files without a header and refuses empty ones', () => {
    expect(previewPunchFile('E1\t10/12/2026\t07:58\t0').header).toBeNull();
    expect(previewPunchFile('E1\t10/12/2026\t07:58\t0').separator).toBe('\t');
    expect(previewPunchFile('code,time,type\n').problem).toBe('EMPTY');
    expect(previewPunchFile('').problem).toBe('EMPTY');
  });
});

describe('month grid + board', () => {
  it('lays a month out in Sunday-first weeks', () => {
    const weeks = monthWeeks(monthDays('2026-12')); // 1 Dec 2026 is a Tuesday
    expect(weeks[0]).toEqual([null, null, '2026-12-01', '2026-12-02', '2026-12-03', '2026-12-04', '2026-12-05']);
    expect(weeks).toHaveLength(5);
    expect(weeks[4]).toEqual(['2026-12-27', '2026-12-28', '2026-12-29', '2026-12-30', '2026-12-31', null, null]);
  });

  it('puts each day in one board bucket', () => {
    expect(boardBucket({ status: 'PRESENT', late_minutes: 0 })).toBe('onTime');
    expect(boardBucket({ status: 'PRESENT', late_minutes: 20 })).toBe('late');
    expect(boardBucket({ status: 'HOLIDAY', late_minutes: 0 })).toBe('off');
    expect(
      countBuckets([
        { status: 'ABSENT', late_minutes: 0 },
        { status: 'ON_LEAVE', late_minutes: 0 },
        { status: 'PRESENT', late_minutes: 5 },
        { status: 'WEEKEND', late_minutes: 0 },
      ]),
    ).toEqual({ onTime: 0, late: 1, absent: 1, onLeave: 1, off: 1 });
  });
});

describe('summary CSV', () => {
  it('quotes, defuses formulas and starts with a BOM', () => {
    expect(csvCell('=SUM(A1)')).toBe("'=SUM(A1)");
    expect(csvCell('a,b')).toBe('"a,b"');
    expect(csvCell('say "hi"')).toBe('"say ""hi"""');
    expect(csvCell(-5)).toBe('-5');
    const csv = summaryCsv(['code', 'name', 'x'], [{ code: 'E1001', name: 'سارة، العتيبي', totals: TOTALS }]);
    expect(csv.startsWith('\uFEFF')).toBe(true);
    const lines = csv.slice(1).trim().split('\r\n');
    // The Arabic comma is not a separator: no quoting needed.
    expect(lines[1]).toBe('E1001,سارة، العتيبي,20,18,2,1,3,75,1,20,1,151:05');
  });
});

describe('attendance query', () => {
  it('keeps only a valid employee id and month', () => {
    expect(readAttendanceQuery('?employee=0c000000-0000-4000-8000-000000000001&month=2026-11')).toEqual({
      employee: '0c000000-0000-4000-8000-000000000001',
      month: '2026-11',
    });
    expect(readAttendanceQuery('?employee=../x&month=2026-13')).toEqual({ employee: null, month: null });
  });
});
