import { useEffect, useState } from 'react';
import { useApiClient } from '@/lib/api';
import { callApi, useApiLoad } from '@/lib/apiResult';
import { payrollApi } from '../../payrollApi';
import type { TripCandidate, TripCandidatePage } from '../../payrollTypes';

const LIST_SIZE = 50;
const SEARCH_DELAY_MS = 300;

/** What the list can be filtered by: the key of the choices in the answer (null = not for this reader), and the name of the filter in the question. */
export const FILTERS = [
  { options: 'work_locations', filter: 'work_location_id' },
  { options: 'org_units', filter: 'org_unit_id' },
  { options: 'grades', filter: 'grade_id' },
  { options: 'positions', filter: 'position_id' },
  { options: 'legal_entities', filter: 'legal_entity_id' },
] as const;
export type Filter = (typeof FILTERS)[number]['filter'];
export type Filters = Partial<Record<Filter, string>>;

/** Who can be chosen for the policy (`policyId` null = a new one), a page at a time; the server searches and filters. */
export function useTripCandidates(policyId: string | null) {
  const client = useApiClient();
  const [typed, setTyped] = useState('');
  const [search, setSearch] = useState('');
  const [filters, setFilters] = useState<Filters>({});
  // The list is asked for when the typing pauses, not at every letter.
  useEffect(() => {
    const timer = setTimeout(() => setSearch(typed.trim()), SEARCH_DELAY_MS);
    return () => clearTimeout(timer);
  }, [typed]);

  const query = { ...filters, policy_id: policyId ?? undefined, q: search || undefined, limit: LIST_SIZE };
  const asked = JSON.stringify(query);
  const { state, reload } = useApiLoad<TripCandidatePage>(() => payrollApi.tripCandidates(client, query), [client, asked]);
  const first = state.status === 'ready' ? state.data : null;
  // The choices of the filters are those of everybody, so they stay while another list loads.
  const [options, setOptions] = useState<TripCandidatePage['options'] | null>(null);
  useEffect(() => {
    if (first) setOptions(first.options);
  }, [first]);

  // The pages after the first one, as long as they follow it.
  const [added, setAdded] = useState<{ after: typeof first; items: TripCandidate[]; next: string | null; state: 'idle' | 'loading' | 'failed' } | null>(null);
  const further = first && added?.after === first ? added : null;
  const people = first ? [...first.items, ...(further?.items ?? [])] : [];
  const next = further ? further.next : first?.page.has_more ? (first.page.next_cursor ?? null) : null;

  async function showMore() {
    if (!first || !next || further?.state === 'loading') return;
    const before = { after: first, items: further?.items ?? [], next };
    setAdded({ ...before, state: 'loading' });
    const outcome = await callApi(() => payrollApi.tripCandidates(client, { ...query, cursor: next }));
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
    filters,
    setFilters,
    options,
    /** Nobody in the list then means nobody who matches. */
    narrowed: search !== '' || Object.keys(filters).length > 0,
    people,
    total: first?.total ?? 0,
    more: next === null ? null : { state: further?.state ?? 'idle', show: () => void showMore() },
  };
}
