import type { ApiClient } from '@datropix/api-client';
import type { ClientResult } from '@/lib/apiResult';
import { eosApi } from '../eosApi';
import type { Settlement } from '../eosTypes';
import { exitApi } from './exitApi';
import type { ExitCase } from './exitModel';

type Page<T> = { items: T[]; page: { has_more: boolean; next_cursor?: string | null } };
/** More pages than this are not read at once; the page then says that it does not show all. */
const MAX_PAGES = 25;

/** Every page of a list, one after the other. The first failure is the answer: half a list is never counted as the whole. */
async function allPages<T>(load: (cursor?: string) => Promise<ClientResult<Page<T>>>): Promise<ClientResult<{ items: T[]; truncated: boolean }>> {
  const items: T[] = [];
  let cursor: string | undefined;
  for (let read = 1; ; read += 1) {
    const result = await load(cursor);
    if (!result.response.ok || !result.data) return { error: result.error, response: result.response };
    items.push(...result.data.items);
    cursor = result.data.page.has_more ? (result.data.page.next_cursor ?? undefined) : undefined;
    if (!cursor || read === MAX_PAGES) return { data: { items, truncated: !!cursor }, response: result.response };
  }
}

/**
 * Every case, the nearest last working day first. Asked for without a status: the order of the server is the day a case was
 * opened, so one that is confirmed between two pages is still read exactly once.
 */
export async function loadCases(client: ApiClient): Promise<ClientResult<{ items: ExitCase[]; truncated: boolean }>> {
  const all = await allPages((cursor) => exitApi.list(client, { limit: 200, ...(cursor ? { cursor } : {}) }));
  if (!all.data) return all;
  const items = [...all.data.items].sort((a, b) => a.last_working_day.localeCompare(b.last_working_day) || a.created_at.localeCompare(b.created_at));
  return { data: { items, truncated: all.data.truncated }, response: all.response };
}

/** The settlements by id: amount and payment stand there alone. What is missing from it is not known. */
export async function loadSettlements(client: ApiClient): Promise<ClientResult<Map<string, Settlement>>> {
  const all = await allPages((cursor) => eosApi.list(client, { limit: 200, cursor }));
  return all.data ? { data: new Map(all.data.items.map((one) => [one.id, one])), response: all.response } : { error: all.error, response: all.response };
}
