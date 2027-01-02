import type { ApiClient } from '@datropix/api-client';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { readUnits } from '@/lib/numbers';
import { nameKey, nameProblem } from '../../entryName';
import { callDelete, payrollApi } from '../../payrollApi';
import { sarInputValue } from '../../payrollModel';
import type { TripPolicy, TripPolicyInput, TripPolicySummary, TripStayBasis } from '../../payrollTypes';
import { cleanName, isUnsure, says } from '../items/itemChanges';

// The business trip policies (T-0283, server: `payroll::trip_policies`). A policy is saved whole, with one version: when somebody
// else saved first, his changes come into the form beside what is typed, and what they are is said before it is sent again.

export const STAY: readonly TripStayBasis[] = ['PER_DAY', 'PER_NIGHT'];
/** Contract `TripPolicyInput`, `TripDestinationInput`. */
export const MAX_TRIP_NAME = 100;
export const MAX_TRAVEL_DAYS = 365;
const MAX_AMOUNT = 1_000_000_000;
const MAX_DESTINATIONS = 200;

export const AMOUNTS = ['accommodation', 'transport', 'food'] as const;
export type Amount = (typeof AMOUNTS)[number];
export type PlaceField = 'city' | 'days' | Amount;

/** A destination as it is typed. */
export interface PlaceDraft extends Record<'days' | Amount, string> {
  /** Of the row on the screen. */
  key: string;
  /** The id of the city; '' = not chosen yet. */
  city: string;
}
/** An employee of the policy, as the form shows him. */
export interface TripPerson {
  id: string;
  code: string;
  name_ar: string;
  name_en: string;
  active: boolean;
}
export interface TripDraft {
  name: string;
  basis: TripStayBasis;
  places: readonly PlaceDraft[];
  people: readonly TripPerson[];
}

let rows = 0;
export const newPlace = (): PlaceDraft => ({ key: `new-${(rows += 1)}`, city: '', days: '0', accommodation: '0', transport: '0', food: '0' });

/** What the form starts with; null = a new policy. */
export const draftOf = (policy: TripPolicy | null): TripDraft => ({
  name: policy?.name ?? '',
  basis: policy?.stay_basis ?? 'PER_DAY',
  places: (policy?.destinations ?? []).map((one) => ({
    key: one.city_id,
    city: one.city_id,
    days: String(one.travel_days),
    accommodation: sarInputValue(one.accommodation),
    transport: sarInputValue(one.transport),
    food: sarInputValue(one.food),
  })),
  people: (policy?.employees ?? []).map(({ employee, active }) => ({ id: employee.id, code: employee.employee_code, name_ar: employee.full_name_ar, name_en: employee.full_name_en, active })),
});

/** An empty field is 0. null = not a number, or over the limit. */
const within = (typed: string, most: number, limits: Parameters<typeof readUnits>[1]): number | null => {
  if (!typed.trim()) return 0;
  const units = readUnits(typed, limits);
  return units !== null && units >= 0 && units <= most ? units : null;
};
export const readDays = (typed: string) => within(typed, MAX_TRAVEL_DAYS, { decimals: 0, digits: 3 });
export const readAmount = (typed: string) => within(typed, MAX_AMOUNT, { decimals: 2, digits: 8, money: true });

/** The three amounts added, whatever the days; null while one of them cannot be read. */
export function totalOf(place: PlaceDraft): number | null {
  const amounts = AMOUNTS.map((field) => readAmount(place[field]));
  return amounts.every((amount) => amount !== null) ? amounts.reduce((sum, amount) => sum + amount, 0) : null;
}

const samePlace = (a: PlaceDraft | undefined, b: PlaceDraft | undefined): boolean => {
  if (!a || !b) return a === b;
  const value = (place: PlaceDraft) => JSON.stringify([place.city, readDays(place.days) ?? place.days, ...AMOUNTS.map((field) => readAmount(place[field]) ?? place[field])]);
  return value(a) === value(b);
};
const samePlaces = (a: TripDraft, b: TripDraft) => a.places.length === b.places.length && a.places.every((place, n) => samePlace(place, b.places[n]));
const samePeople = (a: TripDraft, b: TripDraft) => {
  const ids = new Set(a.people.map(({ id }) => id));
  return ids.size === b.people.length && b.people.every(({ id }) => ids.has(id));
};
export const sameDraft = (a: TripDraft, b: TripDraft) => cleanName(a.name) === cleanName(b.name) && a.basis === b.basis && samePlaces(a, b) && samePeople(a, b);

/** What somebody else changed meanwhile; `cities`: the destinations by city. */
export interface Taken {
  name: boolean;
  basis: boolean;
  people: boolean;
  cities: readonly string[];
}

/**
 * What is typed, over the policy of now instead of the one the typing began on. A value somebody else changed is his; the rest
 * stays as typed. Of the employees both changes count: who was added and who was taken out here is so in the new list too.
 */
export function rebased(typed: TripDraft, base: TripDraft, now: TripDraft): { draft: TripDraft; taken: Taken } {
  const byCity = (draft: TripDraft) => new Map(draft.places.filter(({ city }) => city).map((place) => [place.city, place]));
  const [before, after] = [byCity(base), byCity(now)];
  const cities = [...new Set([...before.keys(), ...after.keys()])].filter((city) => !samePlace(before.get(city), after.get(city)));
  const theirs = new Set(cities);
  const here = new Set(typed.places.map(({ city }) => city));
  const places = [
    ...typed.places.flatMap((place) => {
      if (!theirs.has(place.city)) return [place];
      const other = after.get(place.city);
      return other ? [{ ...other, key: place.key }] : [];
    }),
    ...now.places.filter(({ city }) => theirs.has(city) && !here.has(city)),
  ];
  const ids = (draft: TripDraft) => new Set(draft.people.map(({ id }) => id));
  const [began, mine, current] = [ids(base), ids(typed), ids(now)];
  const people = [...now.people.filter(({ id }) => mine.has(id) || !began.has(id)), ...typed.people.filter(({ id }) => !began.has(id) && !current.has(id))];
  const taken = { name: base.name !== now.name, basis: base.basis !== now.basis, people: !samePeople(base, now), cities };
  return { draft: { name: taken.name ? now.name : typed.name, basis: taken.basis ? now.basis : typed.basis, places, people }, taken };
}

export interface TripErrors {
  /** i18n keys. */
  name?: string;
  places: ReadonlyMap<string, Partial<Record<PlaceField, string>>>;
}
export const NO_ERRORS: TripErrors = { places: new Map() };
export const hasErrors = ({ name, places }: TripErrors) => Boolean(name) || places.size > 0;

export function checkDraft(draft: TripDraft): TripErrors {
  const places = new Map<string, Partial<Record<PlaceField, string>>>();
  for (const place of draft.places) {
    const wrong: Partial<Record<PlaceField, string>> = {};
    if (!place.city) wrong.city = 'paySettings.items.required';
    if (readDays(place.days) === null) wrong.days = 'paySettings.expenses.trip.place.daysWrong';
    for (const field of AMOUNTS) if (readAmount(place[field]) === null) wrong[field] = 'paySettings.expenses.cost.invalid';
    if (Object.keys(wrong).length > 0) places.set(place.key, wrong);
  }
  return { name: nameProblem(draft.name, MAX_TRIP_NAME) ?? undefined, places };
}

/** One more destination can be added: each has its city, and the limit is not reached. */
export const mayAddPlace = ({ places }: TripDraft) => places.length < MAX_DESTINATIONS && places.every(({ city }) => city);

/** Of a draft that was checked. */
export const inputOf = (draft: TripDraft): TripPolicyInput => ({
  name: cleanName(draft.name),
  stay_basis: draft.basis,
  destinations: draft.places.map((place) => ({
    city_id: place.city,
    travel_days: readDays(place.days) ?? 0,
    accommodation: readAmount(place.accommodation) ?? 0,
    transport: readAmount(place.transport) ?? 0,
    food: readAmount(place.food) ?? 0,
  })),
  employee_ids: draft.people.map(({ id }) => id),
});

/** Why somebody cannot be in the policy. `where`: the name of the policy he has; null = it could not be read. */
export interface Refused {
  why: 'other' | 'gone';
  people: ReadonlyArray<{ person: TripPerson; where: string | null }>;
}

export type TripOutcome<Item = TripPolicy> =
  | { kind: 'saved'; item: Item }
  /** Somebody else changed it first. Nothing was saved. */
  | { kind: 'stale'; item: Item }
  /**
   * Adding: since a try without an answer there is a policy with this name, and it is not what is typed. It may be that try or the
   * policy of somebody else, so it is never replaced by what is typed: only its name is said, and it can be opened.
   */
  | { kind: 'exists'; item: Item }
  /** Somebody else deleted it. */
  | { kind: 'gone' }
  | { kind: 'notSaved' }
  | { kind: 'unknown' }
  | { kind: 'people'; refused: Refused }
  | { kind: 'nameTaken' }
  | { kind: 'refused'; failure: ApiFailure };

/** Reads the policies again and shows them; null when they cannot be read. */
export type ReadPolicies = () => Promise<readonly TripPolicySummary[] | null>;

/** A policy with its employees; 'gone' = there is none, null = it cannot be read. */
export async function readPolicy(client: ApiClient, id: string): Promise<TripPolicy | 'gone' | null> {
  const outcome = await callApi(() => payrollApi.tripPolicy(client, id));
  if (outcome.ok) return outcome.data;
  return outcome.failure.code === 'NOT_FOUND' ? 'gone' : null;
}

/** The names of the policies these people have; the list has only counts, so the policies are read one after the other. */
async function policyNames(client: ApiClient, people: readonly TripPerson[], read: ReadPolicies): Promise<ReadonlyMap<string, string>> {
  const names = new Map<string, string>();
  for (const { id, employee_count: count } of (await read()) ?? []) {
    if (names.size === people.length) break;
    const policy = count > 0 ? await readPolicy(client, id) : null;
    if (policy === null || policy === 'gone') continue;
    const has = new Set(policy.employees.map(({ employee }) => employee.id));
    for (const person of people) if (has.has(person.id)) names.set(person.id, policy.name);
  }
  return names;
}

/** The employees of `codes`' details (`employee_ids[n]`) in the draft that was sent. */
const named = (failure: ApiFailure, code: string, draft: TripDraft): TripPerson[] =>
  failure.details.flatMap((detail) => {
    const place = detail.code === code ? /^employee_ids\[(\d+)\]$/.exec(detail.field) : null;
    return place ? (draft.people[Number(place[1])] ?? []) : [];
  });

async function refusal(client: ApiClient, failure: ApiFailure, draft: TripDraft, read: ReadPolicies): Promise<TripOutcome> {
  if (failure.details.some(({ field, code }) => field === 'name' && code === 'NAME_TAKEN')) return { kind: 'nameTaken' };
  const taken = named(failure, 'IN_OTHER_POLICY', draft);
  if (taken.length > 0) {
    const where = await policyNames(client, taken, read);
    return { kind: 'people', refused: { why: 'other', people: taken.map((person) => ({ person, where: where.get(person.id) ?? null })) } };
  }
  const left = named(failure, 'NOT_FOUND', draft);
  if (left.length > 0) return { kind: 'people', refused: { why: 'gone', people: left.map((person) => ({ person, where: null })) } };
  return { kind: 'refused', failure };
}

/**
 * Adds a policy. `known` = the policies on the screen when the form opened; `doubt` = an earlier try had no answer, so a name that
 * is taken now may be the one of that try.
 */
export async function addPolicy(client: ApiClient, draft: TripDraft, known: ReadonlySet<string>, doubt: boolean, read: ReadPolicies): Promise<TripOutcome> {
  const outcome = await callApi(() => payrollApi.addTripPolicy(client, inputOf(draft)));
  if (outcome.ok) return { kind: 'saved', item: outcome.data };
  const { failure } = outcome;
  const unsure = isUnsure(failure);
  if (!unsure && !(doubt && says(failure, 'NAME_TAKEN'))) return refusal(client, failure, draft, read);
  const policies = await read();
  if (!policies) return unsure ? { kind: 'unknown' } : { kind: 'nameTaken' };
  const found = policies.find(({ id, name }) => !known.has(id) && nameKey(name) === nameKey(draft.name));
  const there = found ? await readPolicy(client, found.id) : 'gone';
  if (there === 'gone') return unsure ? { kind: 'notSaved' } : { kind: 'nameTaken' };
  if (!there) return unsure ? { kind: 'unknown' } : { kind: 'nameTaken' };
  return { kind: sameDraft(draftOf(there), draft) ? 'saved' : 'exists', item: there };
}

/** Puts the draft in the place of the policy `from`, which it was typed over. */
export async function replacePolicy(client: ApiClient, from: TripPolicy, draft: TripDraft, read: ReadPolicies): Promise<TripOutcome> {
  const outcome = await callApi(() => payrollApi.replaceTripPolicy(client, from.id, { ...inputOf(draft), expected_version: from.version }));
  if (outcome.ok) return { kind: 'saved', item: outcome.data };
  const { failure } = outcome;
  const unsure = isUnsure(failure);
  if (failure.code === 'NOT_FOUND') {
    await read();
    return { kind: 'gone' };
  }
  if (!unsure && !says(failure, 'STALE_VERSION')) return refusal(client, failure, draft, read);
  const [now] = await Promise.all([readPolicy(client, from.id), read()]);
  if (!now) return unsure ? { kind: 'unknown' } : { kind: 'refused', failure };
  if (now === 'gone') return { kind: 'gone' };
  if (sameDraft(draftOf(now), draft)) return { kind: 'saved', item: now };
  return now.version === from.version ? { kind: 'notSaved' } : { kind: 'stale', item: now };
}

export async function removePolicy(client: ApiClient, policy: TripPolicySummary, read: ReadPolicies): Promise<TripOutcome<TripPolicySummary>> {
  const outcome = await callDelete(() => payrollApi.deleteTripPolicy(client, policy.id, policy.version));
  if (outcome.ok || outcome.failure.code === 'NOT_FOUND') return { kind: 'saved', item: policy };
  const { failure } = outcome;
  const unsure = isUnsure(failure);
  if (!unsure && !says(failure, 'STALE_VERSION')) return { kind: 'refused', failure };
  const policies = await read();
  if (!policies) return unsure ? { kind: 'unknown' } : { kind: 'refused', failure };
  const now = policies.find(({ id }) => id === policy.id);
  if (!now) return { kind: 'saved', item: policy };
  return now.version === policy.version ? { kind: 'notSaved' } : { kind: 'stale', item: now };
}
