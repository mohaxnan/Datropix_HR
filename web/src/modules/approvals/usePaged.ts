import type { DependencyList } from 'react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { type ApiFailure, type ClientResult, callApi, useApiLoad } from '@/lib/apiResult';

type Page<T> = { items: T[]; total?: number; page: { has_more: boolean; next_cursor?: string | null } };

/**
 * A cursor-paged list: the first page through `useApiLoad` (loading / failed / ready), then
 * "show more" appends the next pages. `replace` / `remove` update rows after a save without a refetch.
 * `More`: what the first page carries besides its rows (counts), found in `state.data`.
 */
export function usePaged<T, More = unknown>(load: (cursor?: string) => Promise<ClientResult<Page<T> & More>>, deps: DependencyList) {
  const first = useApiLoad(() => load(), deps);
  const [more, setMore] = useState<{ items: T[]; cursor: string | null; hasMore: boolean } | null>(null);
  const [loadingMore, setLoadingMore] = useState(false);
  const [moreFailure, setMoreFailure] = useState<ApiFailure | null>(null);
  const [edits, setEdits] = useState<{ map: (items: T[]) => T[] } | null>(null);

  /** One for each first page: a later page that was asked for before is not put under it. */
  const round = useRef(0);
  useEffect(() => {
    round.current += 1;
  }, [first.state]);

  // A new first page (reload / inputs changed) starts over.
  const [seen, setSeen] = useState(first.state);
  if (seen !== first.state) {
    setSeen(first.state);
    setMore(null);
    setEdits(null);
    setMoreFailure(null);
  }

  const base = first.state.status === 'ready' ? [...first.state.data.items, ...(more?.items ?? [])] : [];
  const items = edits ? edits.map(base) : base;
  const hasMore = more ? more.hasMore : first.state.status === 'ready' && first.state.data.page.has_more;
  const cursor = more ? more.cursor : first.state.status === 'ready' ? (first.state.data.page.next_cursor ?? null) : null;

  const loadMore = useCallback(async () => {
    if (!cursor) return;
    setLoadingMore(true);
    setMoreFailure(null);
    const mine = round.current;
    const outcome = await callApi(() => load(cursor));
    setLoadingMore(false);
    if (mine !== round.current) return;
    if (!outcome.ok) {
      setMoreFailure(outcome.failure);
      return;
    }
    setMore((prev) => ({
      items: [...(prev?.items ?? []), ...outcome.data.items],
      cursor: outcome.data.page.next_cursor ?? null,
      hasMore: outcome.data.page.has_more,
    }));
    // eslint-disable-next-line react-hooks/exhaustive-deps -- `load` follows the caller's deps
  }, [cursor, ...deps]);

  const update = useCallback((map: (items: T[]) => T[]) => {
    setEdits((prev) => ({ map: (items: T[]) => map(prev ? prev.map(items) : items) }));
  }, []);

  return {
    state: first.state,
    reload: first.reload,
    items,
    hasMore,
    loadMore,
    loadingMore,
    moreFailure,
    update,
  };
}
