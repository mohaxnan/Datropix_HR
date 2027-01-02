import { addDays } from '@datropix/date-utils';
import type { ApiFailure } from '@/lib/apiResult';
import type { OutsidePunch } from './timeTypes';

/** The longest range of `GET /v1/time/outside-punches`, both days counted. */
export const OUTSIDE_RANGE_DAYS = 31;

/** An i18n key, or null when the server takes the range. */
export function outsideRangeError(from: string, to: string): string | null {
  if (!from || !to) return 'time:outsideWindow.rangeNeeded';
  if (to < from) return 'time:error.BEFORE_FROM';
  return to >= addDays(from, OUTSIDE_RANGE_DAYS) ? 'time:outsideWindow.rangeTooLong' : null;
}

const OVERTAKEN = ['ALREADY_ACCEPTED', 'INSIDE_WINDOW', 'NOT_A_DAY_OF_THE_PUNCH'] as const;

/** The refusals that say the list on the screen is old: the key of what happened. Null for every other failure. */
export function refusedAcceptance(failure: ApiFailure): string | null {
  if (failure.code === 'NOT_FOUND') return 'outsideWindow.refused.NOT_FOUND';
  const code = OVERTAKEN.find((known) => failure.details.some((detail) => detail.code === known));
  return code ? `outsideWindow.refused.${code}` : null;
}

/** How many punches wait on each day. */
export function waitingByDay(punches: readonly OutsidePunch[]): ReadonlyMap<string, number> {
  const days = new Map<string, number>();
  for (const punch of punches) days.set(punch.work_date, (days.get(punch.work_date) ?? 0) + 1);
  return days;
}
