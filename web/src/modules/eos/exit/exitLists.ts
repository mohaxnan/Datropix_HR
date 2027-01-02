import { useState } from 'react';
import type { ApiClient } from '@datropix/api-client';
import { useApiClient } from '@/lib/api';
import { type ClientResult, useApiLoad } from '@/lib/apiResult';
import { eosApi } from '../eosApi';
import type { Settlement } from '../eosTypes';
import type { Settlements } from './caseFilters';
import type { ExitCase } from './exitModel';

/** More pages than this are not read at once; what is missing is then said to be not known. */
const MAX_PAGES = 25;
const NONE: ClientResult<null> = { data: null, response: new Response() };

/** The settlements whose last working day is in the range, by id. The first failure is the answer. */
async function loadSettlements(client: ApiClient, last_day_from: string, last_day_to: string): Promise<ClientResult<Map<string, Settlement>>> {
  const found = new Map<string, Settlement>();
  let cursor: string | undefined;
  for (let read = 1; ; read += 1) {
    const { data, error, response } = await eosApi.list(client, { limit: 200, last_day_from, last_day_to, cursor });
    if (!response.ok || !data) return { error, response };
    for (const one of data.items) found.set(one.id, one);
    cursor = data.page.has_more ? (data.page.next_cursor ?? undefined) : undefined;
    if (!cursor || read === MAX_PAGES) return { data: found, response };
  }
}

/**
 * Amounts and payments of the cases shown: they stand in the settlements alone. A settlement has the last working day of its
 * case, so only those of these days are read. What was read before stays while more is read.
 */
export function useCaseMoney(cases: readonly ExitCase[], may: boolean): { all: Settlements; loading: boolean; failed: boolean; reload: () => void } {
  const client = useApiClient();
  const days = may ? cases.filter((c) => c.settlement_id).map((c) => c.last_working_day).sort() : [];
  const [from, to] = [days[0] ?? '', days.at(-1) ?? ''];
  const load = useApiLoad(() => (from ? loadSettlements(client, from, to) : Promise.resolve(NONE)), [client, from, to]);
  const read = load.state.status === 'ready' ? load.state.data : null;
  const [kept, setKept] = useState<Settlements>(null);
  if (read && read !== kept) setKept(read);
  return { all: read ?? kept, loading: load.state.status === 'loading', failed: load.state.status === 'failed', reload: load.reload };
}
