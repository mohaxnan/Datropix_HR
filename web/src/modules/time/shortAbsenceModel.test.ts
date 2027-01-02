import { timeResources } from '@datropix/i18n/time';
import { describe, expect, it } from 'vitest';
import { readShortAbsencesQuery, TIME_PATHS } from './paths';
import {
  DAY_FIGURES,
  EXCUSE_PROBLEM_PLACE,
  PROBLEM_FIELD,
  REASON_KINDS,
  REFUSALS,
  edgesOf,
  excuseProblemKey,
  figureRows,
  hoursOf,
  leftOfLimit,
  mayWithdraw,
  monthUse,
  readRefusal,
  readShortAbsenceFacts,
  remainingLimits,
  staysAbsent,
  validateShortAbsence,
  wholeDayProblem,
  WHOLE_REFUSALS,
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
      policy: null,
    });
    expect(readRefusal([{ field: 'employee_id', code: 'NOT_LINKED' }]).general).toHaveLength(1);
    expect(readRefusal([{ field: 'request_type_code', code: 'NOT_FOUND' }])).toEqual({ errors: {}, general: [], policy: null });
    for (const locale of ['ar', 'en'] as const) {
      const words: Record<string, string> = timeResources[locale].short.refused;
      expect(Object.keys(words).sort()).toEqual([...REFUSALS].sort());
      for (const problem of Object.keys(PROBLEM_FIELD)) expect(words[problem]).toBeTruthy();
    }
  });

  it('the whole day needs no times, and what the server says about them gets its own sentence (T-0237)', () => {
    expect(validateShortAbsence(values('', ''), '2026-12-01', null, true)).toEqual({});
    expect(readRefusal([{ field: 'starts_at', code: 'OVERLAPS' }], true)).toEqual({ errors: {}, general: ['time:short.wholeRefused.OVERLAPS'], policy: null });
    expect(readRefusal([{ field: 'starts_at', code: 'KIND_NOT_ALLOWED' }], true).policy).toBe('KIND_NOT_ALLOWED');
    expect(wholeDayProblem('NOT_A_WORK_DAY')).toBe('short.wholeRefused.NOT_A_WORK_DAY');
    expect(wholeDayProblem('MONTHLY_LIMIT')).toBeNull();
    for (const locale of ['ar', 'en'] as const) expect(Object.keys(timeResources[locale].short.wholeRefused).sort()).toEqual([...WHOLE_REFUSALS].sort());
  });

  it('keeps a refusal of the excuse policy apart: it is said with what is left, not as a field error', () => {
    expect(readRefusal([{ field: 'minutes', code: 'OVER_MONTHLY_MINUTES' }])).toEqual({ errors: {}, general: [], policy: 'OVER_MONTHLY_MINUTES' });
    expect(readRefusal([{ field: 'reason_kind', code: 'OVER_MONTHLY_REQUESTS' }]).policy).toBe('OVER_MONTHLY_REQUESTS');
    expect(readRefusal([{ field: 'work_date', code: 'TOO_FAR_BACK' }])).toEqual({ errors: {}, general: [], policy: 'TOO_FAR_BACK' });
    expect(EXCUSE_PROBLEM_PLACE.TOO_FAR_BACK).toBe('work_date');
    expect(EXCUSE_PROBLEM_PLACE.KIND_NOT_ALLOWED).toBe('from');
    expect(EXCUSE_PROBLEM_PLACE.REASON_NOT_ALLOWED).toBe('reason_kind');
  });

  it('says what is left of the limit a refusal is about, never below zero, and nothing for a refusal that is no limit', () => {
    const remaining = { monthly_requests: 0, monthly_minutes: 45, daily_minutes: null };
    expect(leftOfLimit('OVER_MONTHLY_MINUTES', remaining)).toEqual({ unit: 'minutes', value: 45 });
    expect(leftOfLimit('OVER_MONTHLY_REQUESTS', remaining)).toEqual({ unit: 'requests', value: 0 });
    expect(leftOfLimit('OVER_DAILY_MINUTES', remaining)).toBeNull();
    expect(leftOfLimit('OVER_DAILY_MINUTES', { ...remaining, daily_minutes: -10 })).toEqual({ unit: 'minutes', value: 0 });
    expect(leftOfLimit('REASON_NOT_ALLOWED', remaining)).toBeNull();
    expect(leftOfLimit('OVER_MONTHLY_MINUTES', null)).toBeNull();
    expect(remainingLimits(remaining)).toEqual([
      { limit: 'monthly_requests', unit: 'requests', value: 0 },
      { limit: 'monthly_minutes', unit: 'minutes', value: 45 },
    ]);
    expect(remainingLimits({ monthly_requests: null, monthly_minutes: null, daily_minutes: null })).toEqual([]);
  });

  it('has words in both languages for every policy refusal, what is left of each limit, each kind and each figure', () => {
    for (const locale of ['ar', 'en'] as const) {
      const { policy, reasonKind, figures, kind } = timeResources[locale].short;
      expect(Object.keys(policy.problem).sort()).toEqual(Object.keys(EXCUSE_PROBLEM_PLACE).sort());
      for (const limit of ['OVER_DAILY_MINUTES', 'OVER_MONTHLY_REQUESTS', 'OVER_MONTHLY_MINUTES'] as const) {
        expect(policy.leftNow[limit]).toMatch(limit === 'OVER_MONTHLY_REQUESTS' ? /\{\{n\}\}/ : /\{\{value\}\}/);
        expect(policy.nothingLeft[limit]).toBeTruthy();
      }
      expect(Object.keys(reasonKind).sort()).toEqual([...REASON_KINDS].sort());
      expect(Object.keys(kind).sort()).toEqual(['EARLY_LEAVE', 'FULL_DAY', 'LATE_ARRIVAL', 'MID_DAY']);
      const words: Record<string, string> = figures;
      for (const key of ['late', 'early', 'short', 'allowed', 'deducted', 'absent', 'notOver', 'monthExcuse', 'monthLate']) expect(words[key]).toBeTruthy();
    }
    // The Arabic strings are Arabic.
    const arabic = timeResources.ar.short;
    for (const text of [...Object.values(arabic.policy.problem), ...Object.values(arabic.policy.leftNow), arabic.figures.title, arabic.reasonKind.PERSONAL]) {
      expect(text).toMatch(/[\u0600-\u06FF]/);
    }
  });

  it('names the part of the day a refusal is about; every other refusal, and an unknown part, keep their own sentence (u878-1)', () => {
    expect(excuseProblemKey('KIND_NOT_ALLOWED', 'LATE_ARRIVAL')).toBe('short.policy.kindNotAllowed.LATE_ARRIVAL');
    expect(excuseProblemKey('KIND_NOT_ALLOWED', 'EARLY_LEAVE')).toBe('short.policy.kindNotAllowed.EARLY_LEAVE');
    expect(excuseProblemKey('KIND_NOT_ALLOWED', 'MID_DAY')).toBe('short.policy.kindNotAllowed.MID_DAY');
    expect(excuseProblemKey('KIND_NOT_ALLOWED', 'FULL_DAY')).toBe('short.policy.kindNotAllowed.FULL_DAY');
    for (const unknown of [null, undefined] as const) expect(excuseProblemKey('KIND_NOT_ALLOWED', unknown)).toBe('short.policy.problem.KIND_NOT_ALLOWED');
    expect(excuseProblemKey('OVER_MONTHLY_MINUTES', 'LATE_ARRIVAL')).toBe('short.policy.problem.OVER_MONTHLY_MINUTES');
    for (const locale of ['ar', 'en'] as const) {
      const { policy, form, limit } = timeResources[locale].short;
      expect(Object.keys(policy.kindNotAllowed).sort()).toEqual(['EARLY_LEAVE', 'FULL_DAY', 'LATE_ARRIVAL', 'MID_DAY']);
      // u878-2: the policy has one name in every sentence about it.
      const name = locale === 'ar' ? /سياسة الاستئذان/ : /excuse policy/;
      const sentences = [...Object.values(policy.problem), ...Object.values(policy.kindNotAllowed), form.reasonKindHint];
      for (const text of sentences) expect(text).toMatch(locale === 'ar' ? /سياسة استئذان|سياسة الاستئذان/ : /excuse policy/i);
      for (const text of Object.values(policy.kindNotAllowed)) expect(text).toMatch(name);
      expect(JSON.stringify(timeResources[locale].short)).not.toMatch(locale === 'ar' ? /سياسة الحضور/ : /attendance policy/i);
      // u878-4: the two limits say whose they are.
      expect([limit.left, limit.leftAfter].every((text) => (locale === 'ar' ? /حد الشركة/ : /company's limit/).test(text))).toBe(true);
      expect(policy.before).toMatch(locale === 'ar' ? /حدود السياسة/ : /policy's limits/);
    }
    for (const text of Object.values(timeResources.ar.short.policy.kindNotAllowed)) expect(text).toMatch(/[\u0600-\u06FF]/);
  });

  it('lays the day out before and after an approval; a day that is not over has no figures', () => {
    const day = (late: number, allowed: number, absent = false) => ({
      absent,
      late_minutes: late,
      early_leave_minutes: 0,
      short_minutes: 0,
      allowed_minutes: allowed,
      deducted_minutes: late,
    });
    const rows = figureRows({ before: day(90, 0), after: day(0, 90) });
    expect(rows?.map((row) => row.figure)).toEqual([...DAY_FIGURES]);
    expect(rows?.[0]).toEqual({ figure: 'late_minutes', before: 90, after: 0 });
    expect(rows?.find((row) => row.figure === 'allowed_minutes')).toEqual({ figure: 'allowed_minutes', before: 0, after: 90 });
    expect(rows?.find((row) => row.figure === 'deducted_minutes')).toEqual({ figure: 'deducted_minutes', before: 90, after: 0 });
    expect(figureRows({ before: null, after: null })).toBeNull();
    expect(staysAbsent({ after: day(0, 60, true) })).toBe(true);
    expect(staysAbsent({ after: null })).toBe(false);
  });

  it('counts the month: the limit itself is allowed', () => {
    expect(monthUse({ month_minutes: 120, limit_minutes: 240, minutes: 120 })).toEqual({ used: 120, limit: 240, rest: 120, restAfter: 0, over: 0 });
    expect(monthUse({ month_minutes: 180, limit_minutes: 240, minutes: 120 })).toMatchObject({ rest: 60, restAfter: 0, over: 60 });
    expect(monthUse({ month_minutes: 60, limit_minutes: null, minutes: 30 })).toEqual({ used: 60, limit: null, rest: 0, restAfter: null, over: 0 });
    // The company lowered the limit below what was asked for.
    expect(monthUse({ month_minutes: 300, limit_minutes: 240, minutes: null })).toMatchObject({ rest: 0, over: 60 });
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
