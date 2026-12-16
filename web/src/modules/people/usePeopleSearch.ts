import { useEffect, useState } from 'react';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { peopleApi } from './peopleApi';
import { useBilingual } from './peopleUi';

const SEARCH_DELAY_MS = 300;

/**
 * The active employees to choose a manager from. A company with more than one page of them gets a search
 * box above the list: `many` says so, `truncated` that the search still finds too many.
 */
export function usePeopleSearch() {
  const client = useApiClient();
  const { pick } = useBilingual();
  const [typed, setTyped] = useState('');
  const [query, setQuery] = useState('');
  const [many, setMany] = useState(false);
  const { state } = useApiLoad(
    () => peopleApi.listEmployees(client, { status: 'ACTIVE', limit: 200, q: query || undefined }),
    [client, query],
  );
  const truncated = state.status === 'ready' && state.data.page.has_more;
  if (truncated && !many) setMany(true);
  useEffect(() => {
    const timer = window.setTimeout(() => setQuery(typed.trim()), SEARCH_DELAY_MS);
    return () => window.clearTimeout(timer);
  }, [typed]);
  const options = (state.status === 'ready' ? state.data.items : []).map((person) => ({
    value: person.id,
    label: `${pick(person.full_name_ar, person.full_name_en)} (${person.employee_code})`,
  }));
  return { typed, setTyped, many, truncated, options };
}
