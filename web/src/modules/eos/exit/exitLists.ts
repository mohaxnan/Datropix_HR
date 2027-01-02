import type { ApiClient } from '@datropix/api-client';
import type { ClientResult } from '@/lib/apiResult';
import { eosApi } from '../eosApi';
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

/** All open cases, newest first: drafts and those under way. */
export async function loadOpenCases(client: ApiClient): Promise<ClientResult<{ items: ExitCase[]; truncated: boolean }>> {
  const [drafts, underWay] = await Promise.all([allPages((cursor) => exitApi.list(client, { status: 'DRAFT', limit: 200, cursor })), allPages((cursor) => exitApi.list(client, { status: 'IN_PROGRESS', limit: 200, cursor }))]);
  if (!drafts.data) return drafts;
  if (!underWay.data) return underWay;
  // A case confirmed between the two answers is in both: the later state stands.
  const byId = new Map([...drafts.data.items, ...underWay.data.items].map((one) => [one.id, one]));
  return {
    data: { items: [...byId.values()].sort((a, b) => b.created_at.localeCompare(a.created_at)), truncated: drafts.data.truncated || underWay.data.truncated },
    response: underWay.response,
  };
}

/** Settlement id → whether its payment is recorded, for the confirmed ones. What is missing from it is not known. */
export async function loadPaid(client: ApiClient): Promise<ClientResult<Map<string, boolean>>> {
  const all = await allPages((cursor) => eosApi.list(client, { status: 'CONFIRMED', cursor }));
  return all.data ? { data: new Map(all.data.items.map((one) => [one.id, !!one.payment])), response: all.response } : { error: all.error, response: all.response };
}
