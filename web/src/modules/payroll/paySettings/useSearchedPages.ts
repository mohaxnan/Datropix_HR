import { useEffect, useState } from 'react';
import { type ClientResult, callApi, useApiLoad } from '@/lib/apiResult';

const LIST_SIZE = 50;
const SEARCH_DELAY_MS = 300;

interface Page<T> {
  items: T[];
  total: number;
  page: { has_more: boolean; next_cursor?: string | null };
}
/** What every page is asked for with. */
export interface PageQuery {
  q?: string;
  limit: number;
  cursor?: string;
}

/** A list that is read a page at a time; the server searches. `key`: what else the list depends on (its filters, the client). */
export function useSearchedPages<T>(read: (query: PageQuery) => Promise<ClientResult<Page<T>>>, key: readonly unknown[]) {
  const [typed, setTyped] = useState('');
  const [search, setSearch] = useState('');
  // The list is asked for when the typing pauses, not at every letter.
  useEffect(() => {
    const timer = setTimeout(() => setSearch(typed.trim()), SEARCH_DELAY_MS);
    return () => clearTimeout(timer);
  }, [typed]);

  const query: PageQuery = { q: search || undefined, limit: LIST_SIZE };
  const { state, reload } = useApiLoad<Page<T>>(() => read(query), [search, ...key]);
  const first = state.status === 'ready' ? state.data : null;
  // The pages after the first one, as long as they follow it.
  const [added, setAdded] = useState<{ after: typeof first; items: T[]; next: string | null; state: 'idle' | 'loading' | 'failed' } | null>(null);
  const further = first && added?.after === first ? added : null;
  const people = first ? [...first.items, ...(further?.items ?? [])] : [];
  const next = further ? further.next : first?.page.has_more ? (first.page.next_cursor ?? null) : null;

  async function showMore() {
    if (!first || !next || further?.state === 'loading') return;
    const before = { after: first, items: further?.items ?? [], next };
    setAdded({ ...before, state: 'loading' });
    const outcome = await callApi(() => read({ ...query, cursor: next }));
    // The last one shown is no longer in the list: from the beginning, so nobody is missed.
    if (!outcome.ok && outcome.failure.details.some(({ field }) => field === 'cursor')) return reload();
    setAdded((now) => {
      // Another list meanwhile: this page belongs to the old one.
      if (now?.after !== first) return now;
      if (!outcome.ok) return { ...before, state: 'failed' };
      const { items, page } = outcome.data;
      return { after: first, items: [...before.items, ...items], next: page.has_more ? (page.next_cursor ?? null) : null, state: 'idle' };
    });
  }

  return {
    state,
    reload,
    typed,
    setTyped,
    /** What the list is searched for now, a moment after it was typed. */
    search,
    people,
    total: first?.total ?? 0,
    more: next === null ? null : { state: further?.state ?? 'idle', show: () => void showMore() },
  };
}
