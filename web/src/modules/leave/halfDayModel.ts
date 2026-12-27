import type { DayPart, HalfDay, LeaveType, RequestableLeaveType } from './leaveTypes';

/** Half-day leave (T-0253): the first or the second half of one work day, cut by the server from the employee's shift. */

export const DAY_PARTS: readonly DayPart[] = ['FIRST_HALF', 'SECOND_HALF'];

/** What a half day takes from a balance, in hundredths of a day. */
export const HALF_DAY_X100 = 50;

export const HALF_DAY_SETTING = 'leave.half_day_enabled';

export function isDayPart(value: unknown): value is DayPart {
  return value === 'FIRST_HALF' || value === 'SECOND_HALF';
}

/**
 * Hundredths of a day a request takes from a balance: the server's `days_x100` (50 for a half day, whose `days` stays
 * 1, the counted date); an older answer without it is its whole days.
 */
export function requestX100(request: { days: number; days_x100?: number }): number {
  return request.days_x100 ?? request.days * 100;
}

/**
 * The days a report row took in its period, in hundredths (q865-5): `taken_in_period_days` drops the half of a day, so
 * it is read only from an older answer without `taken_in_period_x100`.
 */
export function takenX100(row: { taken_in_period_days: number; taken_in_period_x100?: number }): number {
  return row.taken_in_period_x100 ?? row.taken_in_period_days * 100;
}

/** The company switch as the settings say it; null when the list does not carry it. */
export function companyHalfDayOf(settings: ReadonlyArray<{ key: string; value: unknown }>): boolean | null {
  const found = settings.find((setting) => setting.key === HALF_DAY_SETTING);
  return found ? found.value === true : null;
}

/**
 * May the form offer a half day of this type? The caller's own list says it (`half_day`: the company switch and the
 * type's together). For someone else it is the type's `half_day_allowed`, unless the company switch is known to be off
 * (`companyOn` false; null = this reader cannot read it, the server decides).
 */
export function offersHalfDay(
  type: Partial<Pick<RequestableLeaveType, 'half_day'>> & Partial<Pick<LeaveType, 'half_day_allowed'>>,
  companyOn: boolean | null,
): boolean {
  if (typeof type.half_day === 'boolean') return type.half_day;
  return type.half_day_allowed === true && companyOn !== false;
}

/** The sentence for a half's times: same day, ending on the next day, or wholly on the next day (a night shift). */
export function halfTimesKey(half: Pick<HalfDay, 'starts_next_day' | 'ends_next_day'>): 'half.times' | 'half.timesEndNextDay' | 'half.timesNextDay' {
  if (half.starts_next_day) return 'half.timesNextDay';
  return half.ends_next_day ? 'half.timesEndNextDay' : 'half.times';
}

/** The server's refusals of `day_part`, each with its own sentence (`leave:error.<code>`). */
export const HALF_DAY_REFUSALS: ReadonlySet<string> = new Set([
  'HALF_DAY_DISABLED',
  'NOT_ALLOWED_FOR_TYPE',
  'NOT_ONE_DAY',
  'NO_SHIFT_THAT_DAY',
  'SHIFT_WITHOUT_FIXED_TIMES',
  'MORE_THAN_TWO_PERIODS',
  'NEEDS_FULL_PAY',
]);

/** Why the server refused the half (a submit or the day count): the message key, or null when it said nothing of it. */
export function halfDayRefusal(details: ReadonlyArray<{ field: string; code: string }>): string | null {
  const found = details.find(({ field }) => field === 'day_part');
  if (!found) return null;
  return HALF_DAY_REFUSALS.has(found.code) ? `leave:error.${found.code}` : 'leave:form.invalid';
}

// --- the type's own switch -----------------------------------------------------------------------------

export type HalfDayTypeRefusal = 'NOT_ALLOWED' | 'NEEDS_FULL_PAY';

/** Only the annual leave and the company's own types can allow half days at all (backend `Kept::half_day_type`). */
export function mayAllowHalfDays(type: Pick<LeaveType, 'code'> & Partial<Pick<LeaveType, 'origin'>>): boolean {
  return type.origin === 'COMPANY' || type.code.toLowerCase() === 'annual';
}

/**
 * Why a type version with "half days" ticked would be refused (mirror of the backend's check on `half_day_allowed`):
 * a type with pay tiers or an event date takes whole days only; until payroll reads the half, the type must be paid
 * in full. Null = it may be saved.
 */
export function halfDayTypeRefusal(facts: { allowed: boolean; tiered: boolean; event: boolean; paidInFull: boolean }): HalfDayTypeRefusal | null {
  if (!facts.allowed) return null;
  if (facts.tiered || facts.event) return 'NOT_ALLOWED';
  return facts.paidInFull ? null : 'NEEDS_FULL_PAY';
}

/** The server's refusal of `half_day_allowed` on a type; null when it said nothing of it. */
export function serverHalfDayTypeRefusal(details: ReadonlyArray<{ field: string; code: string }>): HalfDayTypeRefusal | null {
  const found = details.find(({ field }) => field === 'half_day_allowed');
  if (!found) return null;
  return found.code === 'NEEDS_FULL_PAY' ? 'NEEDS_FULL_PAY' : 'NOT_ALLOWED';
}
