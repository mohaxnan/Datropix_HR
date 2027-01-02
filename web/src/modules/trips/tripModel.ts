import { addDays, isCivilDate } from '@datropix/date-utils';
import type { Trip, TripAllowance, TripAllowances, TripForm, TripInput, TripStatus } from './tripTypes';

/**
 * Pure rules of a business trip (T-0270): what is typed, the refusals of the server and where each belongs, what the request itself
 * says. No amount is worked out here: the policy has one per allowance, and what a trip pays is the server's answer alone.
 */

export const TRIP_STATUSES: readonly TripStatus[] = ['PENDING', 'APPROVED', 'REJECTED', 'CANCELLED', 'WITHDRAWN'];
export const ALLOWANCES: readonly TripAllowance[] = ['ACCOMMODATION', 'TRANSPORT', 'FOOD'];
/** The names of the same three in a policy and in a request. */
export const FIELD_OF = { ACCOMMODATION: 'accommodation', TRANSPORT: 'transport', FOOD: 'food' } as const satisfies Record<TripAllowance, keyof TripAllowances>;
/** Contract: the purpose and the reason of a cancellation. */
export const TEXT = { min: 3, max: 300 } as const;
/** The server takes a first day at most this far from today, and no longer trip. */
export const MAX_DAYS = 366;

export const chosenOf = (allowances: TripAllowances): TripAllowance[] => ALLOWANCES.filter((one) => allowances[FIELD_OF[one]]);

/** Counted like the server: trimmed, in characters. */
export const fits = (text: string) => {
  const length = [...text.trim()].length;
  return length >= TEXT.min && length <= TEXT.max;
};

export interface TripValues {
  purpose: string;
  first_day: string;
  last_day: string;
  city_id: string;
  allowances: TripAllowances;
}
export type TripField = 'employee_id' | 'purpose' | 'first_day' | 'last_day' | 'city_id';
/** Keys of the trips strings. */
export type TripErrors = Partial<Record<TripField, string>>;

export const emptyTrip = (): TripValues => ({ purpose: '', first_day: '', last_day: '', city_id: '', allowances: { accommodation: false, transport: false, food: false } });

export function checkTrip(values: TripValues, today: string): TripErrors {
  const errors: TripErrors = {};
  const { first_day: first, last_day: last } = values;
  if (!values.purpose.trim()) errors.purpose = 'form.required';
  else if (!fits(values.purpose)) errors.purpose = 'refused.PURPOSE';
  if (!first) errors.first_day = 'form.required';
  else if (!isCivilDate(first)) errors.first_day = 'form.dateWrong';
  else if (first > addDays(today, MAX_DAYS) || first < addDays(today, -MAX_DAYS)) errors.first_day = 'refused.OUT_OF_RANGE';
  if (!last) errors.last_day = 'form.required';
  else if (!isCivilDate(last)) errors.last_day = 'form.dateWrong';
  else if (!errors.first_day && last < first) errors.last_day = 'refused.BEFORE_FIRST_DAY';
  else if (!errors.first_day && last >= addDays(first, MAX_DAYS)) errors.last_day = 'refused.TOO_LONG';
  if (!values.city_id) errors.city_id = 'form.required';
  return errors;
}

export const inputOf = (values: TripValues, employeeId?: string): TripInput => ({
  ...(employeeId ? { employee_id: employeeId } : {}),
  purpose: values.purpose.trim(),
  first_day: values.first_day,
  last_day: values.last_day,
  city_id: values.city_id,
  allowances: values.allowances,
});

/** Every refusal of a new request with a sentence under `refused`. */
const REFUSED = ['NOT_LINKED', 'BEFORE_FIRST_DAY', 'TOO_LONG', 'OUT_OF_RANGE', 'NO_TRIP_POLICY', 'CITY_NOT_IN_POLICY', 'TRIP_OVERLAPS', 'NOT_EMPLOYED', 'TRIPS_STOPPED'] as const;
const FIELDS: readonly string[] = ['employee_id', 'purpose', 'first_day', 'last_day', 'city_id'] satisfies TripField[];

/** A refused request: the errors on its fields; empty when the server said something this page has no words for. */
export function readRefusal(details: ReadonlyArray<{ field: string; code: string }>): TripErrors {
  const errors: TripErrors = {};
  for (const { field, code } of details) {
    if (!FIELDS.includes(field)) continue;
    if (field === 'purpose') errors.purpose = 'refused.PURPOSE';
    else if (REFUSED.some((known) => known === code)) errors[field as TripField] = `refused.${code}`;
  }
  return errors;
}

/** His policy, or the switch of trips, is not as it was when the form opened: it has to be read again. */
export const policyMoved = (errors: TripErrors) => errors.employee_id === 'refused.NO_TRIP_POLICY' || errors.employee_id === 'refused.TRIPS_STOPPED' || errors.city_id === 'refused.CITY_NOT_IN_POLICY';

/**
 * The chosen allowances that stop the last approval today, because their rule is not settled. `sure`: false for who may not see what
 * the policy pays there, since an allowance of 0 stops nothing.
 */
export function waitingFor(form: TripForm, values: Pick<TripValues, 'city_id' | 'allowances'>): { open: TripAllowance[]; sure: boolean } {
  const place = form.destinations.find(({ city }) => city.id === values.city_id)?.destination ?? null;
  const open = chosenOf(values.allowances).filter((one) => form.open_allowances.includes(one) && (!place || place[FIELD_OF[one]] > 0));
  return { open, sure: place !== null };
}

/** The same trip as the one that was sent, with the same allowances: one sent before he changed them is not this one. */
export const isSame = (trip: Trip, sent: TripInput) =>
  trip.status === 'PENDING' && trip.city.id === sent.city_id && trip.first_day === sent.first_day && trip.last_day === sent.last_day && trip.purpose === sent.purpose &&
  ALLOWANCES.every((one) => trip.allowances[FIELD_OF[one]] === sent.allowances[FIELD_OF[one]]);

/** What the request itself says: who decides reads it also where he may not read the trip. */
export interface TripFacts {
  city: string | null;
  first_day: string | null;
  last_day: string | null;
  days: number | null;
  allowances: TripAllowance[];
}
export function readTripFacts(facts: unknown): TripFacts {
  const all = facts && typeof facts === 'object' ? (facts as Record<string, unknown>) : {};
  const day = (key: string) => (typeof all[key] === 'string' && isCivilDate(all[key]) ? all[key] : null);
  const codes = typeof all.allowances === 'string' ? all.allowances.split(',') : [];
  return {
    city: typeof all.city === 'string' && all.city.trim() ? all.city : null,
    first_day: day('first_day'),
    last_day: day('last_day'),
    days: typeof all.days === 'number' && Number.isSafeInteger(all.days) && all.days > 0 ? all.days : null,
    allowances: ALLOWANCES.filter((one) => codes.includes(one)),
  };
}

/** Why an approved trip is not cancelled now: keys under `withdraw.refused`. */
export const WITHDRAW_REFUSED = ['OWN_RECORD', 'NOT_APPROVED', 'IN_PAYROLL', 'BANK_FILE_EXPORTED'] as const;
export type WithdrawRefusal = (typeof WITHDRAW_REFUSED)[number];
