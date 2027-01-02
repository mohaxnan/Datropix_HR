import type { ApiClient } from '@datropix/api-client';
import { useApiClient } from '@/lib/api';
import { type ClientResult, callApi, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { isOpenRun } from '@/modules/payroll/entryMonth';
import { payrollApi } from '@/modules/payroll/payrollApi';
import { type RunKeeps, forgivingOf, freeInstallments } from '../loansModel';
import type { Loan } from '../loanTypes';

interface Held {
  holder: 'open' | 'sent';
  /** Also after its bank file went out: the bank may have paid what it says. */
  keeps: boolean;
}

async function read(client: ApiClient, ids: readonly string[]): Promise<ClientResult<Record<string, Held | 'unread'>>> {
  const all: Record<string, Held | 'unread'> = {};
  for (const id of ids) {
    const run = await callApi(() => payrollApi.getRun(client, id));
    // One he may not see is left out: the server then says itself what it refuses. One that could not be read is another matter (q1050-2).
    if (!run.ok) {
      if (run.failure.kind !== 'denied' && run.failure.code !== 'NOT_FOUND') all[id] = 'unread';
    } else all[id] = { holder: isOpenRun(run.data) ? 'open' : 'sent', keeps: !isOpenRun(run.data) || Boolean(run.data.wps_exported_at) };
  }
  return { data: all, response: new Response() };
}

/** What became of the payroll runs that hold installments of the loan. `reading` = it is not known yet, which is not the same as unknown. */
export function useHeldRuns(loan: Pick<Loan, 'installments'>, revision: number): { reading: boolean; holder: (runId: string) => Held['holder'] | null; keeps: RunKeeps; reload: () => void } {
  const client = useApiClient();
  const { can } = usePermissions();
  const held = new Set(loan.installments.flatMap((item) => (item.status === 'SCHEDULED' && item.payroll_run_id ? [item.payroll_run_id] : [])));
  const wanted = can(PERMISSION.payrollRunRead) ? [...held].sort().join(' ') : '';
  const { state, reload } = useApiLoad(() => read(client, wanted ? wanted.split(' ') : []), [client, wanted, revision]);
  const of = (runId: string) => (state.status === 'ready' ? (state.data[runId] ?? null) : null);
  return {
    reading: state.status === 'loading' && wanted !== '',
    holder: (runId) => {
      const known = of(runId);
      return known && known !== 'unread' ? known.holder : null;
    },
    keeps: (runId) => {
      const known = of(runId);
      return known && known !== 'unread' ? known.keeps : known;
    },
    reload,
  };
}

/** What a sent run holds does not change any more (K6). */
export const useHolders = (loan: Pick<Loan, 'installments'>, revision: number) => useHeldRuns(loan, revision).holder;

const NOTHING: Pick<Loan, 'installments'> = { installments: [] };

/** Is there anything to forgive (q1050-6)? The runs are asked for only when they hold all that is left; until they answer it is not offered. */
export function useMayForgive(loan: Pick<Loan, 'installments'>, allowed: boolean, revision: number): boolean {
  const allHeld = allowed && freeInstallments(loan).length === 0;
  const { reading, keeps } = useHeldRuns(allHeld ? loan : NOTHING, revision);
  if (!allHeld) return allowed;
  const { now, unknown, unread } = forgivingOf(loan, keeps);
  return !reading && now + unknown + unread > 0;
}
