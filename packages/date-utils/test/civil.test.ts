import { describe, expect, it } from 'vitest';

import { addDays, daysBetween, instantToCivilDate, isCivilDate, parseCivilDate, todayCivilDate } from '../src/index.ts';

describe('civil dates', () => {
  it('parses only real Gregorian days in YYYY-MM-DD', () => {
    expect(parseCivilDate('2024-02-29')).toEqual({ year: 2024, month: 2, day: 29 });
    expect(isCivilDate('2025-02-29')).toBe(false);
    expect(isCivilDate('2027-03-01')).toBe(true);
    expect(isCivilDate('2027-3-1')).toBe(false);
    expect(isCivilDate('2027-03-01T00:00:00Z')).toBe(false);
    expect(isCivilDate('0000-01-01')).toBe(false);
  });

  it('adds days across month, year and leap-day boundaries', () => {
    expect(addDays('2024-02-28', 1)).toBe('2024-02-29');
    expect(addDays('2024-02-29', 1)).toBe('2024-03-01');
    expect(addDays('2026-12-31', 1)).toBe('2027-01-01');
    expect(addDays('2027-01-01', -1)).toBe('2026-12-31');
  });

  it('counts whole days between two civil dates', () => {
    expect(daysBetween('2026-12-11', '2026-12-11')).toBe(0);
    expect(daysBetween('2026-12-11', '2027-02-09')).toBe(60);
    expect(daysBetween('2026-12-11', '2026-12-01')).toBe(-10);
    expect(daysBetween('2024-02-28', '2024-03-01')).toBe(2);
  });

  it('finds the Saudi civil day of a UTC instant (UTC+3, no daylight saving)', () => {
    expect(instantToCivilDate('2026-12-07T20:59:59.999Z')).toBe('2026-12-07');
    expect(instantToCivilDate('2026-12-07T21:00:00.000Z')).toBe('2026-12-08');
    expect(instantToCivilDate('2026-12-07T21:00:00.000Z', 'UTC')).toBe('2026-12-07');
    expect(todayCivilDate('Asia/Riyadh', new Date('2026-12-31T22:00:00.000Z'))).toBe('2027-01-01');
  });

  it('rejects an invalid instant', () => {
    expect(() => instantToCivilDate('not a date')).toThrow(RangeError);
  });
});
