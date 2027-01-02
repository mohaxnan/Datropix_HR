import type { Schemas } from '@datropix/api-client';
import { daysBetween } from '@datropix/date-utils';
import type { ApiFailure } from '@/lib/apiResult';
import { monthRange } from '@/modules/leave/leaveModel';
import { type GroupSettings, PAY_DAYS } from './groupSettingsModel';

/**
 * The cut-off day of a pay group (T-0288): its runs count absence, lateness, overtime and unpaid leave from the day after one
 * cut-off to the next, while the salary stays that of the calendar month. Pure: no React, no client.
 */

export type PayWindow = Schemas['PayGroupWindow'];

/**
 * Built in, off by default: a server of the release before pays the calendar month whatever the group says, so the choice
 * is offered only in a build made after every api and worker runs T-0288 S2 (migration 0163). `VITE_PAY_GROUP_CUTOFF=on`
 * turns it on; the mock server always has it.
 */
export const cutoffReleased = (mode: string = import.meta.env.MODE, flag: unknown = import.meta.env.VITE_PAY_GROUP_CUTOFF): boolean => mode !== 'production' || flag === 'on';

/** What a group has already is always shown, and can be put right. */
export const cutoffShown = (settings: GroupSettings, released = cutoffReleased()): boolean =>
  settings.cutoff_day !== undefined && !!settings.next_window && (released || settings.cutoff_day !== null || settings.next_window.set_by_hand);

/** The pay days in their order after the cut-off day, without it: the salary is paid once its days are in. */
export const payDaysAfter = (cutoff: number | null | undefined, own: number | null): number[] =>
  cutoff ? [...PAY_DAYS.slice(cutoff), ...PAY_DAYS.slice(0, cutoff)].filter((day) => day !== cutoff || day === own) : [...PAY_DAYS];

/** The first and the last day both count. */
export const windowDays = (from: string, to: string): number => daysBetween(from, to) + 1;

/** Another length than any month has: the first one after a change. */
export const oddLength = ({ days }: Pick<PayWindow, 'days'>): 'short' | 'long' | null => (days < 28 ? 'short' : days > 31 ? 'long' : null);

/** The days are those of the calendar month: nothing of their own to say. */
export function isCalendarMonth({ month, from, to }: Pick<PayWindow, 'month' | 'from' | 'to'>): boolean {
  const whole = monthRange(month);
  return from === whole.from && to === whole.to;
}

const has = (failure: ApiFailure, field: string, code: string) => failure.details.some((one) => one.field === field && one.code === code);

/** Why the cut-off day is not taken, each with its own sentence (`paySettings.cutoff.err.<code>`). */
export function cutoffRefusal(failure: ApiFailure | null): 'OUT_OF_RANGE' | 'GROUP_RUN_OPEN' | 'SHEET_CONFIRMED' | null {
  return (failure && (['OUT_OF_RANGE', 'GROUP_RUN_OPEN', 'SHEET_CONFIRMED'] as const).find((code) => has(failure, 'cutoff_day', code))) ?? null;
}

const WINDOW_REFUSALS = [
  ['to', 'OUT_OF_RANGE'],
  ['to', 'SHEET_CONFIRMED'],
  ['month', 'GROUP_RUN_SENT'],
  ['month', 'LATER_MONTH_OPENED'],
  ['month', 'NEXT_MONTH_COUNTED'],
] as const;

/** Why another last day of one month is not taken (`paySettings.window.err.<code>`). */
export const windowRefusal = (failure: ApiFailure | null): (typeof WINDOW_REFUSALS)[number][1] | null => (failure && WINDOW_REFUSALS.find(([field, code]) => has(failure, field, code))?.[1]) ?? null;

/** The days whose attendance a run counts. */
export type AttendanceDays = Schemas['AttendanceWindow'];
type RunDays = { attendance_window?: AttendanceDays; period_start: string; period_end: string };

/** They are not the days the run pays: they have to be said (T-0288). Null = the same, or there is no run. */
export const ownDaysOf = (run: RunDays | null | undefined): AttendanceDays | null =>
  run?.attendance_window && (run.attendance_window.from !== run.period_start || run.attendance_window.to !== run.period_end) ? run.attendance_window : null;

/** The change of one month is offered in this build, or for a run that counts its own days already; the server decides in the end. */
export const windowOffered = (run: RunDays | null): boolean => cutoffReleased() || ownDaysOf(run) !== null;
