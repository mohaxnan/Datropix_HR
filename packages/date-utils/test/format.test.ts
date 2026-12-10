import { describe, expect, it } from 'vitest';

import { formatCivilDate, formatHijriDate, formatInstant, formatRecordedDate } from '../src/index.ts';

describe('formatCivilDate', () => {
  it('matches the design-system example (Hijri · Gregorian, Western digits)', () => {
    expect(formatCivilDate('2026-12-03', { locale: 'ar' })).toBe('23 جمادى الآخرة 1448 · 03 ديسمبر 2026');
    expect(formatCivilDate('2026-12-03', { locale: 'en' })).toBe('23 Jumada II 1448 · 03 Dec 2026');
  });

  it('shows one calendar with its era mark when the user chose one', () => {
    expect(formatCivilDate('2026-12-03', { locale: 'ar', calendar: 'hijri' })).toBe('23 جمادى الآخرة 1448 هـ');
    expect(formatCivilDate('2026-12-03', { locale: 'en', calendar: 'hijri' })).toBe('23 Jumada II 1448 AH');
    expect(formatCivilDate('2026-12-03', { locale: 'ar', calendar: 'gregorian' })).toBe('03 ديسمبر 2026');
    expect(formatCivilDate('2026-12-03', { locale: 'en', calendar: 'gregorian' })).toBe('03 Dec 2026');
  });

  it('uses Arabic-Indic digits only when the tenant chose them', () => {
    expect(formatCivilDate('2026-12-03', { locale: 'ar', numerals: 'arab' })).toBe(
      '٢٣ جمادى الآخرة ١٤٤٨ · ٠٣ ديسمبر ٢٠٢٦',
    );
  });

  it('does not shift the day in any host time zone (civil dates are formatted in UTC)', () => {
    expect(formatCivilDate('2027-01-01', { locale: 'en', calendar: 'gregorian' })).toBe('01 Jan 2027');
  });

  it('falls back to Gregorian only outside the Umm al-Qura table', () => {
    expect(formatCivilDate('1880-01-01', { locale: 'en' })).toBe('01 Jan 1880');
  });
});

describe('formatRecordedDate', () => {
  it('shows the Hijri value AS WRITTEN on the document, not a conversion', () => {
    // The document says 30 Shawwal 1445; Umm al-Qura has only 29 days that month. Shown as written.
    const recorded = { gregorian: '2024-05-09', hijri: '1445-10-30', calendar_source: 'HIJRI' } as const;
    expect(formatRecordedDate(recorded, { locale: 'ar', calendar: 'hijri' })).toBe('30 شوال 1445 هـ');
    expect(formatRecordedDate(recorded, { locale: 'en' })).toBe('30 Shawwal 1445 · 09 May 2024');
  });

  it('computes Hijri from the Gregorian value when the source was Gregorian', () => {
    const recorded = { gregorian: '2026-12-03', hijri: null, calendar_source: 'GREGORIAN' } as const;
    expect(formatRecordedDate(recorded, { locale: 'en' })).toBe('23 Jumada II 1448 · 03 Dec 2026');
  });

  it('shows Gregorian when the user chose Gregorian, even for a Hijri source', () => {
    const recorded = { gregorian: '2027-03-01', hijri: '1448-09-23', calendar_source: 'HIJRI' } as const;
    expect(formatRecordedDate(recorded, { locale: 'en', calendar: 'gregorian' })).toBe('01 Mar 2027');
  });
});

describe('formatHijriDate', () => {
  it('formats a contract HijriDate string with its era', () => {
    expect(formatHijriDate('1448-09-23', { locale: 'ar' })).toBe('23 رمضان 1448 هـ');
    expect(() => formatHijriDate('1448-13-01', { locale: 'ar' })).toThrow(RangeError);
  });
});

describe('formatInstant', () => {
  it('shows the instant in Saudi time with the day of that zone', () => {
    // 21:30 UTC on 7 Dec = 00:30 on 8 Dec in Riyadh.
    expect(formatInstant('2026-12-07T21:30:00.000Z', { locale: 'en', calendar: 'gregorian' })).toBe(
      '08 Dec 2026, 00:30',
    );
    expect(formatInstant('2026-12-03T09:05:00.000Z', { locale: 'ar', calendar: 'gregorian' })).toBe(
      '03 ديسمبر 2026، 12:05 م',
    );
  });

  it('adds seconds on request', () => {
    expect(
      formatInstant('2026-12-07T21:30:45.000Z', { locale: 'en', calendar: 'gregorian', withSeconds: true }),
    ).toBe('08 Dec 2026, 00:30:45');
  });
});
