import type { ClientResult } from './apiResult';

type Page<T> = { items: T[]; page: { has_more: boolean; next_cursor?: string | null } };

/**
 * Every row of a list, page after page, for a screen that decides something by what is not in it. So it is all of them
 * or a failure, never a part.
 */
export async function readAllPages<T extends { id: string }>(read: (cursor?: string) => Promise<ClientResult<Page<T>>>): Promise<ClientResult<T[]>> {
  const found = new Map<string, T>();
  const seen = new Set<string>();
  let cursor: string | undefined;
  for (;;) {
    const page = await read(cursor);
    if (!page.response.ok || !page.data) return { error: page.error, response: page.response };
    for (const row of page.data.items) found.set(row.id, row);
    if (!page.data.page.has_more) return { data: [...found.values()], response: page.response };
    const next = page.data.page.next_cursor;
    // More is promised without a way to it: the list is not complete, and must not look so.
    if (!next || seen.has(next)) throw new Error('no way to the next page');
    seen.add(next);
    cursor = next;
  }
}
