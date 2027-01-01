import type { ApiClient } from '@datropix/api-client';
import { useApiClient } from '@/lib/api';
import { type ClientResult, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { isOpenRun } from '@/modules/payroll/entryMonth';
import { payrollApi } from '@/modules/payroll/payrollApi';
import type { Loan } from '../loanTypes';

type Holder = 'open' | 'sent';

async function read(client: ApiClient, ids: readonly string[]): Promise<ClientResult<Record<string, Holder>>> {
  const all: Record<string, Holder> = {};
  for (const id of ids) {
    const run = await payrollApi.getRun(client, id);
    // One that cannot be read stays unknown: the server then says itself what it refuses.
    if (run.data) all[id] = isOpenRun(run.data) ? 'open' : 'sent';
  }
  return { data: all, response: new Response() };
}

/** What became of the payroll runs that hold installments of the loan: what a sent run holds does not change any more (K6). */
export function useHolders(loan: Pick<Loan, 'installments'>, revision: number): (runId: string) => Holder | null {
  const client = useApiClient();
  const { can } = usePermissions();
  const held = new Set(loan.installments.flatMap((item) => (item.status === 'SCHEDULED' && item.payroll_run_id ? [item.payroll_run_id] : [])));
  const wanted = can(PERMISSION.payrollRunRead) ? [...held].sort().join(' ') : '';
  const { state } = useApiLoad(() => read(client, wanted ? wanted.split(' ') : []), [client, wanted, revision]);
  return (runId) => (state.status === 'ready' ? (state.data[runId] ?? null) : null);
}
