import { addDays, isCivilDate } from '@datropix/date-utils';
import { readUnits } from '@/lib/numbers';
import type { Trip, TripAllowance, TripAllowances, TripAmountInput, TripInput, TripStatus } from './tripTypes';

/**
 * Pure rules of a business trip (T-0270): what is typed, the refusals of the server and where each belongs, what the request itself
 * says. No amount is worked out here: what the policy gives for a trip, and how, is the server's answer alone.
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
const REFUSED = ['NOT_LINKED', 'BEFORE_FIRST_DAY', 'TOO_LONG', 'OUT_OF_RANGE', 'TRIP_OVERLAPS', 'NOT_EMPLOYED', 'TRIPS_STOPPED', 'NOT_FOUND'] as const;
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

/** The cities, or the switch of trips, are not as they were when the form opened: it has to be read again. */
export const formMoved = (errors: TripErrors) => errors.employee_id === 'refused.TRIPS_STOPPED' || errors.city_id === 'refused.NOT_FOUND';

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
export const WITHDRAW_REFUSED = ['OWN_RECORD', 'NOT_APPROVED', 'IN_PAYROLL', 'BANK_FILE_EXPORTED', 'IN_SETTLEMENT'] as const;
export type WithdrawRefusal = (typeof WITHDRAW_REFUSED)[number];

// --- what HR says about the amount (T-0270) -----------------------------------------------------------

/** He got it outside payroll: no run pays it. */
export const paidOutside = (trip: Pick<Trip, 'amount_change'>): boolean => trip.amount_change?.paid_outside_run === true;
/** HR typed the amount in place of the policy's. */
export const typedAmount = (trip: Pick<Trip, 'amount_change'>): number | null => trip.amount_change?.amount ?? null;
/** Nobody has an amount for it, and somebody has to type one. */
export const needsAmount = (trip: Pick<Trip, 'problem' | 'status' | 'amount_change'>): boolean => trip.problem !== null && (trip.status === 'PENDING' || trip.status === 'APPROVED') && !paidOutside(trip);
/** From the approval on an amount stays: only whether it was paid outside payroll can still be said. */
export const amountStays = (trip: Pick<Trip, 'amount' | 'status'>): boolean => trip.status === 'APPROVED' && trip.amount !== null;

export interface AmountValues {
  /** Another amount than the policy's. */
  typed: boolean;
  amount: string;
  outside: boolean;
  note: string;
}
export type AmountErrors = Partial<Record<'amount' | 'note', string>>;

/** Contract: 0 to 10,000,000 SAR. */
const AMOUNT_MOST = 1_000_000_000;
const sarOf = (text: string): number | null => readUnits(text, { decimals: 2, digits: 8, money: true });

/** What is typed, checked as the server does; `body` null: something is wrong. */
export function checkTripAmount(values: AmountValues, trip: Trip): { errors: AmountErrors; body: TripAmountInput | null } {
  const errors: AmountErrors = {};
  const stays = amountStays(trip);
  const read = values.typed ? sarOf(values.amount) : null;
  // After the approval the amount is sent again as it was typed: another one is refused.
  const amount = stays ? typedAmount(trip) : read;
  if (!stays && values.typed) {
    if (!values.amount.trim()) errors.amount = 'form.required';
    else if (read === null || read > AMOUNT_MOST) errors.amount = 'setAmount.wrong';
  }
  const why = amount !== null || values.outside || (values.typed && !stays);
  if (why && !fits(values.note)) errors.note = 'form.textHint';
  if (Object.keys(errors).length > 0) return { errors, body: null };
  return { errors, body: { amount, paid_outside_run: values.outside, note: why ? values.note.trim() : null } };
}

/** What was sent is what stands there now: its answer was lost. */
export const amountStands = (now: Trip, sent: TripAmountInput): boolean =>
  typedAmount(now) === (sent.amount ?? null) && paidOutside(now) === sent.paid_outside_run && (sent.note == null || now.amount_change?.note === sent.note);

/** Why the amount is not changed now: keys under `setAmount.refused`. */
export const AMOUNT_REFUSED = ['OWN_RECORD', 'NOT_OPEN', 'BEING_APPROVED', 'IN_PAYROLL', 'BANK_FILE_EXPORTED', 'IN_SETTLEMENT', 'ALREADY_APPROVED', 'PARTY_TO_THE_TRIP'] as const;
export type AmountRefusal = (typeof AMOUNT_REFUSED)[number];
