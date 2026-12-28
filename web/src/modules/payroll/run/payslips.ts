import type { ApiClient } from '@datropix/api-client';
import { useEffect, useState } from 'react';
import { useApiClient } from '@/lib/api';
import { type LoadState, callApi } from '@/lib/apiResult';
import { PAYROLL_MAX_PAGE, payrollApi } from '../payrollApi';
import type { Payslip, PayslipEmployee } from '../payrollTypes';

/** Every payslip of the run as it is stored now, page by page (200 each), while somebody `wants` it. */
export async function readPayslips(client: ApiClient, runId: string, wants: () => boolean = () => true) {
  const payslips: Payslip[] = [];
  const people = new Map<string, PayslipEmployee>();
  let cursor: string | undefined;
  for (;;) {
    const outcome = await callApi(() => payrollApi.listPayslips(client, runId, { cursor, limit: PAYROLL_MAX_PAGE }));
    if (!outcome.ok) return outcome;
    payslips.push(...outcome.data.items);
    for (const person of outcome.data.employees ?? []) people.set(person.employee_id, person);
    cursor = outcome.data.page.next_cursor ?? undefined;
    if (!outcome.data.page.has_more || !cursor || !wants()) return { ok: true as const, data: { payslips, people } };
  }
}

/**
 * Every payslip of the run (pages of 200), so filters and totals cover the whole run. After a
 * recalculation the old ones stay until the new ones are read; `calculatedAt` says which they are.
 */
export function useAllPayslips(runId: string, calculatedAt: string | null) {
  const client = useApiClient();
  const [state, setState] = useState<LoadState<{ payslips: Payslip[]; people: Map<string, PayslipEmployee>; calculatedAt: string }>>({ status: 'loading' });
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    if (!calculatedAt) return;
    let active = true;
    setState((prev) => (prev.status === 'ready' ? prev : { status: 'loading' }));
    void (async () => {
      const outcome = await readPayslips(client, runId, () => active);
      if (!active) return;
      setState(outcome.ok ? { status: 'ready', data: { ...outcome.data, calculatedAt } } : { status: 'failed', failure: outcome.failure });
    })();
    return () => {
      active = false;
    };
  }, [client, runId, calculatedAt, attempt]);
  return { state, reload: () => setAttempt((n) => n + 1) };
}
