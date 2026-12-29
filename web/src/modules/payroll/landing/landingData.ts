import type { ApiClient } from '@datropix/api-client';
import { useApiClient } from '@/lib/api';
import { type ClientResult, callApi, useApiLoad } from '@/lib/apiResult';
import { payGroupsApi } from '../payGroups/payGroupsApi';
import { type PayGroup, type PayGroupUnrunMonth, hasOwnGroups, unrunGroupsOf } from '../payGroups/payGroupsModel';
import { PAYROLL_MAX_PAGE, payrollApi } from '../payrollApi';
import type { PayrollRun } from '../payrollTypes';

// Everything the landing page and the page of a group read, in one place: one "month overview" of the server can take the
// place of these reads without a change to the pages.

/**
 * Every run, page after page. A month is spread over pages as soon as the company has many groups or years, and a run on
 * a page not read would look like a group without a run, to be made twice. So it is all of them or a failure, never a part.
 */
export async function readAllRuns(client: ApiClient, query: { pay_group_id?: string } = {}): Promise<ClientResult<PayrollRun[]>> {
  const found = new Map<string, PayrollRun>();
  const seen = new Set<string>();
  let cursor: string | undefined;
  for (;;) {
    const page = await payrollApi.listRuns(client, { ...query, limit: PAYROLL_MAX_PAGE, cursor });
    if (!page.response.ok || !page.data) return { error: page.error, response: page.response };
    for (const run of page.data.items) found.set(run.id, run);
    if (!page.data.page.has_more) return { data: [...found.values()], response: page.response };
    const next = page.data.page.next_cursor;
    // More is promised without a way to it: the list is not complete, and must not look so.
    if (!next || seen.has(next)) throw new Error('payroll runs: no way to the next page');
    seen.add(next);
    cursor = next;
  }
}

export interface LandingData {
  groups: PayGroup[];
  runs: PayrollRun[];
}

/** The pay groups and all their runs; with `groupId` the runs of that group only. Fails as a whole. */
export function useLandingData(groupId?: string) {
  const client = useApiClient();
  return useApiLoad<LandingData>(async () => {
    const [groups, runs] = await Promise.all([payGroupsApi.list(client), readAllRuns(client, { pay_group_id: groupId })]);
    if (!groups.response.ok || !groups.data) return { error: groups.error, response: groups.response };
    if (!runs.data) return { error: runs.error, response: runs.response };
    return { data: { groups: groups.data.items, runs: runs.data }, response: runs.response };
  }, [client, groupId]);
}

/** `failed`: the legal entities whose answer could not be read. */
interface UnrunMonths {
  months: PayGroupUnrunMonth[];
  failed: string[];
}

const NONE: UnrunMonths = { months: [], failed: [] };

/**
 * The groups with people in a month they never ran, up to `month`. Asked only where a legal entity has groups of its own:
 * nobody can be placed elsewhere. An answer that cannot be read is named, never taken for "no such month".
 */
export function useUnrunMonths(groups: readonly PayGroup[], month: string): UnrunMonths & { /** The answer is not here yet: whether an earlier month comes first is not known. */ loading: boolean; reload: () => void } {
  const client = useApiClient();
  const entities = [...new Set(groups.map((group) => group.legal_entity_id))].filter((id) => hasOwnGroups(groups, id));
  const { state, reload } = useApiLoad<UnrunMonths>(async () => {
    const answers = await Promise.all(entities.map((id) => callApi(() => payrollApi.monthState(client, { legal_entity_id: id, month }))));
    return {
      data: {
        months: answers.flatMap((answer) => (answer.ok ? unrunGroupsOf(answer.data) : [])),
        failed: entities.filter((_, index) => !answers[index]!.ok),
      },
      response: new Response(),
    };
  }, [client, entities.join(' '), month]);
  return { ...(state.status === 'ready' ? state.data : NONE), loading: state.status === 'loading' && entities.length > 0, reload };
}
