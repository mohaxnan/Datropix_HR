import type { ApiClient } from '@datropix/api-client';
import { useApiClient } from '@/lib/api';
import { type ClientResult, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { isOpenRun } from '@/modules/payroll/entryMonth';
import { payrollApi } from '@/modules/payroll/payrollApi';
import type { RunKeeps } from '../loansModel';
import type { Loan } from '../loanTypes';

interface Held {
  holder: 'open' | 'sent';
  /** Also after its bank file went out: the bank may have paid what it says. */
  keeps: boolean;
}

async function read(client: ApiClient, ids: readonly string[]): Promise<ClientResult<Record<string, Held>>> {
  const all: Record<string, Held> = {};
  for (const id of ids) {
    const run = await payrollApi.getRun(client, id);
    // One that cannot be read stays unknown: the server then says itself what it refuses.
    if (run.data) all[id] = { holder: isOpenRun(run.data) ? 'open' : 'sent', keeps: !isOpenRun(run.data) || Boolean(run.data.wps_exported_at) };
  }
  return { data: all, response: new Response() };
}

/** What became of the payroll runs that hold installments of the loan. `reading` = it is not known yet, which is not the same as unknown. */
export function useHeldRuns(loan: Pick<Loan, 'installments'>, revision: number): { reading: boolean; holder: (runId: string) => Held['holder'] | null; keeps: RunKeeps } {
  const client = useApiClient();
  const { can } = usePermissions();
  const held = new Set(loan.installments.flatMap((item) => (item.status === 'SCHEDULED' && item.payroll_run_id ? [item.payroll_run_id] : [])));
  const wanted = can(PERMISSION.payrollRunRead) ? [...held].sort().join(' ') : '';
  const { state } = useApiLoad(() => read(client, wanted ? wanted.split(' ') : []), [client, wanted, revision]);
  const of = (runId: string) => (state.status === 'ready' ? (state.data[runId] ?? null) : null);
  return { reading: state.status === 'loading' && wanted !== '', holder: (runId) => of(runId)?.holder ?? null, keeps: (runId) => of(runId)?.keeps ?? null };
}

/** What a sent run holds does not change any more (K6). */
export const useHolders = (loan: Pick<Loan, 'installments'>, revision: number) => useHeldRuns(loan, revision).holder;
