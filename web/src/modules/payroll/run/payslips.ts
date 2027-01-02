import type { ApiClient } from '@datropix/api-client';
import { useEffect, useState } from 'react';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type LoadState, callApi } from '@/lib/apiResult';
import { PAYROLL_MAX_PAGE, payrollApi } from '../payrollApi';
import type { Payslip, PayslipEmployee, RunEstablishment } from '../payrollTypes';

/** What is read of the payslips of a run. `masked`: also the ID number and the account of each person, which the server records. */
interface Read {
  payslips: Payslip[];
  people: Map<string, PayslipEmployee>;
  establishment: RunEstablishment | undefined;
}

/** Every payslip of the run as it is stored now, page by page (200 each), while somebody `wants` it. */
export async function readPayslips(client: ApiClient, runId: string, wants: () => boolean = () => true, masked = false, banks = false): Promise<{ ok: true; data: Read } | { ok: false; failure: ApiFailure }> {
  const payslips: Payslip[] = [];
  const people = new Map<string, PayslipEmployee>();
  let cursor: string | undefined;
  for (;;) {
    const outcome = await callApi(() => payrollApi.listPayslips(client, runId, { cursor, limit: PAYROLL_MAX_PAGE, ...(masked ? { with_identity: true } : {}), ...(banks ? { with_bank: true } : {}) }));
    if (!outcome.ok) return outcome;
    payslips.push(...outcome.data.items);
    for (const person of outcome.data.employees ?? []) people.set(person.employee_id, person);
    cursor = outcome.data.page.next_cursor ?? undefined;
    if (!outcome.data.page.has_more || !cursor || !wants()) return { ok: true, data: { payslips, people, establishment: outcome.data.establishment } };
  }
}

/**
 * Every payslip of the run (pages of 200), so filters and totals cover the whole run. After a
 * recalculation the old ones stay until the new ones are read; `calculatedAt` says which they are.
 * `masked`: with the masked numbers of the people. Where they cannot be read the amounts stand without them (`masked`
 * FAILED), because nobody's pay waits for a bank account. `banks`: with the bank of each, without a number, which the
 * server does not record (T-0280 S5).
 */
export function useAllPayslips(runId: string, calculatedAt: string | null, masked = false, banks = false) {
  const client = useApiClient();
  const [state, setState] = useState<LoadState<Read & { calculatedAt: string; masked: 'NO' | 'READ' | 'FAILED' }>>({ status: 'loading' });
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    if (!calculatedAt) return;
    let active = true;
    setState((prev) => (prev.status === 'ready' ? prev : { status: 'loading' }));
    void (async () => {
      let outcome = await readPayslips(client, runId, () => active, masked, banks);
      const without = masked && !outcome.ok;
      if (without && active) outcome = await readPayslips(client, runId, () => active, false, banks);
      if (!active) return;
      setState(outcome.ok ? { status: 'ready', data: { ...outcome.data, calculatedAt, masked: without ? 'FAILED' : masked ? 'READ' : 'NO' } } : { status: 'failed', failure: outcome.failure });
    })();
    return () => {
      active = false;
    };
  }, [client, runId, calculatedAt, masked, banks, attempt]);
  return { state, reload: () => setAttempt((n) => n + 1) };
}
