import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { isOpenRun } from '@/modules/payroll/entryMonth';
import { payrollApi } from '@/modules/payroll/payrollApi';
import type { PayrollRun } from '@/modules/payroll/payrollTypes';
import type { Loan } from './loanTypes';
import type { PayoutRun } from './loansModel';

/** The payroll run that pays this loan: its month and whether it is still open, for who may read runs. `revision`: read it again. */
export function usePayoutRun(loan: Pick<Loan, 'payout_run_id'>, revision: number): PayoutRun {
  const client = useApiClient();
  const { can } = usePermissions();
  const id = loan.payout_run_id ?? null;
  const asks = id !== null && can(PERMISSION.payrollRunRead);
  const { state } = useApiLoad<PayrollRun | null>(async () => (asks ? payrollApi.getRun(client, id) : { data: null, response: new Response() }), [client, id, asks, revision]);
  if (id === null) return null;
  if (state.status === 'ready' && state.data?.id === id) return { known: true, month: state.data.month, open: isOpenRun(state.data) };
  return { known: false, loading: asks && state.status !== 'failed' };
}
