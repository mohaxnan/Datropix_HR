import { describe, expect, it } from 'vitest';
import {
  companyHalfDayOf,
  halfDayRefusal,
  halfDayTypeRefusal,
  halfTimesKey,
  isDayPart,
  mayAllowHalfDays,
  offersHalfDay,
  requestX100,
  serverHalfDayTypeRefusal,
  takenX100,
} from './halfDayModel';
import { EMPTY_LEAVE_FORM, formRange, formatDaysX100, leaveFacts, toLeaveRequestInput, withHalfDay } from './leaveModel';

/** Half-day leave (T-0253 S3): what the screens work out themselves. */

describe('what a request takes', () => {
  it('reads the hundredths: half a day for a half, the whole days of an older answer', () => {
    expect(requestX100({ days: 1, days_x100: 50 })).toBe(50);
    expect(requestX100({ days: 3, days_x100: 300 })).toBe(300);
    expect(requestX100({ days: 3 })).toBe(300);
    expect(formatDaysX100(requestX100({ days: 1, days_x100: 50 }))).toBe('0.5');
    expect(formatDaysX100(250)).toBe('2.5');
  });

  it('the report reads the hundredths, not the whole days that drop the half (q865-5)', () => {
    expect(takenX100({ taken_in_period_days: 1, taken_in_period_x100: 150 })).toBe(150);
    expect(takenX100({ taken_in_period_days: 0, taken_in_period_x100: 50 })).toBe(50);
    expect(takenX100({ taken_in_period_days: 4 })).toBe(400);
  });
});

describe('when the form offers a half day', () => {
  it('for myself: what my own list says (the company switch and the type together)', () => {
    expect(offersHalfDay({ half_day: true }, null)).toBe(true);
    expect(offersHalfDay({ half_day: false, half_day_allowed: true }, true)).toBe(false);
  });

  it('for someone else: the type allows it, unless the company switch is known to be off', () => {
    expect(offersHalfDay({ half_day_allowed: true }, true)).toBe(true);
    expect(offersHalfDay({ half_day_allowed: true }, null)).toBe(true);
    expect(offersHalfDay({ half_day_allowed: true }, false)).toBe(false);
    expect(offersHalfDay({ half_day_allowed: false }, true)).toBe(false);
    expect(offersHalfDay({}, true)).toBe(false);
  });

  it('reads the company switch from the settings list', () => {
    expect(companyHalfDayOf([{ key: 'leave.half_day_enabled', value: true }])).toBe(true);
    expect(companyHalfDayOf([{ key: 'leave.half_day_enabled', value: false }])).toBe(false);
    expect(companyHalfDayOf([{ key: 'leave.request_max_past_days', value: 3 }])).toBeNull();
  });
});

describe('the request body', () => {
  const values = { ...EMPTY_LEAVE_FORM, leave_type_code: 'ANNUAL', start_date: '2027-03-07', end_date: '2027-03-10' };

  it('a half is one day: the end date follows the start, and `day_part` is sent', () => {
    const half = withHalfDay({ ...values, day_part: 'SECOND_HALF' });
    expect(formRange(half)).toEqual({ start: '2027-03-07', end: '2027-03-07' });
    expect(toLeaveRequestInput(half)).toEqual({
      leave_type_code: 'ANNUAL',
      start_date: '2027-03-07',
      end_date: '2027-03-07',
      note: null,
      day_part: 'SECOND_HALF',
    });
    // No end date typed at all: still one day.
    expect(formRange(withHalfDay({ ...values, end_date: '', day_part: 'FIRST_HALF' }))).toEqual({ start: '2027-03-07', end: '2027-03-07' });
  });

  it('whole days stay as typed and carry no `day_part`', () => {
    expect(withHalfDay(values)).toBe(values);
    expect(toLeaveRequestInput(values)).not.toHaveProperty('day_part');
  });
});

describe('the words', () => {
  it('names the next day for a night shift', () => {
    expect(halfTimesKey({ starts_next_day: false, ends_next_day: false })).toBe('half.times');
    expect(halfTimesKey({ starts_next_day: false, ends_next_day: true })).toBe('half.timesEndNextDay');
    expect(halfTimesKey({ starts_next_day: true, ends_next_day: true })).toBe('half.timesNextDay');
  });

  it('every refusal of `day_part` has its own sentence', () => {
    for (const code of [
      'HALF_DAY_DISABLED',
      'NOT_ALLOWED_FOR_TYPE',
      'NOT_ONE_DAY',
      'NO_SHIFT_THAT_DAY',
      'SHIFT_WITHOUT_FIXED_TIMES',
      'MORE_THAN_TWO_PERIODS',
      'NEEDS_FULL_PAY',
    ]) {
      expect(halfDayRefusal([{ field: 'day_part', code }])).toBe(`leave:error.${code}`);
    }
    expect(halfDayRefusal([{ field: 'day_part', code: 'SOMETHING_NEW' }])).toBe('leave:form.invalid');
    expect(halfDayRefusal([{ field: 'start_date', code: 'OVERLAPS' }])).toBeNull();
  });

  it('reads the half from the approval facts', () => {
    expect(leaveFacts({ leave_type_code: 'ANNUAL', days: 1, day_part: 'FIRST_HALF' })).toEqual({ leaveTypeCode: 'ANNUAL', days: 1, dayPart: 'FIRST_HALF' });
    expect(leaveFacts({ leave_type_code: 'ANNUAL', days: 5 }).dayPart).toBeNull();
    expect(leaveFacts({ leave_type_code: 'ANNUAL', days: 1, day_part: 'EVENING' }).dayPart).toBeNull();
    expect(isDayPart('SECOND_HALF')).toBe(true);
    expect(isDayPart('')).toBe(false);
  });
});

describe("the type's own switch", () => {
  const good = { allowed: true, tiered: false, event: false, paidInFull: true };

  it('mirrors the server: no event date, no pay tiers, paid in full', () => {
    expect(halfDayTypeRefusal(good)).toBeNull();
    expect(halfDayTypeRefusal({ ...good, event: true })).toBe('NOT_ALLOWED');
    expect(halfDayTypeRefusal({ ...good, tiered: true })).toBe('NOT_ALLOWED');
    expect(halfDayTypeRefusal({ ...good, paidInFull: false })).toBe('NEEDS_FULL_PAY');
    // Not ticked: nothing to refuse.
    expect(halfDayTypeRefusal({ allowed: false, tiered: true, event: true, paidInFull: false })).toBeNull();
  });

  it('only the annual leave and company types can allow it', () => {
    expect(mayAllowHalfDays({ code: 'ANNUAL', origin: 'STATUTORY' })).toBe(true);
    expect(mayAllowHalfDays({ code: 'annual' })).toBe(true);
    expect(mayAllowHalfDays({ code: 'co_training', origin: 'COMPANY' })).toBe(true);
    expect(mayAllowHalfDays({ code: 'SICK', origin: 'STATUTORY' })).toBe(false);
  });

  it("reads the server's refusal of the switch", () => {
    expect(serverHalfDayTypeRefusal([{ field: 'half_day_allowed', code: 'NEEDS_FULL_PAY' }])).toBe('NEEDS_FULL_PAY');
    expect(serverHalfDayTypeRefusal([{ field: 'half_day_allowed', code: 'NOT_ALLOWED' }])).toBe('NOT_ALLOWED');
    expect(serverHalfDayTypeRefusal([{ field: 'pay_bp', code: 'OUT_OF_RANGE' }])).toBeNull();
  });
});
