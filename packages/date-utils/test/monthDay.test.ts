import { describe, expect, it } from 'vitest';

import { formatMonthDay, isMonthDay, lastDayEveryYear, parseMonthDay, withMonth } from '../src/index.ts';

describe('month-day (a day of every year)', () => {
  it('knows the last day every year has, February stopping at 28', () => {
    expect(lastDayEveryYear(1)).toBe(31);
    expect(lastDayEveryYear(2)).toBe(28);
    expect(lastDayEveryYear(4)).toBe(30);
    expect(lastDayEveryYear(12)).toBe(31);
    expect(lastDayEveryYear(0)).toBe(0);
    expect(lastDayEveryYear(13)).toBe(0);
  });

  it('parses MM-DD only for days every year has (as the server)', () => {
    expect(parseMonthDay('01-01')).toEqual({ month: 1, day: 1 });
    expect(parseMonthDay('07-01')).toEqual({ month: 7, day: 1 });
    expect(parseMonthDay('02-28')).toEqual({ month: 2, day: 28 });
    expect(parseMonthDay('02-29')).toBeNull();
    expect(parseMonthDay('04-31')).toBeNull();
    expect(parseMonthDay('13-01')).toBeNull();
    expect(parseMonthDay('00-10')).toBeNull();
    expect(parseMonthDay('1-1')).toBeNull();
    expect(parseMonthDay('2027-01-01')).toBeNull();
    expect(isMonthDay({ month: 6, day: 0 })).toBe(false);
  });

  it('writes MM-DD and keeps the day within a new month', () => {
    expect(formatMonthDay({ month: 7, day: 1 })).toBe('07-01');
    expect(formatMonthDay({ month: 12, day: 31 })).toBe('12-31');
    expect(withMonth({ month: 1, day: 31 }, 2)).toEqual({ month: 2, day: 28 });
    expect(withMonth({ month: 3, day: 31 }, 4)).toEqual({ month: 4, day: 30 });
    expect(withMonth({ month: 3, day: 15 }, 9)).toEqual({ month: 9, day: 15 });
  });
});
