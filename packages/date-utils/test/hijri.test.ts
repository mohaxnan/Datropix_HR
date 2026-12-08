import { describe, expect, it } from 'vitest';

import {
  civilDateToHijri,
  formatHijriParts,
  hijriMonthLength,
  hijriToCivilDate,
  isExistingHijriDate,
  parseHijriDate,
} from '../src/index.ts';

/**
 * Known Umm al-Qura ↔ Gregorian pairs. Each is a day the Saudi calendar made public
 * (start of the Hijri year, Ramadan, Shawwal) and matches the official Umm al-Qura calendar
 * (ummulqura.org.sa). They also pin the range edges of the ICU table.
 */
const KNOWN_PAIRS: ReadonlyArray<{ gregorian: string; hijri: string; what: string }> = [
  { gregorian: '1882-11-12', hijri: '1300-01-01', what: 'first day of the Umm al-Qura table' },
  { gregorian: '1999-04-17', hijri: '1420-01-01', what: '1 Muharram 1420' },
  { gregorian: '2018-09-11', hijri: '1440-01-01', what: '1 Muharram 1440' },
  { gregorian: '2023-07-19', hijri: '1445-01-01', what: '1 Muharram 1445' },
  { gregorian: '2024-03-11', hijri: '1445-09-01', what: '1 Ramadan 1445' },
  { gregorian: '2024-04-10', hijri: '1445-10-01', what: '1 Shawwal 1445 (Eid al-Fitr)' },
  { gregorian: '2024-07-07', hijri: '1446-01-01', what: '1 Muharram 1446' },
  { gregorian: '2025-03-01', hijri: '1446-09-01', what: '1 Ramadan 1446' },
  { gregorian: '2025-06-26', hijri: '1447-01-01', what: '1 Muharram 1447' },
  { gregorian: '2026-12-03', hijri: '1448-06-23', what: 'design-system.md §4 example day' },
  { gregorian: '2174-11-25', hijri: '1600-12-30', what: 'last day of the Umm al-Qura table' },
];

describe('Umm al-Qura conversion', () => {
  it.each(KNOWN_PAIRS)('$gregorian ↔ $hijri ($what)', ({ gregorian, hijri }) => {
    expect(formatHijriParts(civilDateToHijri(gregorian))).toBe(hijri);
    expect(hijriToCivilDate(hijri)).toBe(gregorian);
  });

  it('round-trips every day of a full Hijri year without gaps or repeats', () => {
    let previous = hijriToCivilDate('1447-01-01');
    for (let month = 1; month <= 12; month += 1) {
      const length = hijriMonthLength(1447, month);
      for (let day = 1; day <= length; day += 1) {
        const hijri = formatHijriParts({ year: 1447, month, day });
        const gregorian = hijriToCivilDate(hijri);
        expect(formatHijriParts(civilDateToHijri(gregorian))).toBe(hijri);
        if (hijri !== '1447-01-01') {
          expect(Date.parse(gregorian) - Date.parse(previous)).toBe(86_400_000);
        }
        previous = gregorian;
      }
    }
  });

  it('a Hijri year has 354 or 355 days', () => {
    for (const year of [1300, 1420, 1446, 1447, 1600]) {
      let days = 0;
      for (let month = 1; month <= 12; month += 1) days += hijriMonthLength(year, month);
      expect([354, 355]).toContain(days);
    }
  });

  it('refuses dates outside the Umm al-Qura table instead of guessing', () => {
    expect(() => civilDateToHijri('1882-11-11')).toThrow(RangeError);
    expect(() => civilDateToHijri('2174-11-26')).toThrow(RangeError);
    expect(() => hijriToCivilDate('1299-12-29')).toThrow(RangeError);
    expect(() => hijriToCivilDate('1601-01-01')).toThrow(RangeError);
    expect(() => hijriMonthLength(1601, 1)).toThrow(RangeError);
  });

  it('refuses day 30 of a 29-day month when converting', () => {
    // 1445-09 (Ramadan 1445) has 30 days; 1445-10 (Shawwal) has 29 in Umm al-Qura.
    expect(hijriMonthLength(1445, 9)).toBe(30);
    expect(hijriMonthLength(1445, 10)).toBe(29);
    expect(() => hijriToCivilDate('1445-10-30')).toThrow(RangeError);
    expect(isExistingHijriDate('1445-10-30')).toBe(false);
    expect(isExistingHijriDate('1445-09-30')).toBe(true);
  });

  it('rejects invalid civil dates', () => {
    for (const bad of ['2025-02-29', '2024-13-01', '2024-1-01', '2024-01-01T00:00:00Z', '']) {
      expect(() => civilDateToHijri(bad)).toThrow(RangeError);
    }
  });
});

describe('parseHijriDate (as written on a document)', () => {
  it('accepts the contract shape inside the supported range, including day 30', () => {
    expect(parseHijriDate('1448-09-23')).toEqual({ year: 1448, month: 9, day: 23 });
    expect(parseHijriDate('1445-10-30')).toEqual({ year: 1445, month: 10, day: 30 });
  });

  it.each(['1448-13-01', '1448-00-10', '1448-01-31', '1448-1-1', '1299-12-01', '1601-01-01', '١٤٤٨-٠٩-٢٣', 'x'])(
    'rejects %s',
    (bad) => {
      expect(parseHijriDate(bad)).toBeNull();
    },
  );
});
