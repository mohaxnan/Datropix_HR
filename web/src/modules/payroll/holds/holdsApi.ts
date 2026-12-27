import type { ApiClient } from '@datropix/api-client';
import { type CallOutcome, callApi } from '@/lib/apiResult';
import { payrollApi } from '../payrollApi';
import type { RunStatus } from '../payrollTypes';
import { type HeldMonth, type SalaryHoldInput, type SalaryHoldReleaseInput, heldIn } from './holdsModel';

const ofEmployee = (employeeId: string) => ({ path: { employee_id: employeeId } });

/** The court-order hold calls (T-0244 S7), through the generated client only (PROTOCOL §4). */
export const holdsApi = {
  list: (client: ApiClient, employeeId: string) =>
    client.GET('/v1/payroll/employees/{employee_id}/salary-holds', { params: ofEmployee(employeeId) }),
  hold: (client: ApiClient, employeeId: string, body: SalaryHoldInput) =>
    client.POST('/v1/payroll/employees/{employee_id}/salary-holds', { params: ofEmployee(employeeId), body }),
  release: (client: ApiClient, employeeId: string, holdId: string, body: SalaryHoldReleaseInput) =>
    client.POST('/v1/payroll/employees/{employee_id}/salary-holds/{hold_id}/release', {
      params: { path: { employee_id: employeeId, hold_id: holdId } },
      body,
    }),
  exclusions: (client: ApiClient, runId: string) =>
    client.GET('/v1/payroll/runs/{run_id}/exclusions', { params: { path: { run_id: runId } } }),
};

/** More months than this and the dialog does not guess what a release does (the server's answer still says it). */
export const MAX_PREVIEW_MONTHS = 36;

/**
 * The months from `fromMonth` on whose payslip kept something back for a hold, oldest first: his pay history of
 * each year from that month's year, then the payslip of every such month. `null` = too many months to read.
 */
export async function loadHeldMonths(client: ApiClient, employeeId: string, fromMonth: string): Promise<CallOutcome<HeldMonth[] | null>> {
  const first = await callApi(() => payrollApi.payHistory(client, employeeId));
  if (!first.ok) return first;
  const fromYear = Number(fromMonth.slice(0, 4));
  const years = first.data.years.filter((year) => year >= fromYear && year !== first.data.year);
  const histories = [first.data];
  for (const year of years) {
    const other = await callApi(() => payrollApi.payHistory(client, employeeId, year));
    if (!other.ok) return other;
    histories.push(other.data);
  }
  const candidates = histories
    .flatMap((history) => history.months)
    .filter((month) => month.month >= fromMonth && month.payslip !== null && (month.payslip?.deduction_amount ?? 0) > 0);
  if (candidates.length > MAX_PREVIEW_MONTHS) return { ok: true, data: null };
  const held: HeldMonth[] = [];
  for (const month of candidates) {
    const slip = await callApi(() => payrollApi.getPayslip(client, month.run_id, employeeId));
    if (!slip.ok) return slip;
    const amount = heldIn(slip.data.lines);
    if (amount > 0) held.push({ run_id: month.run_id, month: month.month, status: month.status as RunStatus, amount });
  }
  return { ok: true, data: held.sort((a, b) => a.month.localeCompare(b.month)) };
}
