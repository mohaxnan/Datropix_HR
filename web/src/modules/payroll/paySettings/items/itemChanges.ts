import type { ApiClient } from '@datropix/api-client';
import { useCallback } from 'react';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type CallOutcome, callApi, isUnsure, useApiLoad } from '@/lib/apiResult';
import { nameKey } from '../../entryName';
import { callDelete, payrollApi } from '../../payrollApi';
import type { PayItem, PayItemInput, PayItemKind, PayItemList, PayItemPatch } from '../../payrollTypes';

// Changes of the pay items (T-0280 S2, server: `payroll::pay_items`). A save without an answer is looked up, never guessed.

/** What became of a change of one row of the pay components. */
export type Outcome<T> =
  | { kind: 'saved'; item: T }
  /** Deleted, or joined into another name: there is nothing left to change. */
  | { kind: 'gone'; joined: boolean }
  /** Somebody else changed it first; `item` is how it stands now. Nothing was saved. */
  | { kind: 'stale'; item: T }
  /** Adding: the item is in the list since a try without an answer, but not as it is typed now. */
  | { kind: 'differs'; item: T }
  /** No answer came: the old state is the saved one, or nobody knows. */
  | { kind: 'notSaved' }
  | { kind: 'unknown' }
  | { kind: 'refused'; failure: ApiFailure };
export type ItemOutcome = Outcome<PayItem>;

export { isUnsure };
export const says = (failure: ApiFailure, code: string) => failure.details.some((detail) => detail.code === code);

/** Reads the list again: the items, or null when they cannot be read. The page shows them at once. */
export type ReadItems = () => Promise<readonly PayItem[] | null>;

export const cleanName = (text: string) => text.trim().replace(/\s+/g, ' ');

/** The item is as the change wanted it. */
function holds(item: PayItem, patch: PayItemPatch): boolean {
  const same = (sent: string | null | undefined, now: string | null) => sent == null || sent === (now ?? '');
  return (
    same(patch.name_ar, item.name_ar) &&
    same(patch.name_en, item.name_en) &&
    same(patch.description, item.description) &&
    same(patch.legal_basis, item.legal_basis) &&
    same(patch.legal_basis_note, item.legal_basis_note) &&
    (patch.stopped == null || patch.stopped === (item.stopped_at !== null))
  );
}

/** Changes one item from the state in `item`. The list is read again after every answer but a plain refusal. */
export async function changeItem(client: ApiClient, item: PayItem, change: Omit<PayItemPatch, 'expected_version'>, read: ReadItems): Promise<ItemOutcome> {
  const patch = { ...change, expected_version: item.version };
  const outcome = await callApi(() => payrollApi.updatePayItem(client, item.kind, item.code, patch));
  if (outcome.ok) return { kind: 'saved', item: outcome.data };
  const { failure } = outcome;
  if (says(failure, 'NAME_JOINED')) return { kind: 'gone', joined: true };
  if (failure.code === 'NOT_FOUND') return { kind: 'gone', joined: false };
  if (!isUnsure(failure) && !says(failure, 'STALE_VERSION')) return { kind: 'refused', failure };
  const items = await read();
  if (!items) return isUnsure(failure) ? { kind: 'unknown' } : { kind: 'refused', failure };
  const now = items.find(({ code }) => code === item.code);
  if (!now || now.joined_into) return { kind: 'gone', joined: Boolean(now) };
  if (holds(now, patch)) return { kind: 'saved', item: now };
  return now.version === item.version ? { kind: 'notSaved' } : { kind: 'stale', item: now };
}

/**
 * Adds an item. `known` = the codes on the screen when the form opened; `doubt` = an earlier try had no answer, so a name
 * that is taken now may be the one of that try.
 */
export async function addItem(client: ApiClient, input: PayItemInput, known: ReadonlySet<string>, doubt: boolean, read: ReadItems): Promise<ItemOutcome> {
  const outcome = await callApi(() => payrollApi.createPayItem(client, input));
  if (outcome.ok) return { kind: 'saved', item: outcome.data };
  const { failure } = outcome;
  const unsure = isUnsure(failure);
  if (!unsure && !(doubt && says(failure, 'NAME_TAKEN'))) return { kind: 'refused', failure };
  const items = await read();
  if (!items) return unsure ? { kind: 'unknown' } : { kind: 'refused', failure };
  const mine = items.find((item) => !known.has(item.code) && nameKey(item.name_ar) === nameKey(input.name_ar));
  // What was left empty counts too: it may have been taken out between the tries.
  const typed = { expected_version: 0, name_ar: input.name_ar, name_en: input.name_en ?? '', description: input.description ?? '', legal_basis: input.legal_basis, legal_basis_note: input.legal_basis_note ?? '' };
  if (mine) return { kind: holds(mine, typed) ? 'saved' : 'differs', item: mine };
  return unsure ? { kind: 'notSaved' } : { kind: 'refused', failure };
}

/** Deletes an item nobody used; a ready one can be put back. */
export async function removeItem(client: ApiClient, item: PayItem, read: ReadItems): Promise<ItemOutcome> {
  const outcome = await callDelete(() => payrollApi.deletePayItem(client, item.kind, item.code, item.version));
  if (outcome.ok || outcome.failure.code === 'NOT_FOUND') return { kind: 'saved', item };
  const { failure } = outcome;
  if (says(failure, 'NAME_JOINED')) return { kind: 'gone', joined: true };
  if (!isUnsure(failure) && !says(failure, 'STALE_VERSION')) return { kind: 'refused', failure };
  const items = await read();
  if (!items) return isUnsure(failure) ? { kind: 'unknown' } : { kind: 'refused', failure };
  const now = items.find(({ code }) => code === item.code);
  if (!now) return { kind: 'saved', item };
  return now.version === item.version ? { kind: 'notSaved' } : { kind: 'stale', item: now };
}

/** Puts a ready item back that was taken off the list. */
export async function restoreItem(client: ApiClient, { kind, code }: Pick<PayItem, 'kind' | 'code'>, read: ReadItems): Promise<ItemOutcome> {
  const outcome = await callApi(() => payrollApi.restorePayItem(client, kind, code));
  if (outcome.ok) return { kind: 'saved', item: outcome.data };
  const { failure } = outcome;
  // Not among the removed ones: somebody else may have put it back.
  if (!isUnsure(failure) && failure.code !== 'NOT_FOUND') return { kind: 'refused', failure };
  const items = await read();
  const now = items?.find((item) => item.code === code);
  if (now) return { kind: 'saved', item: now };
  return !isUnsure(failure) ? { kind: 'refused', failure } : items ? { kind: 'notSaved' } : { kind: 'unknown' };
}

/** The items of one kind, and how each stands for the pay group; `read` brings them up to date without taking the table away. */
export function usePayItems(kind: PayItemKind, group = '') {
  const client = useApiClient();
  const { state, reload, setData } = useApiLoad<PayItemList>(() => payrollApi.payItems(client, kind, group), [client, kind, group]);
  const read = useCallback<ReadItems>(async () => {
    const now: CallOutcome<PayItemList> = await callApi(() => payrollApi.payItems(client, kind, group));
    if (now.ok) setData(now.data);
    return now.ok ? now.data.items : null;
  }, [client, kind, group, setData]);
  return { state, reload, setData, read };
}
