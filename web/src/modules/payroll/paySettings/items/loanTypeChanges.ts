import type { ApiClient } from '@datropix/api-client';
import { useCallback } from 'react';
import { useApiClient } from '@/lib/api';
import { callApi, useApiLoad } from '@/lib/apiResult';
import { loansApi } from '@/modules/loans/loansApi';
import type { LoanPayoutWay, LoanType, LoanTypeEntityInput, LoanTypeInput, LoanTypeList, LoanTypePatch } from '@/modules/loans/loanTypes';
import { callDelete } from '../../payrollApi';
import { type Outcome, isUnsure, says } from './itemChanges';

/** How the money of a loan can reach the employee, in the order of the page. */
export const PAYOUT_WAYS: readonly LoanPayoutWay[] = ['IN_RUN', 'OUTSIDE'];

// Changes of the company's types of loan (T-0279 S4, server: `loans::types`). A save without an answer is looked up, as for
// the pay items.

export type TypeOutcome = Outcome<LoanType>;
/** Reads the list again: the types, or null when they cannot be read. The page shows them at once. */
export type ReadTypes = () => Promise<readonly LoanType[] | null>;

/** What the form holds of a type. */
export type TypeValues = Pick<LoanType, 'name_ar' | 'name_en' | 'payout_ways' | 'default_payout'> & { description: string };
export type TypeField = 'name_en' | 'name_ar' | 'description' | 'payout';
type TypeChange = Omit<LoanTypePatch, 'expected_version'>;

export const typeValues = (type: LoanType): TypeValues => ({
  name_ar: type.name_ar,
  name_en: type.name_en,
  description: type.description ?? '',
  payout_ways: type.payout_ways,
  default_payout: type.default_payout,
});

const sameWays = (a: readonly LoanPayoutWay[], b: readonly LoanPayoutWay[]) => a.length === b.length && a.every((way) => b.includes(way));

/** The fields in which two states differ. */
export function differences(a: TypeValues, b: TypeValues): TypeField[] {
  return [
    ...(['name_en', 'name_ar', 'description'] as const).filter((field) => a[field] !== b[field]),
    ...(a.default_payout !== b.default_payout || !sameWays(a.payout_ways, b.payout_ways) ? (['payout'] as const) : []),
  ];
}

/** `fields` of these values; the ways and their default always go together. */
export function pickFields(values: TypeValues, fields: readonly TypeField[]): Partial<TypeValues> {
  return {
    ...Object.fromEntries(fields.flatMap((field) => (field === 'payout' ? [] : [[field, values[field]]]))),
    ...(fields.includes('payout') ? { payout_ways: values.payout_ways, default_payout: values.default_payout } : {}),
  };
}

/** The type is as the change wanted it. */
function holds(type: LoanType, { stopped, ...fields }: TypeChange): boolean {
  const now = typeValues(type);
  return differences(now, { ...now, ...(fields as Partial<TypeValues>) }).length === 0 && (stopped == null || stopped === (type.stopped_at !== null));
}

/** Changes one type from the state in `type`. The list is read again after every answer but a plain refusal. */
export async function changeType(client: ApiClient, type: LoanType, change: TypeChange, read: ReadTypes): Promise<TypeOutcome> {
  const outcome = await callApi(() => loansApi.changeType(client, type.id, { ...change, expected_version: type.version }));
  if (outcome.ok) return { kind: 'saved', item: outcome.data };
  const { failure } = outcome;
  if (failure.code === 'NOT_FOUND') return { kind: 'gone', joined: false };
  if (!isUnsure(failure) && !says(failure, 'STALE_VERSION')) return { kind: 'refused', failure };
  const types = await read();
  if (!types) return isUnsure(failure) ? { kind: 'unknown' } : { kind: 'refused', failure };
  const now = types.find(({ id }) => id === type.id);
  if (!now) return { kind: 'gone', joined: false };
  if (holds(now, change)) return { kind: 'saved', item: now };
  return now.version === type.version ? { kind: 'notSaved' } : { kind: 'stale', item: now };
}

/** What a legal entity states of a type: on or off, and the ways. Left out = as it is now; null = as the company has it. */
export interface OfEntity {
  stopped?: boolean | null;
  payout?: Pick<TypeValues, 'payout_ways' | 'default_payout'> | null;
}

/** All that the entity states once `change` is made. */
function statedAfter(type: LoanType, { stopped, payout }: OfEntity): Omit<LoanTypeEntityInput, 'expected_version'> {
  const own = type.of_entity;
  const ways = payout === undefined ? (own && !own.payout_inherited ? type : null) : payout;
  return {
    stopped: stopped === undefined ? (own && !own.switch_inherited ? type.stopped_at !== null : null) : stopped,
    payout_ways: ways?.payout_ways ?? null,
    default_payout: ways?.default_payout ?? null,
  };
}

/** Changes what one legal entity states of a type, from the state in `type` (T-0280 S4c). */
export async function changeTypeOfEntity(client: ApiClient, type: LoanType, entityId: string, change: OfEntity, read: ReadTypes): Promise<TypeOutcome> {
  const wanted = statedAfter(type, change);
  const version = type.of_entity?.version ?? 0;
  const outcome = await callApi(() => loansApi.setTypeOfEntity(client, type.id, entityId, { ...wanted, expected_version: version }));
  if (outcome.ok) return { kind: 'saved', item: outcome.data };
  const { failure } = outcome;
  if (failure.code === 'NOT_FOUND') return { kind: 'gone', joined: false };
  if (!isUnsure(failure) && !says(failure, 'STALE_VERSION')) return { kind: 'refused', failure };
  const types = await read();
  if (!types) return isUnsure(failure) ? { kind: 'unknown' } : { kind: 'refused', failure };
  const now = types.find(({ id }) => id === type.id);
  if (!now) return { kind: 'gone', joined: false };
  const stated = statedAfter(now, {});
  const same = stated.stopped === wanted.stopped && stated.default_payout === wanted.default_payout && sameWays(stated.payout_ways ?? [], wanted.payout_ways ?? []);
  if (same) return { kind: 'saved', item: now };
  return (now.of_entity?.version ?? 0) === version ? { kind: 'notSaved' } : { kind: 'stale', item: now };
}

/**
 * Adds a type. `known` = the types on the screen when the form opened; `doubt` = an earlier try had no answer, so a name
 * that is taken now may be the one of that try.
 */
export async function addType(client: ApiClient, values: TypeValues, known: ReadonlySet<string>, doubt: boolean, read: ReadTypes): Promise<TypeOutcome> {
  const { description, ...rest } = values;
  const input: LoanTypeInput = { ...rest, ...(description ? { description } : {}) };
  const outcome = await callApi(() => loansApi.addType(client, input));
  if (outcome.ok) return { kind: 'saved', item: outcome.data };
  const { failure } = outcome;
  const unsure = isUnsure(failure);
  if (!unsure && !(doubt && says(failure, 'NAME_TAKEN'))) return { kind: 'refused', failure };
  const types = await read();
  if (!types) return unsure ? { kind: 'unknown' } : { kind: 'refused', failure };
  const same = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();
  const mine = types.find((type) => !known.has(type.id) && (same(type.name_ar, values.name_ar) || same(type.name_en, values.name_en)));
  if (mine) return { kind: differences(typeValues(mine), values).length === 0 ? 'saved' : 'differs', item: mine };
  return unsure ? { kind: 'notSaved' } : { kind: 'refused', failure };
}

/** Deletes a type no loan ever had. */
export async function removeType(client: ApiClient, type: LoanType, read: ReadTypes): Promise<TypeOutcome> {
  const outcome = await callDelete(() => loansApi.removeType(client, type.id, type.version));
  if (outcome.ok || outcome.failure.code === 'NOT_FOUND') return { kind: 'saved', item: type };
  const { failure } = outcome;
  if (!isUnsure(failure) && !says(failure, 'STALE_VERSION')) return { kind: 'refused', failure };
  const types = await read();
  if (!types) return isUnsure(failure) ? { kind: 'unknown' } : { kind: 'refused', failure };
  const now = types.find(({ id }) => id === type.id);
  if (!now) return { kind: 'saved', item: type };
  return now.version === type.version ? { kind: 'notSaved' } : { kind: 'stale', item: now };
}

/** The company's types, or as one legal entity has them; `read` brings them up to date without taking the table away. */
export function useLoanTypes(entityId?: string) {
  const client = useApiClient();
  const { state, reload, setData } = useApiLoad<LoanTypeList>(() => loansApi.types(client, { legal_entity_id: entityId }), [client, entityId]);
  const read = useCallback<ReadTypes>(async () => {
    const now = await callApi(() => loansApi.types(client, { legal_entity_id: entityId }));
    if (now.ok) setData(now.data);
    return now.ok ? now.data.items : null;
  }, [client, entityId, setData]);
  return { state, reload, setData, read };
}
