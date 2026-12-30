import type { Schemas } from '@datropix/api-client';
import { useEffect, useState } from 'react';
import { useApiClient } from '@/lib/api';
import { callApi, useApiLoad } from '@/lib/apiResult';
import { type PeopleFilter, payGroupsApi } from './payGroupsApi';

/** How many people the list reads at a time; more on demand. */
export const PLACE_LIST_SIZE = 50;
const SEARCH_DELAY_MS = 300;

export type GroupPerson = Schemas['PayGroupPerson'];
type Asked = { month?: string; who: PeopleFilter };

/**
 * The people of a pay group in a month, or who could join it, a page at a time with a search on the server. Without a
 * month the server answers for the one the group runs next, and says which that is.
 */
export function useMemberPages(groupId: string, { month, who }: Asked) {
  const client = useApiClient();
  const [typed, setTyped] = useState('');
  const [search, setSearch] = useState('');
  // The list is asked for when the typing pauses, not at every letter.
  useEffect(() => {
    const timer = setTimeout(() => setSearch(typed.trim()), SEARCH_DELAY_MS);
    return () => clearTimeout(timer);
  }, [typed]);

  const query = { month, who, q: search || undefined, limit: PLACE_LIST_SIZE };
  const asked = JSON.stringify([groupId, query]);
  const { state, reload } = useApiLoad(() => payGroupsApi.members(client, groupId, query), [client, asked]);
  const first = state.status === 'ready' ? state.data : null;
  // The pages after the first one, as long as they follow it (q976-7).
  const [added, setAdded] = useState<{ after: typeof first; items: GroupPerson[]; next: string | null; state: 'idle' | 'loading' | 'failed' } | null>(null);
  const further = first && added?.after === first ? added : null;
  const people = first ? [...first.items, ...(further?.items ?? [])] : [];
  const next = further ? further.next : first?.page.has_more ? (first.page.next_cursor ?? null) : null;

  async function showMore() {
    if (!first || !next || further?.state === 'loading') return;
    const before = { after: first, items: further?.items ?? [], next };
    setAdded({ ...before, state: 'loading' });
    // The month of the first page: the one the group runs next may be another by now.
    const outcome = await callApi(() => payGroupsApi.members(client, groupId, { ...query, month: first.month, cursor: next }));
    if (!outcome.ok && outcome.failure.details.some(({ field }) => field === 'cursor')) {
      // The last one shown is no longer in the list: from the beginning, so nobody is missed.
      reload();
      return;
    }
    // Another list meanwhile: this page belongs to the old one.
    setAdded((now) => {
      if (now?.after !== first) return now;
      if (!outcome.ok) return { ...before, state: 'failed' };
      const known = new Set(people.map(({ employee }) => employee.id));
      const { items, page } = outcome.data;
      return { after: first, items: [...before.items, ...items.filter(({ employee }) => !known.has(employee.id))], next: page.has_more ? (page.next_cursor ?? null) : null, state: 'idle' };
    });
  }

  return {
    state,
    reload,
    typed,
    setTyped,
    /** A search is on: nobody in the list means nobody who matches. */
    searched: search !== '',
    people,
    month: first?.month ?? null,
    total: first?.total ?? 0,
    more: next === null ? null : { state: further?.state ?? 'idle', show: () => void showMore() },
  };
}
export type MemberPages = ReturnType<typeof useMemberPages>;

/** The group that pays him in a month from the one of the list on; undefined = not known, so the server is not told to check it. */
export function groupIn(person: GroupPerson, listed: string, month: string): string | undefined {
  if (month < listed) return undefined;
  return person.next_move && month >= person.next_move.from_month ? person.next_move.pay_group_id : person.pay_group_id;
}

/** From which month at the earliest these people can all be moved; none of them stands without one. */
export const latestOf = (people: readonly GroupPerson[], from: string): string => people.reduce((last, { movable_from: first }) => (first && first > last ? first : last), from);
