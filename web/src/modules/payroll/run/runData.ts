import { useMemo, useState } from 'react';
import { useApiClient } from '@/lib/api';
import { type LoadState, useApiLoad } from '@/lib/apiResult';
import { useRunExclusions } from '../holds/RunExclusions';
import { payrollApi } from '../payrollApi';
import type { PayrollRun, RunColumns } from '../payrollTypes';
import { useCompanyItems } from './allItems';
import { useAllPayslips } from './payslips';
import { inPayOrder } from './runPageModel';

/** The last answer while the next one is read, so that nothing on the page jumps. */
export function useKept<T>(state: LoadState<T>): LoadState<T> {
  const [kept, setKept] = useState<LoadState<T> | null>(null);
  if (state.status !== 'loading' && kept !== state) setKept(state);
  return state.status === 'loading' ? (kept ?? state) : state;
}

/**
 * What the figures, the table and its tabs are made of (T-0278 S2): one reading for both views. The three answers belong
 * to one calculation and change together: after a new calculation the page keeps the old ones until all of the new ones
 * are there (`refreshing`), and never shows the rows of one beside the totals of the other.
 */
export function useRunData(run: PayrollRun) {
  const client = useApiClient();
  const calculatedAt = run.calculated_at;
  const payslips = useAllPayslips(run.id, calculatedAt);
  const read = useApiLoad<{ at: string | null; columns: RunColumns | null }>(async () => {
    if (!calculatedAt) return { data: { at: null, columns: null }, response: new Response() };
    const answer = await payrollApi.columns(client, run.id);
    return answer.data ? { ...answer, data: { at: calculatedAt, columns: answer.data } } : { ...answer, data: undefined };
  }, [client, run.id, calculatedAt]);
  const columns = useMemo<LoadState<RunColumns | null>>(
    () => (read.state.status === 'ready' ? { status: 'ready', data: read.state.data.columns && { ...read.state.data.columns, columns: inPayOrder(read.state.data.columns.columns) } } : read.state),
    [read.state],
  );
  const exclusions = useRunExclusions(run);
  const company = useCompanyItems(calculatedAt);
  const companyItems = useKept(company.state);

  const settled =
    (payslips.state.status === 'failed' || (payslips.state.status === 'ready' && payslips.state.data.calculatedAt === calculatedAt)) &&
    (read.state.status === 'failed' || (read.state.status === 'ready' && read.state.data.at === calculatedAt)) &&
    exclusions.state.status !== 'loading';
  const now = { payslips: payslips.state, columns, leftOut: exclusions.ids, leftOutTotal: exclusions.total, };
  const [kept, setKept] = useState<typeof now | null>(null);
  const isKept = kept && (Object.keys(now) as Array<keyof typeof now>).every((key) => kept[key] === now[key]);
  if (settled && !isKept) setKept(now);
  const refreshing = !settled && kept !== null;
  const shown = refreshing ? kept : now;
  const { state } = payslips;
  /** Only those of the calculation the run has now: what is decided on, as before sending, never rests on the kept ones (q955-6). */
  const payslipsNow: typeof state = state.status === 'ready' && state.data.calculatedAt !== calculatedAt ? { status: 'loading' } : state;
  return {
    ...shown,
    /** Names without an amount: pay that is loaded never waits for them; their columns come when they are there. */
    company: companyItems,
    /** They are being read, also again after a calculation while the ones of before stand. */
    companyComing: company.state.status === 'loading',
    payslipsNow,
    /** The table waits for all of them: its bands and tabs stand from the start. The figures need only the columns. */
    complete: settled || refreshing,
    refreshing,
    exclusions,
    reloadPayslips: payslips.reload,
    reloadColumns: read.reload,
    reloadCompany: company.reload,
  };
}

export type RunData = ReturnType<typeof useRunData>;
