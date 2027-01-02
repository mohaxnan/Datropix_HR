import type { ApiClient } from '@datropix/api-client';
import { useApiClient } from '@/lib/api';
import { type ClientResult, useApiLoad } from '@/lib/apiResult';
import { payrollApi } from '../../payrollApi';
import type { PayrollRun } from '../../payrollTypes';

const CHANGES: readonly PayrollRun['status'][] = ['DRAFT', 'CALCULATED'];

async function read(client: ApiClient, run: PayrollRun, months: readonly string[]): Promise<ClientResult<string[]>> {
  const closed: string[] = [];
  let response = new Response();
  for (const month of months) {
    const page = await payrollApi.listRuns(client, { legal_entity_id: run.legal_entity_id, pay_group_id: run.pay_group_id, month });
    if (!page.data) return { response: page.response, error: page.error };
    response = page.response;
    if (page.data.items.some((one) => one.month === month && !one.is_trial && !CHANGES.includes(one.status))) closed.push(month);
  }
  return { data: closed, response };
}

/**
 * Which of `months`, earlier than the run that takes them too, have a payroll of their own that was sent, approved, locked or
 * skipped: the server changes no installment of theirs, but the loan does not say so. null = not known yet; when it cannot be
 * read none is named, and the server refuses with its reason.
 */
export function useClosedMonths(run: PayrollRun | null, months: readonly string[]): readonly string[] | null {
  const client = useApiClient();
  const wanted = [...new Set(months)].sort().join(' ');
  const { state } = useApiLoad<string[]>(async () => (run && wanted ? read(client, run, wanted.split(' ')) : { data: [], response: new Response() }), [client, run?.id, wanted]);
  return state.status === 'ready' ? state.data : state.status === 'failed' ? [] : null;
}
