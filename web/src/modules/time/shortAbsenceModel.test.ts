import { timeResources } from '@datropix/i18n/time';
import { describe, expect, it } from 'vitest';
import { readShortAbsencesQuery, TIME_PATHS } from './paths';
import {
  PROBLEM_FIELD,
  REFUSALS,
  edgesOf,
  hoursOf,
  mayWithdraw,
  monthUse,
  readRefusal,
  readShortAbsenceFacts,
  validateShortAbsence,
} from './shortAbsenceModel';

const DATE = '2026-12-14';
const period = (from: string, to: string) => ({ starts_at: from, ends_at: to });
const DAY = [period('2026-12-14T08:00:00+03:00', '2026-12-14T17:00:00+03:00')];
const NIGHT = [period('2026-12-14T22:00:00+03:00', '2026-12-15T06:00:00+03:00')];
const OPEN = [period('2026-12-14T05:00:00+03:00', '2026-12-15T05:00:00+03:00')];
const values = (from: string, to: string) => ({ work_date: DATE, from, to, reason: 'x' });

describe('the typed hours of a work day', () => {
  it('stay on the day of a day shift, and an end before the start is an error, never the next night', () => {
    expect(hoursOf(values('15:00', '17:00'), DAY)).toEqual({ starts_at: '2026-12-14T15:00:00+03:00', ends_at: '2026-12-14T17:00:00+03:00' });
    expect(hoursOf(values('10:00', '09:00'), DAY)).toBeNull();
    expect(hoursOf(values('10:00', '10:00'), DAY)).toBeNull();
    expect(hoursOf(values('10:00', '09:00'), [])).toBeNull();
    expect(hoursOf(values('15:00', ''), DAY)).toBeNull();
  });

  it('cross midnight where the work does', () => {
    expect(hoursOf(values('23:00', '02:00'), NIGHT)).toEqual({ starts_at: '2026-12-14T23:00:00+03:00', ends_at: '2026-12-15T02:00:00+03:00' });
    // Both after midnight: the last hours of the night.
    expect(hoursOf(values('04:00', '06:00'), NIGHT)).toEqual({ starts_at: '2026-12-15T04:00:00+03:00', ends_at: '2026-12-15T06:00:00+03:00' });
    // Past the end of the night: the server cuts it to the work time.
    expect(hoursOf(values('05:00', '07:00'), NIGHT)?.ends_at).toBe('2026-12-15T07:00:00+03:00');
    const late = [period('2026-12-14T16:00:00+03:00', '2026-12-15T00:00:00+03:00')];
    expect(hoursOf(values('22:00', '00:00'), late)?.ends_at).toBe('2026-12-15T00:00:00+03:00');
  });

  it('without fixed times follow the window of the day', () => {
    expect(hoursOf(values('02:00', '04:00'), OPEN)).toEqual({ starts_at: '2026-12-15T02:00:00+03:00', ends_at: '2026-12-15T04:00:00+03:00' });
    expect(hoursOf(values('10:00', '09:00'), OPEN)).toBeNull();
    expect(edgesOf(OPEN)).toBeNull();
    expect(edgesOf([])).toBeNull();
  });

  it('know where the work begins and ends, over several periods', () => {
    const split = [period('2026-12-14T08:00:00+03:00', '2026-12-14T12:00:00+03:00'), period('2026-12-14T16:00:00+03:00', '2026-12-14T20:00:00+03:00')];
    expect(edgesOf(split)).toEqual({ from: '08:00', to: '20:00' });
  });
});

describe('the form and the answers of the server', () => {
  it('checks what it can know by itself', () => {
    const today = '2026-12-01';
    expect(validateShortAbsence({ work_date: '', from: '', to: '', reason: ' ' }, today, null)).toEqual({
      work_date: 'time:form.required',
      from: 'time:form.required',
      to: 'time:form.required',
      reason: 'time:form.required',
    });
    const hours = hoursOf(values('09:00', '10:00'), DAY);
    expect(validateShortAbsence(values('10:00', '09:00'), today, null)).toEqual({ to: 'time:short.refused.BEFORE_START' });
    expect(validateShortAbsence({ ...values('09:00', '10:00'), work_date: '2027-02-02' }, today, hours).work_date).toBe('time:short.refused.TOO_FAR_AHEAD');
    expect(validateShortAbsence({ ...values('09:00', '10:00'), work_date: '2027-02-01' }, today, hours)).toEqual({});
  });

  it('puts every refusal where it belongs, and has words for each in both languages', () => {
    expect(readRefusal([{ field: 'starts_at', code: 'OVERLAPS' }, { field: 'minutes', code: 'MONTHLY_LIMIT' }])).toEqual({
      errors: { from: 'time:short.refused.OVERLAPS' },
      general: ['time:short.refused.MONTHLY_LIMIT'],
    });
    expect(readRefusal([{ field: 'employee_id', code: 'NOT_LINKED' }]).general).toHaveLength(1);
    expect(readRefusal([{ field: 'request_type_code', code: 'NOT_FOUND' }])).toEqual({ errors: {}, general: [] });
    for (const locale of ['ar', 'en'] as const) {
      const words: Record<string, string> = timeResources[locale].short.refused;
      expect(Object.keys(words).sort()).toEqual([...REFUSALS].sort());
      for (const problem of Object.keys(PROBLEM_FIELD)) expect(words[problem]).toBeTruthy();
    }
  });

  it('counts the month: the limit itself is allowed', () => {
    expect(monthUse({ month_minutes: 120, limit_minutes: 240, minutes: 120 })).toEqual({ used: 120, limit: 240, left: 120, leftAfter: 0, over: 0 });
    expect(monthUse({ month_minutes: 180, limit_minutes: 240, minutes: 120 })).toMatchObject({ left: 60, leftAfter: 0, over: 60 });
    expect(monthUse({ month_minutes: 60, limit_minutes: null, minutes: 30 })).toEqual({ used: 60, limit: null, left: 0, leftAfter: null, over: 0 });
    // The company lowered the limit below what was asked for.
    expect(monthUse({ month_minutes: 300, limit_minutes: 240, minutes: null })).toMatchObject({ left: 0, over: 60 });
  });

  it('reads only facts that are what the server documents', () => {
    const facts = { work_date: '2026-12-14', from_time: '15:00', to_time: '25:00', minutes: '120', month_minutes: 300 };
    expect(readShortAbsenceFacts(facts)).toEqual({ work_date: '2026-12-14', from: '15:00', to: null, minutes: null, month_minutes: 300, limit_minutes: null });
    expect(readShortAbsenceFacts(null).work_date).toBeNull();
  });
});

describe('taking an approved one back', () => {
  const absence = { status: 'APPROVED' as const, employee_id: 'a', starts_at: '2026-12-14T12:00:00Z' };
  const before = Date.parse('2026-12-14T11:59:00Z');
  const after = Date.parse('2026-12-14T12:00:00Z');
  const all = { submits: true, manages: true };

  it('his own only before it begins, also for HR; anybody else by HR at any time', () => {
    expect(mayWithdraw(absence, { me: 'a', ...all }, before)).toBe(true);
    expect(mayWithdraw(absence, { me: 'a', ...all }, after)).toBe(false);
    expect(mayWithdraw(absence, { me: 'b', ...all }, after)).toBe(true);
    expect(mayWithdraw(absence, { me: 'b', submits: true, manages: false }, before)).toBe(false);
    // Who he is, is not known yet.
    expect(mayWithdraw(absence, { me: null, ...all }, before)).toBe(false);
    expect(mayWithdraw({ ...absence, status: 'PENDING' }, { me: 'b', ...all }, before)).toBe(false);
  });
});

it('the address keeps the employee, the day and the open form', () => {
  const employee = '70000000-0000-4000-8000-000000000001';
  const path = TIME_PATHS.shortAbsences({ employee, date: DATE, ask: true });
  expect(readShortAbsencesQuery(path.slice(path.indexOf('?')))).toEqual({ employee, date: DATE, ask: true });
  expect(readShortAbsencesQuery('?employee=x&date=2026-02-31')).toEqual({ employee: null, date: null, ask: false });
});
