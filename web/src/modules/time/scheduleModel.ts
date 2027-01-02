import { addDays, daysBetween, parseCivilDate } from '@datropix/date-utils';
import type { ApiFailure } from '@/lib/apiResult';
import { ISO_WEEK_ORDER, isoWeekday } from './timeModel';
import type {
  CustomPeriodInput,
  LateCountsFrom,
  MissingOutRule,
  OpenMode,
  OvertimeMode,
  PatternKind,
  PatternPeriod,
  PatternPeriodInput,
  PatternWarning,
  PatternWarningCode,
  RosterChangeInput,
  ScheduleDay,
  ShiftAssignmentKind,
  WorkPattern,
  WorkPatternInput,
} from './scheduleTypes';

/**
 * Pure helpers of the shifts & roster screens (no React): dates of a roster range, clock times, the
 * work-pattern form ↔ contract, the labour-law notices computed while typing (the server sends the same
 * codes back on save), roster cells, the assign form and refusal codes. Spec ux/07-shifts-roster.md.
 */

/** A translatable message: an i18n key of the `schedule` namespace + values (`weekday` = ISO weekday). */
export interface Message {
  key: string;
  values?: Record<string, string | number>;
}
export type FormErrors = Record<string, Message>;

// --- dates ---------------------------------------------------------------------------------------

/** ISO weekdays in Saudi week order (Sunday first). */
export const SAUDI_WEEK: readonly number[] = ISO_WEEK_ORDER;
/** Saudi default weekly rest (Friday + Saturday) until the tenant setting reaches the web. */
export const DEFAULT_REST_DAYS: readonly number[] = [5, 6];

export { isoWeekday };

/** The Sunday on or before a date (Saudi week start). */
export function weekStart(civilDate: string): string {
  return addDays(civilDate, -(isoWeekday(civilDate) % 7));
}

export type RosterView = 'week' | 'two_weeks' | 'month';
export const ROSTER_VIEWS: readonly RosterView[] = ['week', 'two_weeks', 'month'];

function monthStart(civilDate: string): string {
  return `${civilDate.slice(0, 7)}-01`;
}

function monthEnd(civilDate: string): string {
  const parts = parseCivilDate(civilDate)!;
  const last = new Date(Date.UTC(parts.year, parts.month, 0)).getUTCDate();
  return `${civilDate.slice(0, 7)}-${String(last).padStart(2, '0')}`;
}

/** The dates a roster view shows around `anchor` (≤ 31 days, inside the API's 62-day limit). */
export function rosterRange(view: RosterView, anchor: string): { from: string; to: string } {
  if (view === 'month') return { from: monthStart(anchor), to: monthEnd(anchor) };
  const from = weekStart(anchor);
  return { from, to: addDays(from, view === 'week' ? 6 : 13) };
}

/** The anchor of the previous (-1) / next (+1) period of a view. */
export function stepAnchor(view: RosterView, anchor: string, direction: 1 | -1): string {
  if (view === 'month') {
    const parts = parseCivilDate(anchor)!;
    const index = parts.year * 12 + (parts.month - 1) + direction;
    return `${Math.floor(index / 12)}-${String((index % 12) + 1).padStart(2, '0')}-01`;
  }
  return addDays(anchor, direction * (view === 'week' ? 7 : 14));
}

/** Every date from `from` to `to`, inclusive. */
export function datesBetween(from: string, to: string): string[] {
  const count = daysBetween(from, to);
  return Array.from({ length: Math.max(0, count + 1) }, (_, index) => addDays(from, index));
}

// --- clock times ---------------------------------------------------------------------------------

const TIME_RE = /^([01]\d|2[0-3]):([0-5]\d)$/;

/** `HH:MM` → minutes since midnight (NaN when not a time). */
export function minutesOf(time: string): number {
  const match = TIME_RE.exec(time);
  return match ? Number(match[1]) * 60 + Number(match[2]) : Number.NaN;
}

export function isFiveMinuteTime(time: string): boolean {
  const minutes = minutesOf(time);
  return Number.isFinite(minutes) && minutes % 5 === 0;
}

/** End at or before start = the next day (contract `ends_next_day`). */
export function endsNextDay(start: string, end: string): boolean {
  const a = minutesOf(start);
  const b = minutesOf(end);
  return Number.isFinite(a) && Number.isFinite(b) && b <= a;
}

/** Length of a period in minutes (crossing midnight when it ends the next day). */
export function periodLength(start: string, end: string): number {
  const a = minutesOf(start);
  const b = minutesOf(end);
  if (!Number.isFinite(a) || !Number.isFinite(b)) return 0;
  return b > a ? b - a : b + 1440 - a;
}

/** `17:30` → `5:30 م` / `5:30 PM` (12-hour clock, Western digits). */
export function clock12(time: string, am: string, pm: string): string {
  const minutes = minutesOf(time);
  if (!Number.isFinite(minutes)) return time;
  const hours = Math.floor(minutes / 60);
  const hour12 = hours % 12 === 0 ? 12 : hours % 12;
  return `${hour12}:${String(minutes % 60).padStart(2, '0')} ${hours < 12 ? am : pm}`;
}

/** Minutes → hours for display (`450` → `7.5`). */
export function hoursOf(minutes: number): number {
  return Math.round((minutes / 60) * 100) / 100;
}

/** `HH:MM` moved by minutes, and how many days later (or before) that is. */
export function shiftTime(time: string, by: number): { time: string; day: number } {
  const total = minutesOf(time) + by;
  const minutes = ((total % 1440) + 1440) % 1440;
  return { time: `${String(Math.floor(minutes / 60)).padStart(2, '0')}:${String(minutes % 60).padStart(2, '0')}`, day: Math.floor(total / 1440) };
}

/** The longest a day's punches are looked for after its start (server `compute::WINDOW_MAX_HOURS`). */
export const WINDOW_MAX_MINUTES = 20 * 60;

/** The clock times a punch counts between, on a day of one period; null = no limit. Days are counted from the work day. */
export interface PunchWindows {
  in_from: { time: string; day: number };
  in_until: { time: string; day: number } | null;
  out_from: { time: string; day: number } | null;
  out_until: { time: string; day: number };
}

/**
 * The windows of a FIXED pattern whose work days are all alike with one period, as the server reads them: a flexible
 * start closes both windows later, and never opens the check-out window later. Null = no single clock time holds for
 * the week (days that differ, several periods), or hours only.
 */
export function punchWindows(pattern: WorkPattern): PunchWindows | null {
  const periods = alikePeriods(pattern);
  if (periods?.length !== 1) return null;
  const { start_time, end_time } = periods[0]!;
  const end = periodLength(start_time, end_time);
  const at = (minutes: number) => shiftTime(start_time, minutes);
  const flexible = pattern.flexible_start_minutes ?? 0;
  const opens = pattern.check_out_opens_before ?? null;
  return {
    in_from: at(-pattern.check_in_opens_before),
    in_until: pattern.check_in_closes_after === null ? null : at(flexible + pattern.check_in_closes_after),
    out_from: opens === null ? null : at(end - opens),
    out_until: at(Math.min(end + flexible + pattern.check_out_closes_after, WINDOW_MAX_MINUTES)),
  };
}

/** Whether the check-out window of some day is cut by the server's limit, counted from the day's first start. */
export function checkOutIsCut(pattern: WorkPattern): boolean {
  const first = new Map<number, string>();
  return [...pattern.periods]
    .sort((a, b) => a.seq - b.seq)
    .some(({ weekday, start_time, end_time }) => {
      const start = first.get(weekday) ?? start_time;
      first.set(weekday, start);
      return periodLength(start, end_time) + (pattern.flexible_start_minutes ?? 0) + pattern.check_out_closes_after > WINDOW_MAX_MINUTES;
    });
}

/** The periods of every work day when they are all alike, else null. */
export function alikePeriods(pattern: WorkPattern): PatternPeriod[] | null {
  if (pattern.kind !== 'FIXED') return null;
  const byDay = new Map<number, PatternPeriod[]>();
  for (const period of [...pattern.periods].sort((a, b) => a.seq - b.seq)) byDay.set(period.weekday, [...(byDay.get(period.weekday) ?? []), period]);
  const days = [...byDay.values()];
  const key = (periods: PatternPeriod[]) => periods.map((p) => `${p.start_time}-${p.end_time}-${p.unpaid_break_minutes}`).join('+');
  return days.length > 0 && days.every((periods) => key(periods) === key(days[0]!)) ? days[0]! : null;
}

/** The hours a day asks for (breaks left out) and its break, in minutes; the least and the most of the week when days differ. */
export function dayLengths(pattern: WorkPattern): { min: number; max: number; rest: number } | null {
  if (pattern.kind === 'OPEN') {
    const required = pattern.open_required_minutes ?? 0;
    return required > 0 ? { min: required, max: required, rest: 0 } : null;
  }
  const work = new Map<number, number>();
  let rest = 0;
  for (const period of pattern.periods) {
    work.set(period.weekday, (work.get(period.weekday) ?? 0) + periodLength(period.start_time, period.end_time) - period.unpaid_break_minutes);
  }
  const alike = alikePeriods(pattern);
  if (alike) rest = alike.reduce((sum, period) => sum + period.unpaid_break_minutes, 0);
  const all = [...work.values()];
  return all.length > 0 ? { min: Math.min(...all), max: Math.max(...all), rest } : null;
}

// --- the work-pattern form -----------------------------------------------------------------------

export interface PeriodForm {
  start: string;
  end: string;
  /** Unpaid break in minutes, as typed. */
  breakMinutes: string;
}
export interface DayForm {
  working: boolean;
  /** false = follows the first working day's periods ("same hours as Sunday"). */
  custom: boolean;
  periods: PeriodForm[];
}
/** By ISO weekday. */
export type DaysForm = Record<number, DayForm>;

export interface PatternForm {
  name_ar: string;
  name_en: string;
  color: number;
  kind: PatternKind;
  note: string;
  is_default: boolean;
  days: DaysForm;
  ramadanEnabled: boolean;
  ramadanDays: DaysForm;
  late_grace_minutes: string;
  early_leave_grace_minutes: string;
  late_counts_from: LateCountsFrom;
  check_in_opens_before: string;
  check_in_closes_after: string;
  check_out_closes_after: string;
  /** '' = no limit: a check-out counts from any time. */
  check_out_opens_before: string;
  /** 0 = fixed start. */
  flexible_start_minutes: string;
  missing_out_rule: MissingOutRule;
  open_mode: OpenMode;
  /** Hours, as typed (decimals allowed). */
  open_required_hours: string;
  open_work_days: number[];
  open_earliest: string;
  open_latest: string;
  ot_mode: OvertimeMode;
  ot_min_minutes: string;
  ot_needs_assignment: boolean;
  /** Hours, as typed. */
  daily_cap_hours: string;
}

export const MAX_PERIODS_PER_DAY = 3;
export const DAILY_CAP_MAX_HOURS = 10;
export const MAX_FLEXIBLE_START = 360;
const DEFAULT_PERIOD: PeriodForm = { start: '08:00', end: '17:00', breakMinutes: '60' };
const DEFAULT_RAMADAN_PERIOD: PeriodForm = { start: '09:00', end: '15:00', breakMinutes: '0' };

function daysWith(period: PeriodForm, restDays: readonly number[]): DaysForm {
  return Object.fromEntries(
    SAUDI_WEEK.map((day) => [day, { working: !restDays.includes(day), custom: false, periods: [{ ...period }] }]),
  );
}

/** The first working day in Saudi week order (the one other days follow). */
export function firstWorkingDay(days: DaysForm): number | null {
  return SAUDI_WEEK.find((day) => days[day]?.working) ?? null;
}

/** The periods a working day really has (its own when customized or the first day; else the first day's). */
export function effectivePeriods(days: DaysForm, weekday: number): PeriodForm[] {
  const day = days[weekday];
  if (!day?.working) return [];
  const first = firstWorkingDay(days);
  if (day.custom || first === null || first === weekday) return day.periods;
  return days[first]!.periods;
}

export function newPatternForm(kind: PatternKind, { color = 1, restDays = DEFAULT_REST_DAYS }: { color?: number; restDays?: readonly number[] } = {}): PatternForm {
  return {
    name_ar: '',
    name_en: '',
    color,
    kind,
    note: '',
    is_default: false,
    days: daysWith(DEFAULT_PERIOD, restDays),
    ramadanEnabled: false,
    ramadanDays: daysWith(DEFAULT_RAMADAN_PERIOD, restDays),
    late_grace_minutes: '15',
    early_leave_grace_minutes: '0',
    late_counts_from: 'PERIOD_START',
    check_in_opens_before: '60',
    check_in_closes_after: '240',
    check_out_closes_after: '240',
    check_out_opens_before: '',
    flexible_start_minutes: '0',
    missing_out_rule: 'INCOMPLETE',
    open_mode: 'DAILY',
    open_required_hours: '8',
    open_work_days: SAUDI_WEEK.filter((day) => !restDays.includes(day)),
    open_earliest: '',
    open_latest: '',
    ot_mode: kind === 'OPEN' ? 'AFTER_TARGET' : 'AFTER_END',
    ot_min_minutes: '30',
    ot_needs_assignment: true,
    daily_cap_hours: String(DAILY_CAP_MAX_HOURS),
  };
}

function samePeriods(a: readonly PeriodForm[], b: readonly PeriodForm[]): boolean {
  return a.length === b.length && a.every((p, i) => p.start === b[i]!.start && p.end === b[i]!.end && p.breakMinutes === b[i]!.breakMinutes);
}

/** Contract periods → the day grid; a day whose periods equal the first working day's "follows" it. */
export function periodsToDays(periods: readonly PatternPeriod[], fallback: PeriodForm): DaysForm {
  const byDay = new Map<number, PeriodForm[]>();
  for (const period of [...periods].sort((a, b) => a.weekday - b.weekday || a.seq - b.seq)) {
    const list = byDay.get(period.weekday) ?? [];
    list.push({ start: period.start_time, end: period.end_time, breakMinutes: String(period.unpaid_break_minutes) });
    byDay.set(period.weekday, list);
  }
  const first = SAUDI_WEEK.find((day) => byDay.has(day));
  const firstPeriods = first ? byDay.get(first)! : [fallback];
  return Object.fromEntries(
    SAUDI_WEEK.map((day) => {
      const own = byDay.get(day);
      if (!own) return [day, { working: false, custom: false, periods: firstPeriods.map((p) => ({ ...p })) }];
      return [day, { working: true, custom: day !== first && !samePeriods(own, firstPeriods), periods: own }];
    }),
  );
}

const hoursText = (minutes: number | null | undefined, fallback: string) =>
  minutes === null || minutes === undefined ? fallback : String(hoursOf(minutes));

/** A saved pattern → the editor form. */
export function patternToForm(pattern: WorkPattern): PatternForm {
  const base = newPatternForm(pattern.kind);
  return {
    ...base,
    name_ar: pattern.name_ar,
    name_en: pattern.name_en,
    color: pattern.color,
    note: pattern.note ?? '',
    is_default: pattern.is_default,
    days: pattern.kind === 'FIXED' ? periodsToDays(pattern.periods, DEFAULT_PERIOD) : base.days,
    ramadanEnabled: pattern.has_ramadan_times && pattern.ramadan_periods.length > 0,
    ramadanDays: pattern.ramadan_periods.length > 0 ? periodsToDays(pattern.ramadan_periods, DEFAULT_RAMADAN_PERIOD) : base.ramadanDays,
    late_grace_minutes: String(pattern.late_grace_minutes),
    early_leave_grace_minutes: String(pattern.early_leave_grace_minutes),
    late_counts_from: pattern.late_counts_from,
    check_in_opens_before: String(pattern.check_in_opens_before),
    // null = "no limit" on patterns from before T-0144: shown empty, sent back as null.
    check_in_closes_after: pattern.check_in_closes_after === null ? '' : String(pattern.check_in_closes_after),
    check_out_closes_after: String(pattern.check_out_closes_after),
    check_out_opens_before: pattern.check_out_opens_before == null ? '' : String(pattern.check_out_opens_before),
    flexible_start_minutes: String(pattern.flexible_start_minutes ?? 0),
    missing_out_rule: pattern.missing_out_rule,
    open_mode: pattern.open_mode ?? 'DAILY',
    open_required_hours: hoursText(pattern.open_required_minutes, base.open_required_hours),
    open_work_days: pattern.kind === 'OPEN' ? [...pattern.work_days] : base.open_work_days,
    open_earliest: pattern.open_earliest ?? '',
    open_latest: pattern.open_latest ?? '',
    ot_mode: pattern.ot_mode,
    ot_min_minutes: String(pattern.ot_min_minutes),
    ot_needs_assignment: pattern.ot_needs_assignment,
    daily_cap_hours: String(hoursOf(pattern.daily_cap_minutes)),
  };
}

/** A copy of a pattern as a new form (names prefixed by the caller; never the default). */
export function copyForm(pattern: WorkPattern, kind: PatternKind, names: { name_ar: string; name_en: string }): PatternForm {
  const form = patternToForm(pattern);
  const fresh = newPatternForm(kind);
  return {
    ...form,
    ...names,
    kind,
    is_default: false,
    // Switching kind keeps the shared settings and takes the other kind's own parts from a new form.
    days: kind === 'FIXED' && pattern.kind === 'OPEN' ? fresh.days : form.days,
    ot_mode: kind === pattern.kind ? form.ot_mode : fresh.ot_mode,
  };
}

function toPeriodInputs(days: DaysForm): PatternPeriodInput[] {
  return SAUDI_WEEK.flatMap((weekday) =>
    effectivePeriods(days, weekday).map((period) => ({
      weekday,
      start_time: period.start,
      end_time: period.end,
      unpaid_break_minutes: Number(period.breakMinutes) || 0,
    })),
  );
}

const intOrNull = (value: string) => (value.trim() === '' ? null : Number(value));
const hoursToMinutes = (value: string) => Math.round(Number(value) * 60);

/** The editor form → the contract body (whole pattern; `apply_from` for edits). */
export function formToInput(form: PatternForm, { applyFrom }: { applyFrom?: string } = {}): WorkPatternInput {
  const fixed = form.kind === 'FIXED';
  const checkOutOpens = intOrNull(form.check_out_opens_before);
  return {
    name_ar: form.name_ar.trim(),
    name_en: form.name_en.trim(),
    kind: form.kind,
    color: form.color,
    note: form.note.trim() || null,
    is_default: form.is_default,
    work_days: fixed ? null : [...form.open_work_days].sort((a, b) => a - b),
    periods: fixed ? toPeriodInputs(form.days) : null,
    ramadan_periods: fixed && form.ramadanEnabled ? toPeriodInputs(form.ramadanDays) : [],
    late_grace_minutes: fixed ? Number(form.late_grace_minutes) : null,
    early_leave_grace_minutes: fixed ? Number(form.early_leave_grace_minutes) : null,
    late_counts_from: fixed ? form.late_counts_from : null,
    check_in_opens_before: fixed ? Number(form.check_in_opens_before) : null,
    check_in_closes_after: fixed ? intOrNull(form.check_in_closes_after) : null,
    check_out_closes_after: fixed ? Number(form.check_out_closes_after) : null,
    // The save replaces the pattern: left out = fixed start and no limit. Neither takes null.
    ...(fixed ? { flexible_start_minutes: Number(form.flexible_start_minutes) } : {}),
    ...(fixed && checkOutOpens !== null ? { check_out_opens_before: checkOutOpens } : {}),
    missing_out_rule: fixed ? form.missing_out_rule : null,
    open_mode: fixed ? null : form.open_mode,
    open_required_minutes: fixed ? null : hoursToMinutes(form.open_required_hours),
    open_earliest: fixed ? null : form.open_earliest || null,
    open_latest: fixed ? null : form.open_latest || null,
    ot_mode: form.ot_mode,
    ot_min_minutes: Number(form.ot_min_minutes),
    ot_needs_assignment: form.ot_needs_assignment,
    daily_cap_minutes: hoursToMinutes(form.daily_cap_hours),
    apply_from: applyFrom ?? null,
  };
}

function checkRange(errors: FormErrors, field: string, value: string, min: number, max: number, { optional = false } = {}) {
  if (value.trim() === '') {
    if (!optional) errors[field] = { key: 'patterns.err.required' };
    return;
  }
  const number = Number(value);
  if (!Number.isFinite(number) || number < min || number > max) errors[field] = { key: 'patterns.err.range', values: { min, max } };
}

function checkDays(errors: FormErrors, prefix: 'days' | 'ramadanDays', days: DaysForm) {
  for (const weekday of SAUDI_WEEK) {
    const day = days[weekday]!;
    if (!day.working) continue;
    const first = firstWorkingDay(days);
    if (!day.custom && first !== weekday) continue;
    day.periods.forEach((period, index) => {
      const at = `${prefix}.${weekday}.${index}`;
      if (!isFiveMinuteTime(period.start)) errors[`${at}.start`] = { key: 'patterns.err.time' };
      if (!isFiveMinuteTime(period.end)) errors[`${at}.end`] = { key: 'patterns.err.time' };
      else if (period.start === period.end) errors[`${at}.end`] = { key: 'patterns.err.same' };
      checkRange(errors, `${at}.break`, period.breakMinutes, 0, 180);
    });
    if (periodsOverlap(day.periods)) errors[`${prefix}.${weekday}.overlap`] = { key: 'patterns.err.overlap', values: { weekday } };
  }
}

/** True when two periods of one day share time (touching ends are fine: gap ≥ 0). */
export function periodsOverlap(periods: readonly PeriodForm[]): boolean {
  const spans = periods
    .filter((p) => isFiveMinuteTime(p.start) && isFiveMinuteTime(p.end) && p.start !== p.end)
    .map((p) => ({ start: minutesOf(p.start), end: minutesOf(p.start) + periodLength(p.start, p.end) }))
    .sort((a, b) => a.start - b.start);
  return spans.some((span, index) => index > 0 && span.start < spans[index - 1]!.end);
}

/** A work day (or a Ramadan day) of the form with more than one period. */
export function hasSeveralPeriods(form: PatternForm): boolean {
  const several = (days: DaysForm) => SAUDI_WEEK.some((weekday) => effectivePeriods(days, weekday).length > 1);
  return several(form.days) || (form.ramadanEnabled && several(form.ramadanDays));
}

/** Field problems of the editor (keys: `name_ar`, `days.7.0.start`, `days.7.overlap`, `work_days`, …). */
export function validatePatternForm(form: PatternForm): FormErrors {
  const errors: FormErrors = {};
  for (const field of ['name_ar', 'name_en'] as const) {
    const length = form[field].trim().length;
    if (length === 0) errors[field] = { key: 'patterns.err.required' };
    else if (length > 100) errors[field] = { key: 'patterns.err.name' };
  }
  if (form.note.trim().length > 300) errors.note = { key: 'patterns.err.note' };
  if (form.kind === 'FIXED') {
    if (firstWorkingDay(form.days) === null) errors.work_days = { key: 'patterns.err.noWorkDays' };
    checkDays(errors, 'days', form.days);
    if (form.ramadanEnabled) {
      if (firstWorkingDay(form.ramadanDays) === null) errors.ramadan_work_days = { key: 'patterns.err.noWorkDays' };
      checkDays(errors, 'ramadanDays', form.ramadanDays);
    }
    checkRange(errors, 'late_grace_minutes', form.late_grace_minutes, 0, 240);
    checkRange(errors, 'early_leave_grace_minutes', form.early_leave_grace_minutes, 0, 240);
    checkRange(errors, 'check_in_opens_before', form.check_in_opens_before, 0, 720);
    checkRange(errors, 'check_in_closes_after', form.check_in_closes_after, 0, 720, { optional: true });
    checkRange(errors, 'check_out_closes_after', form.check_out_closes_after, 0, 720);
    checkRange(errors, 'check_out_opens_before', form.check_out_opens_before, 0, 720, { optional: true });
    checkRange(errors, 'flexible_start_minutes', form.flexible_start_minutes, 0, MAX_FLEXIBLE_START);
    // Only a day with one period can move its start, in the usual and in the Ramadan times.
    if (!errors.flexible_start_minutes && Number(form.flexible_start_minutes) > 0 && hasSeveralPeriods(form)) {
      errors.flexible_start_minutes = { key: 'error.ONE_PERIOD_ONLY' };
    }
  } else {
    if (form.open_mode === 'DAILY' && form.open_work_days.length === 0) errors.work_days = { key: 'patterns.err.noWorkDays' };
    const [min, max] = form.open_mode === 'DAILY' ? [1, 12] : [1, 60];
    checkRange(errors, 'open_required_hours', form.open_required_hours, min, max);
    for (const field of ['open_earliest', 'open_latest'] as const) {
      if (form[field] && !isFiveMinuteTime(form[field])) errors[field] = { key: 'patterns.err.time' };
    }
  }
  checkRange(errors, 'ot_min_minutes', form.ot_min_minutes, 0, 240);
  checkRange(errors, 'daily_cap_hours', form.daily_cap_hours, 1, DAILY_CAP_MAX_HOURS);
  return errors;
}

// --- labour-law notices (never blocking, D7) ------------------------------------------------------

const DAY_LIMIT = 8 * 60;
const WEEK_LIMIT = 48 * 60;
const RAMADAN_DAY_LIMIT = 6 * 60;
const RAMADAN_WEEK_LIMIT = 36 * 60;

/** Worked minutes of a day (periods minus unpaid breaks) and its first-start → last-end span. */
export function dayWork(periods: readonly PeriodForm[]): { work: number; span: number } {
  const valid = periods.filter((p) => isFiveMinuteTime(p.start) && isFiveMinuteTime(p.end) && p.start !== p.end);
  if (valid.length === 0) return { work: 0, span: 0 };
  const work = valid.reduce((sum, p) => sum + Math.max(0, periodLength(p.start, p.end) - (Number(p.breakMinutes) || 0)), 0);
  const start = Math.min(...valid.map((p) => minutesOf(p.start)));
  const end = Math.max(...valid.map((p) => minutesOf(p.start) + periodLength(p.start, p.end)));
  return { work, span: end - start };
}

function gridNotices(days: DaysForm, ramadan: boolean): PatternWarning[] {
  const notices: PatternWarning[] = [];
  let week = 0;
  for (const weekday of SAUDI_WEEK) {
    const periods = effectivePeriods(days, weekday);
    if (periods.length === 0) continue;
    const { work, span } = dayWork(periods);
    week += work;
    if (ramadan) {
      if (work > RAMADAN_DAY_LIMIT) notices.push({ code: 'RAMADAN_OVER_6', weekday });
      continue;
    }
    if (work > DAY_LIMIT) notices.push({ code: 'DAILY_OVER_8', weekday });
    if (periods.some((p) => periodLength(p.start, p.end) > 300 && (Number(p.breakMinutes) || 0) < 30)) {
      notices.push({ code: 'NO_BREAK_5H', weekday });
    }
    if (span > 720) notices.push({ code: 'SPAN_OVER_12', weekday });
  }
  if (ramadan) {
    if (week > RAMADAN_WEEK_LIMIT) notices.push({ code: 'RAMADAN_WEEKLY_OVER_36', weekday: null });
  } else {
    if (week > WEEK_LIMIT) notices.push({ code: 'WEEKLY_OVER_48', weekday: null });
    if (SAUDI_WEEK.every((day) => days[day]?.working)) notices.push({ code: 'NO_REST_DAY', weekday: null });
  }
  return notices;
}

/** The labour-law notices of the form as typed (same codes as the server's `warnings`). */
export function patternNotices(form: PatternForm): PatternWarning[] {
  if (form.kind === 'FIXED') {
    return [...gridNotices(form.days, false), ...(form.ramadanEnabled ? gridNotices(form.ramadanDays, true) : [])];
  }
  const required = hoursToMinutes(form.open_required_hours);
  if (!Number.isFinite(required) || required <= 0) return [];
  const notices: PatternWarning[] = [];
  if (form.open_mode === 'DAILY') {
    if (required > DAY_LIMIT) notices.push({ code: 'DAILY_OVER_8', weekday: null });
    if (required * form.open_work_days.length > WEEK_LIMIT) notices.push({ code: 'WEEKLY_OVER_48', weekday: null });
    if (form.open_work_days.length === 7) notices.push({ code: 'NO_REST_DAY', weekday: null });
  } else if (required > WEEK_LIMIT) {
    notices.push({ code: 'WEEKLY_OVER_48', weekday: null });
  }
  return notices;
}

const WARNING_KEYS: Record<PatternWarningCode, string> = {
  DAILY_OVER_8: 'patterns.warn.daily',
  WEEKLY_OVER_48: 'patterns.warn.weekly',
  NO_BREAK_5H: 'patterns.warn.no_break',
  SPAN_OVER_12: 'patterns.warn.12h',
  NO_REST_DAY: 'patterns.warn.no_rest',
  RAMADAN_OVER_6: 'patterns.warn.ramadan_daily',
  RAMADAN_WEEKLY_OVER_36: 'patterns.warn.ramadan_weekly',
};

/** The sentence (with its legal reason) of one notice code; `weekday` null = the week. */
export function warningMessage(code: PatternWarningCode, weekday: number | null): Message {
  return { key: WARNING_KEYS[code] ?? 'patterns.warn.title', values: weekday ? { weekday } : {} };
}

// --- the roster ----------------------------------------------------------------------------------

export type CellKind = 'leave' | 'holiday' | 'exempt' | 'rest' | 'none' | 'open' | 'temp' | 'pattern';

/** What a roster cell shows, most important first (approved leave is shown, never overwritten). */
export function cellKind(day: ScheduleDay): CellKind {
  if (day.leave) return 'leave';
  if (day.holiday) return 'holiday';
  if (day.exempt) return 'exempt';
  if (day.rest_day) return 'rest';
  if (day.source === 'NONE' || !day.shift_id) return 'none';
  if (day.pattern_kind === 'OPEN') return 'open';
  if (day.temporary) return 'temp';
  return 'pattern';
}

export const cellKey = (employeeId: string, date: string) => `${employeeId}|${date}`;

export function splitCellKey(key: string): { employeeId: string; date: string } {
  const [employeeId, date] = key.split('|') as [string, string];
  return { employeeId, date };
}

/** A selection's employees (in first-seen order) and its date span. */
export function selectionSummary(keys: Iterable<string>): { employeeIds: string[]; from: string; to: string } | null {
  const employees: string[] = [];
  let from = '';
  let to = '';
  for (const key of keys) {
    const { employeeId, date } = splitCellKey(key);
    if (!employees.includes(employeeId)) employees.push(employeeId);
    if (!from || date < from) from = date;
    if (!to || date > to) to = date;
  }
  return employees.length > 0 ? { employeeIds: employees, from, to } : null;
}

/** Remembered roster filters and grouping (per browser; storage may be blocked → defaults). */
export interface SavedRosterFilters {
  legal_entity_id: string;
  org_unit_id: string;
  shift_id: string;
  /** T-0262 S1: the work location on the employee's record. */
  work_location_id: string;
  /** T-0262 S1: only people with no schedule on at least one day of the range. */
  unassigned: boolean;
  /** T-0262 S1: '' = no groups. */
  group_by: '' | 'ORG_UNIT' | 'WORK_LOCATION';
}
export const ROSTER_FILTERS_KEY = 'datropix.roster.filters';
export const NO_ROSTER_FILTERS: SavedRosterFilters = {
  legal_entity_id: '',
  org_unit_id: '',
  shift_id: '',
  work_location_id: '',
  unassigned: false,
  group_by: '',
};

export function readSavedFilters(storage: Pick<Storage, 'getItem'> | null): SavedRosterFilters {
  try {
    const raw = storage?.getItem(ROSTER_FILTERS_KEY);
    if (!raw) return { ...NO_ROSTER_FILTERS };
    const parsed = JSON.parse(raw) as Partial<Record<keyof SavedRosterFilters, unknown>>;
    const uuid = (value: unknown) => (typeof value === 'string' && /^[0-9a-f-]{36}$/i.test(value) ? value : '');
    return {
      legal_entity_id: uuid(parsed.legal_entity_id),
      org_unit_id: uuid(parsed.org_unit_id),
      shift_id: uuid(parsed.shift_id),
      work_location_id: uuid(parsed.work_location_id),
      unassigned: parsed.unassigned === true,
      group_by: parsed.group_by === 'ORG_UNIT' || parsed.group_by === 'WORK_LOCATION' ? parsed.group_by : '',
    };
  } catch {
    return { ...NO_ROSTER_FILTERS };
  }
}

export function saveFilters(storage: Pick<Storage, 'setItem'> | null, filters: SavedRosterFilters): void {
  try {
    storage?.setItem(ROSTER_FILTERS_KEY, JSON.stringify(filters));
  } catch {
    // Blocked storage: filters are simply not remembered.
  }
}

// --- refusals ------------------------------------------------------------------------------------

/** Refusal codes with their own sentence (`schedule:error.<CODE>`). */
export const KNOWN_REFUSALS = [
  'IN_USE',
  'DEFAULT_PATTERN',
  'KIND_FIXED',
  'EARLIER_THAN_PENDING_CHANGE',
  'PAST_DATE',
  'PAYROLL_LOCKED',
  'PUBLISHED',
  'NOT_LINKED',
  'SHEET_CONFIRMED',
  'PAYROLL_BUSY',
  'EXEMPTION_TWICE',
  'OWN_RECORD',
] as const;

/** The specific refusal behind a failure (top-level code or a detail code), or null for a generic one. */
export function refusalOf(failure: ApiFailure): string | null {
  const codes = [failure.code, ...failure.details.map((detail) => detail.code)];
  return codes.find((code) => (KNOWN_REFUSALS as readonly string[]).includes(code)) ?? null;
}

export interface Overlap {
  employeeId: string;
  from: string;
  to: string;
}

const OVERLAP_RE = /^OVERLAP_(\d{4})(\d{2})(\d{2})_(\d{4})(\d{2})(\d{2})$/;

/** 409 CONFLICT details `{field: <employee id>, code: OVERLAP_<yyyymmdd>_<yyyymmdd>}` → overlaps. */
export function overlapsOf(failure: ApiFailure): Overlap[] {
  return failure.details.flatMap((detail) => {
    const match = OVERLAP_RE.exec(detail.code);
    if (!match) return [];
    return [{ employeeId: detail.field, from: `${match[1]}-${match[2]}-${match[3]}`, to: `${match[4]}-${match[5]}-${match[6]}` }];
  });
}

/**
 * The people count for a refused turn-off. The server answers 409 `CONFLICT` with `people_count` IN_USE and no
 * number (`attendance::patterns`), so the count is the one the list already shows (`fallback`).
 */
export function inUseCount(failure: ApiFailure, fallback: number): number {
  const detail = failure.details.find((item) => item.field === 'people_count');
  const parsed = detail ? Number(detail.code) : Number.NaN;
  return Number.isFinite(parsed) ? parsed : fallback;
}

// --- the assign dialog ---------------------------------------------------------------------------

export type AssignKind = 'standing' | 'temporary' | 'open';
export type AssignTarget = 'employees' | 'unit';

export interface AssignForm {
  target: AssignTarget;
  org_unit_id: string;
  kind: AssignKind;
  shift_id: string;
  custom: boolean;
  customPeriods: PeriodForm[];
  rest_day: boolean;
  from: string;
  to: string;
  allWeekdays: boolean;
  weekdays: number[];
  note: string;
  change_reason: string;
}

export const MAX_TEMPORARY_DAYS = 366;

export function newAssignForm({
  from,
  to = '',
  kind = 'standing',
  restDay = false,
}: {
  from: string;
  to?: string;
  kind?: AssignKind;
  restDay?: boolean;
}): AssignForm {
  return {
    target: 'employees',
    org_unit_id: '',
    kind,
    shift_id: '',
    custom: false,
    customPeriods: [{ start: '08:00', end: '16:00', breakMinutes: '0' }],
    rest_day: restDay,
    from,
    to,
    allWeekdays: true,
    weekdays: [...SAUDI_WEEK],
    note: '',
    change_reason: '',
  };
}

/** The contract kind: open = STANDING unless it has an end date (then it behaves as temporary). */
export function assignmentKind(form: AssignForm): ShiftAssignmentKind {
  if (form.target === 'unit') return 'STANDING';
  if (form.kind === 'temporary') return 'TEMPORARY';
  if (form.kind === 'open') return form.to ? 'TEMPORARY' : 'STANDING';
  return 'STANDING';
}

export function validateAssignForm(
  form: AssignForm,
  { today, canChangePast, employeeCount }: { today: string; canChangePast: boolean; employeeCount: number },
): FormErrors {
  const errors: FormErrors = {};
  const kind = assignmentKind(form);
  if (form.target === 'unit' && !form.org_unit_id) errors.org_unit_id = { key: 'assign.err.required' };
  if (form.target === 'employees' && employeeCount === 0) errors.employee_ids = { key: 'assign.err.required' };
  const temporaryOnly = form.target === 'employees' && form.kind === 'temporary';
  if (temporaryOnly && form.custom) {
    form.customPeriods.forEach((period, index) => {
      if (!isFiveMinuteTime(period.start) || !isFiveMinuteTime(period.end) || period.start === period.end) {
        errors[`custom.${index}`] = { key: 'assign.err.custom' };
      }
    });
    if (periodsOverlap(form.customPeriods)) errors['custom.overlap'] = { key: 'error.OVERLAPPING' };
  } else if (!(temporaryOnly && form.rest_day) && !form.shift_id) {
    errors.shift_id = { key: 'assign.err.required' };
  }
  if (!form.from) errors.from = { key: 'assign.err.required' };
  else if (form.from < today && !canChangePast) errors.from = { key: 'assign.err.past' };
  if (kind === 'TEMPORARY' && form.kind === 'temporary' && !form.to) errors.to = { key: 'assign.err.toRequired' };
  if (form.to && form.from) {
    if (form.to < form.from) errors.to = { key: 'assign.err.toBeforeFrom' };
    else if (kind === 'TEMPORARY' && daysBetween(form.from, form.to) + 1 > MAX_TEMPORARY_DAYS) errors.to = { key: 'assign.err.tooLong' };
  }
  if (temporaryOnly && !form.allWeekdays && form.weekdays.length === 0) errors.weekdays = { key: 'assign.err.weekdays' };
  if (form.note.trim().length > 200) errors.note = { key: 'assign.err.note' };
  if (form.from && form.from < today && canChangePast) {
    const length = form.change_reason.trim().length;
    if (length === 0 || length > 300) errors.change_reason = { key: 'assign.err.reason' };
  }
  return errors;
}

export function toChangeInput(
  form: AssignForm,
  { employeeIds, today, replaceOverlaps = false }: { employeeIds: readonly string[]; today: string; replaceOverlaps?: boolean },
): RosterChangeInput {
  const kind = assignmentKind(form);
  const temporaryOnly = form.target === 'employees' && form.kind === 'temporary';
  const custom = temporaryOnly && form.custom;
  const rest = temporaryOnly && !custom && form.rest_day;
  const customPeriods: CustomPeriodInput[] = form.customPeriods.map((period) => ({
    start_time: period.start,
    end_time: period.end,
    unpaid_break_minutes: Number(period.breakMinutes) || 0,
  }));
  return {
    employee_ids: form.target === 'employees' ? [...employeeIds] : null,
    org_unit_id: form.target === 'unit' ? form.org_unit_id : null,
    kind,
    shift_id: custom || rest ? null : form.shift_id,
    custom_periods: custom ? customPeriods : null,
    rest_day: rest ? true : null,
    from: form.from,
    to: form.to || null,
    weekdays: temporaryOnly && !form.allWeekdays ? [...form.weekdays].sort((a, b) => a - b) : null,
    note: form.note.trim() || null,
    replace_overlaps: replaceOverlaps || null,
    change_reason: form.from < today ? form.change_reason.trim() : null,
  };
}
