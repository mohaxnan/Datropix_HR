import { describe, expect, it } from 'vitest';
import type { ApiFailure } from '@/lib/apiResult';
import { readNewPatternQuery, readPatternPath } from './paths';
import {
  NO_ROSTER_FILTERS,
  type PatternForm,
  assignmentKind,
  cellKind,
  clock12,
  copyForm,
  datesBetween,
  effectivePeriods,
  endsNextDay,
  formToInput,
  inUseCount,
  newAssignForm,
  newPatternForm,
  overlapsOf,
  patternNotices,
  patternToForm,
  periodLength,
  periodsOverlap,
  readSavedFilters,
  refusalOf,
  rosterRange,
  saveFilters,
  selectionSummary,
  stepAnchor,
  toChangeInput,
  validateAssignForm,
  validatePatternForm,
} from './scheduleModel';
import type { ScheduleDay, WorkPattern } from './scheduleTypes';

const failure = (code: string, details: Array<{ field: string; code: string }> = []): ApiFailure => ({
  kind: code === 'FORBIDDEN' ? 'denied' : 'error',
  code,
  requestId: null,
  details,
});

/** A two-period retail day (9–1, 5–10) Sunday–Thursday: spec §11 check 1. */
function twoPeriodForm(): PatternForm {
  const form = newPatternForm('FIXED');
  form.name_ar = 'دوام الفترتين (مثال)';
  form.name_en = 'Split day (sample)';
  form.days[7] = {
    working: true,
    custom: false,
    periods: [
      { start: '09:00', end: '13:00', breakMinutes: '0' },
      { start: '17:00', end: '22:00', breakMinutes: '0' },
    ],
  };
  return form;
}

describe('roster dates', () => {
  it('starts weeks on Sunday and lists every date of a view', () => {
    // 2026-12-17 is a Thursday.
    expect(rosterRange('week', '2026-12-17')).toEqual({ from: '2026-12-13', to: '2026-12-19' });
    expect(rosterRange('two_weeks', '2026-12-13')).toEqual({ from: '2026-12-13', to: '2026-12-26' });
    expect(rosterRange('month', '2026-02-10')).toEqual({ from: '2026-02-01', to: '2026-02-28' });
    expect(datesBetween('2026-12-30', '2027-01-02')).toEqual(['2026-12-30', '2026-12-31', '2027-01-01', '2027-01-02']);
  });

  it('steps a week, two weeks or a month at a time', () => {
    expect(stepAnchor('week', '2026-12-17', 1)).toBe('2026-12-24');
    expect(stepAnchor('two_weeks', '2026-12-17', -1)).toBe('2026-12-03');
    expect(stepAnchor('month', '2026-12-17', 1)).toBe('2027-01-01');
    expect(stepAnchor('month', '2026-01-17', -1)).toBe('2025-12-01');
  });
});

describe('clock times', () => {
  it('shows a 12-hour clock with ص / م', () => {
    expect(clock12('08:00', 'ص', 'م')).toBe('8:00 ص');
    expect(clock12('17:30', 'ص', 'م')).toBe('5:30 م');
    expect(clock12('00:05', 'AM', 'PM')).toBe('12:05 AM');
    expect(clock12('12:00', 'AM', 'PM')).toBe('12:00 PM');
  });

  it('knows a period that ends the next day and its length', () => {
    expect(endsNextDay('22:00', '06:00')).toBe(true);
    expect(endsNextDay('08:00', '17:00')).toBe(false);
    expect(periodLength('22:00', '06:00')).toBe(480);
    expect(periodsOverlap([{ start: '09:00', end: '13:00', breakMinutes: '0' }, { start: '13:00', end: '17:00', breakMinutes: '0' }])).toBe(false);
    expect(periodsOverlap([{ start: '09:00', end: '13:00', breakMinutes: '0' }, { start: '12:00', end: '17:00', breakMinutes: '0' }])).toBe(true);
  });
});

describe('pattern form', () => {
  it('sends every working day with the first day\'s periods unless customized', () => {
    const form = twoPeriodForm();
    form.days[4] = { working: true, custom: true, periods: [{ start: '07:00', end: '15:00', breakMinutes: '30' }] };
    const body = formToInput(form);
    expect(body.kind).toBe('FIXED');
    expect(body.work_days).toBeNull();
    // Sunday–Thursday: 4 days × 2 periods + Thursday's own single period.
    expect(body.periods).toHaveLength(9);
    expect(body.periods!.filter((p) => p.weekday === 1)).toEqual([
      { weekday: 1, start_time: '09:00', end_time: '13:00', unpaid_break_minutes: 0 },
      { weekday: 1, start_time: '17:00', end_time: '22:00', unpaid_break_minutes: 0 },
    ]);
    expect(body.periods!.filter((p) => p.weekday === 4)).toEqual([{ weekday: 4, start_time: '07:00', end_time: '15:00', unpaid_break_minutes: 30 }]);
    expect(body.ramadan_periods).toEqual([]);
    expect(body.late_grace_minutes).toBe(15);
    expect(body.early_leave_grace_minutes).toBe(0);
    expect(body.late_counts_from).toBe('PERIOD_START');
    expect(body.daily_cap_minutes).toBe(600);
  });

  it('sends hours-only fields for an OPEN pattern and none of the FIXED ones', () => {
    const form = newPatternForm('OPEN');
    form.name_ar = 'ساعات مرنة';
    form.name_en = 'Flexible';
    form.open_required_hours = '7.5';
    const body = formToInput(form);
    expect(body).toMatchObject({ kind: 'OPEN', periods: null, open_mode: 'DAILY', open_required_minutes: 450, work_days: [1, 2, 3, 4, 7], ot_mode: 'AFTER_TARGET' });
    expect(body.late_grace_minutes).toBeNull();
  });

  it('finds overlaps, missing names and no working day', () => {
    const form = twoPeriodForm();
    form.name_en = '';
    form.days[7]!.periods[1] = { start: '12:00', end: '18:00', breakMinutes: '0' };
    const errors = validatePatternForm(form);
    expect(errors.name_en?.key).toBe('patterns.err.required');
    expect(errors['days.7.overlap']).toEqual({ key: 'patterns.err.overlap', values: { weekday: 7 } });
    const none = newPatternForm('FIXED');
    for (const day of [1, 2, 3, 4, 5, 6, 7]) none.days[day]!.working = false;
    expect(validatePatternForm(none).work_days?.key).toBe('patterns.err.noWorkDays');
  });

  it('refuses a cap above 10 hours and times off the 5-minute step', () => {
    const form = twoPeriodForm();
    form.daily_cap_hours = '11';
    form.days[7]!.periods[0]!.start = '09:03';
    const errors = validatePatternForm(form);
    expect(errors.daily_cap_hours?.key).toBe('patterns.err.range');
    expect(errors['days.7.0.start']?.key).toBe('patterns.err.time');
  });

  // T-0255: the save replaces the whole pattern; a field left out is reset by the server.
  it('keeps the flexible start and the check-out opening of a saved pattern, and of its copy', () => {
    const saved = {
      ...newPatternForm('FIXED'),
      id: 'p', code: 'P', kind: 'FIXED', note: null, periods: [{ weekday: 7, seq: 1, start_time: '08:00', end_time: '16:00', ends_next_day: false, unpaid_break_minutes: 0 }],
      ramadan_periods: [], has_ramadan_times: false, work_days: [7], check_in_closes_after: 240, flexible_start_minutes: 90, check_out_opens_before: 45, daily_cap_minutes: 600,
    } as unknown as WorkPattern;
    expect(formToInput(patternToForm(saved))).toMatchObject({ flexible_start_minutes: 90, check_out_opens_before: 45 });
    expect(formToInput(copyForm(saved, 'FIXED', { name_ar: 'أ', name_en: 'A' }))).toMatchObject({ flexible_start_minutes: 90, check_out_opens_before: 45 });
    // No limit is said by leaving the field out.
    expect(formToInput(patternToForm({ ...saved, check_out_opens_before: null }))).not.toHaveProperty('check_out_opens_before');
  });

  it('a flexible start needs one period on every day', () => {
    const form = { ...twoPeriodForm(), flexible_start_minutes: '30' };
    expect(validatePatternForm(form).flexible_start_minutes).toEqual({ key: 'error.ONE_PERIOD_ONLY' });
    expect(validatePatternForm({ ...form, flexible_start_minutes: '0' }).flexible_start_minutes).toBeUndefined();
  });

  it('round-trips a saved pattern; a day with other times is "customized"', () => {
    const saved = {
      id: 'p1',
      code: 'P1',
      name_ar: 'مكتبي',
      name_en: 'Office',
      kind: 'FIXED',
      color: 3,
      note: null,
      is_default: true,
      active: true,
      work_days: [1, 7],
      periods: [
        { weekday: 7, seq: 1, start_time: '08:00', end_time: '17:00', ends_next_day: false, unpaid_break_minutes: 60 },
        { weekday: 1, seq: 1, start_time: '10:00', end_time: '18:00', ends_next_day: false, unpaid_break_minutes: 60 },
      ],
      ramadan_periods: [],
      has_ramadan_times: false,
      late_grace_minutes: 10,
      early_leave_grace_minutes: 5,
      late_counts_from: 'AFTER_GRACE',
      check_in_opens_before: 60,
      check_in_closes_after: null,
      check_out_closes_after: 240,
      missing_out_rule: 'INCOMPLETE',
      open_mode: null,
      open_required_minutes: null,
      open_earliest: null,
      open_latest: null,
      ot_mode: 'AFTER_END',
      ot_min_minutes: 30,
      ot_needs_assignment: true,
      daily_cap_minutes: 600,
      applies_from: null,
      people_count: 4,
      warnings: [],
    } satisfies WorkPattern;
    const form = patternToForm(saved);
    expect(form.days[7]).toMatchObject({ working: true, custom: false });
    expect(form.days[1]).toMatchObject({ working: true, custom: true });
    expect(form.days[2]!.working).toBe(false);
    expect(effectivePeriods(form.days, 1)[0]!.start).toBe('10:00');
    expect(form.check_in_closes_after).toBe('');
    const body = formToInput(form, { applyFrom: '2026-12-14' });
    expect(body.check_in_closes_after).toBeNull();
    expect(body.apply_from).toBe('2026-12-14');
    expect(body.periods).toHaveLength(2);
    const copy = copyForm(saved, 'OPEN', { name_ar: 'نسخة', name_en: 'Copy' });
    expect(copy).toMatchObject({ kind: 'OPEN', is_default: false, name_ar: 'نسخة', ot_mode: 'AFTER_TARGET' });
  });
});

describe('labour-law notices (warnings, never blocking)', () => {
  it('flags a 13-hour span, an 8-hour day, a long period without a break and a week without rest', () => {
    const form = newPatternForm('FIXED');
    form.days[7] = { working: true, custom: false, periods: [{ start: '07:00', end: '20:00', breakMinutes: '0' }] };
    for (const day of [5, 6]) form.days[day]!.working = true;
    const codes = patternNotices(form).map((notice) => `${notice.code}:${notice.weekday ?? 'week'}`);
    expect(codes).toContain('SPAN_OVER_12:7');
    expect(codes).toContain('DAILY_OVER_8:7');
    expect(codes).toContain('NO_BREAK_5H:7');
    expect(codes).toContain('NO_REST_DAY:week');
    expect(codes).toContain('WEEKLY_OVER_48:week');
  });

  it('says nothing for an office day 8–5 with an hour break; Ramadan over 6 hours is flagged', () => {
    const form = newPatternForm('FIXED');
    expect(patternNotices(form)).toEqual([]);
    form.ramadanEnabled = true;
    // 8 h × 5 days = 40 h: over 6 a day and over 36 a week.
    form.ramadanDays[7] = { working: true, custom: false, periods: [{ start: '09:00', end: '17:00', breakMinutes: '0' }] };
    const codes = patternNotices(form).map((notice) => notice.code);
    expect(codes).toContain('RAMADAN_OVER_6');
    expect(codes).toContain('RAMADAN_WEEKLY_OVER_36');
  });
});

describe('roster cells', () => {
  const day = (patch: Partial<ScheduleDay>): ScheduleDay => ({
    date: '2026-12-14',
    source: 'STANDING',
    assignment_id: null,
    temporary: false,
    shift_id: 's1',
    pattern_name_ar: 'مكتبي',
    pattern_name_en: 'Office',
    color: 1,
    pattern_kind: 'FIXED',
    rest_day: false,
    periods: [],
    open_required_minutes: null,
    late_grace_minutes: 15,
    check_in_opens_before: 60,
    holiday: false,
    leave: false,
    leave_type_code: null,
    exempt: false,
    ramadan: false,
    note: null,
    draft: null,
    ...patch,
  });

  it('shows approved leave first, then holiday, exempt, rest, none, open, temporary, pattern', () => {
    expect(cellKind(day({ leave: true, holiday: true }))).toBe('leave');
    expect(cellKind(day({ holiday: true, exempt: true }))).toBe('holiday');
    expect(cellKind(day({ exempt: true }))).toBe('exempt');
    expect(cellKind(day({ rest_day: true }))).toBe('rest');
    expect(cellKind(day({ source: 'NONE', shift_id: null }))).toBe('none');
    expect(cellKind(day({ pattern_kind: 'OPEN' }))).toBe('open');
    expect(cellKind(day({ temporary: true }))).toBe('temp');
    expect(cellKind(day({}))).toBe('pattern');
  });

  it('sums a selection into its employees and date span', () => {
    expect(selectionSummary(['e1|2026-12-15', 'e2|2026-12-14', 'e1|2026-12-17'])).toEqual({ employeeIds: ['e1', 'e2'], from: '2026-12-14', to: '2026-12-17' });
    expect(selectionSummary([])).toBeNull();
  });

  it('remembers filters, and survives blocked or bad storage', () => {
    const store = new Map<string, string>();
    const storage = { getItem: (key: string) => store.get(key) ?? null, setItem: (key: string, value: string) => void store.set(key, value) };
    const unit = '11111111-1111-4111-8111-111111111111';
    saveFilters(storage, { ...NO_ROSTER_FILTERS, org_unit_id: unit, shift_id: 'not-a-uuid', work_location_id: unit, unassigned: true, group_by: 'WORK_LOCATION' });
    expect(readSavedFilters(storage)).toEqual({ ...NO_ROSTER_FILTERS, org_unit_id: unit, work_location_id: unit, unassigned: true, group_by: 'WORK_LOCATION' });
    const blocked = { getItem: () => { throw new Error('blocked'); }, setItem: () => { throw new Error('blocked'); } };
    expect(() => saveFilters(blocked, NO_ROSTER_FILTERS)).not.toThrow();
    expect(readSavedFilters(blocked)).toEqual(NO_ROSTER_FILTERS);
    expect(readSavedFilters({ getItem: () => '{oops' })).toEqual(NO_ROSTER_FILTERS);
    // Older saved filters (before T-0262) and odd values fall back to "no filter".
    expect(readSavedFilters({ getItem: () => JSON.stringify({ org_unit_id: unit, unassigned: 'yes', group_by: 'TEAM' }) })).toEqual({ ...NO_ROSTER_FILTERS, org_unit_id: unit });
  });
});

describe('refusals', () => {
  it('finds the specific refusal at the top or in the details', () => {
    expect(refusalOf(failure('CONFLICT', [{ field: 'from', code: 'PAYROLL_LOCKED' }]))).toBe('PAYROLL_LOCKED');
    expect(refusalOf(failure('FORBIDDEN', [{ field: 'from', code: 'PAST_DATE' }]))).toBe('PAST_DATE');
    expect(refusalOf(failure('IN_USE'))).toBe('IN_USE');
    expect(refusalOf(failure('INTERNAL'))).toBeNull();
  });

  it('reads overlaps and the people count of IN_USE', () => {
    expect(overlapsOf(failure('CONFLICT', [{ field: 'e1', code: 'OVERLAP_20261217_20261219' }, { field: 'x', code: 'OTHER' }]))).toEqual([
      { employeeId: 'e1', from: '2026-12-17', to: '2026-12-19' },
    ]);
    expect(inUseCount(failure('IN_USE', [{ field: 'people_count', code: '12' }]), 3)).toBe(12);
    expect(inUseCount(failure('IN_USE'), 3)).toBe(3);
  });
});

describe('assign form', () => {
  const today = '2026-12-13';

  it('needs an end date for temporary, a pattern, and a reason before today', () => {
    const form = newAssignForm({ from: today, kind: 'temporary' });
    const errors = validateAssignForm(form, { today, canChangePast: false, employeeCount: 2 });
    expect(errors.to?.key).toBe('assign.err.toRequired');
    expect(errors.shift_id?.key).toBe('assign.err.required');
    const past = { ...newAssignForm({ from: '2026-12-01' }), shift_id: 's1' };
    expect(validateAssignForm(past, { today, canChangePast: false, employeeCount: 1 }).from?.key).toBe('assign.err.past');
    expect(validateAssignForm(past, { today, canChangePast: true, employeeCount: 1 }).change_reason?.key).toBe('assign.err.reason');
    const long = { ...form, shift_id: 's1', to: '2028-01-01' };
    expect(validateAssignForm(long, { today, canChangePast: false, employeeCount: 1 }).to?.key).toBe('assign.err.tooLong');
  });

  it('maps the three kinds onto the contract (open + end date = temporary)', () => {
    const open = { ...newAssignForm({ from: today, kind: 'open' }), shift_id: 'o1' };
    expect(assignmentKind(open)).toBe('STANDING');
    expect(assignmentKind({ ...open, to: '2026-12-20' })).toBe('TEMPORARY');
    const unit = { ...newAssignForm({ from: today, kind: 'temporary' }), target: 'unit' as const, org_unit_id: 'u1', shift_id: 's1' };
    expect(toChangeInput(unit, { employeeIds: ['e1'], today })).toMatchObject({ kind: 'STANDING', org_unit_id: 'u1', employee_ids: null, weekdays: null });
  });

  it('sends custom times, rest days and chosen weekdays for a temporary change', () => {
    const custom = { ...newAssignForm({ from: today, to: '2026-12-31', kind: 'temporary' }), custom: true, allWeekdays: false, weekdays: [4, 7] };
    expect(toChangeInput(custom, { employeeIds: ['e1'], today, replaceOverlaps: true })).toMatchObject({
      kind: 'TEMPORARY',
      shift_id: null,
      custom_periods: [{ start_time: '08:00', end_time: '16:00', unpaid_break_minutes: 0 }],
      weekdays: [4, 7],
      replace_overlaps: true,
      change_reason: null,
    });
    const rest = newAssignForm({ from: today, to: today, kind: 'temporary', restDay: true });
    expect(validateAssignForm(rest, { today, canChangePast: false, employeeCount: 1 })).toEqual({});
    expect(toChangeInput(rest, { employeeIds: ['e1'], today })).toMatchObject({ rest_day: true, shift_id: null, custom_periods: null });
  });
});

describe('paths', () => {
  it('reads the editor path and the new-pattern query', () => {
    expect(readPatternPath('/admin/time/patterns/new')).toBe('new');
    expect(readPatternPath('/admin/time/patterns/0b8e6f5c-1d2a-4c3b-9e8f-7a6b5c4d3e2f/')).toBe('0b8e6f5c-1d2a-4c3b-9e8f-7a6b5c4d3e2f');
    expect(readPatternPath('/admin/time/patterns/x')).toBeNull();
    expect(readNewPatternQuery('?kind=OPEN&copy=bad')).toEqual({ kind: 'OPEN', copy: null });
    expect(readNewPatternQuery('?kind=zzz')).toEqual({ kind: 'FIXED', copy: null });
  });
});
