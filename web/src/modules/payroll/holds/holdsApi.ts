import type { ApiClient } from '@datropix/api-client';
import type { ReleaseMode, SalaryHoldInput, SalaryHoldReleaseInput } from './holdsModel';

const ofEmployee = (employeeId: string) => ({ path: { employee_id: employeeId } });
const ofHold = (employeeId: string, holdId: string) => ({ employee_id: employeeId, hold_id: holdId });

/** The court-order hold calls (T-0244 S7), through the generated client only (PROTOCOL §4). */
export const holdsApi = {
  list: (client: ApiClient, employeeId: string) =>
    client.GET('/v1/payroll/employees/{employee_id}/salary-holds', { params: ofEmployee(employeeId) }),
  hold: (client: ApiClient, employeeId: string, body: SalaryHoldInput) =>
    client.POST('/v1/payroll/employees/{employee_id}/salary-holds', { params: ofEmployee(employeeId), body }),
  /** What ending the hold now with `mode` would do, by the release's own rule; read only (u811-16). */
  releasePreview: (client: ApiClient, employeeId: string, holdId: string, mode: ReleaseMode) =>
    client.GET('/v1/payroll/employees/{employee_id}/salary-holds/{hold_id}/release-preview', {
      params: { path: ofHold(employeeId, holdId), query: { mode } },
    }),
  release: (client: ApiClient, employeeId: string, holdId: string, body: SalaryHoldReleaseInput) =>
    client.POST('/v1/payroll/employees/{employee_id}/salary-holds/{hold_id}/release', { params: { path: ofHold(employeeId, holdId) }, body }),
  exclusions: (client: ApiClient, runId: string) =>
    client.GET('/v1/payroll/runs/{run_id}/exclusions', { params: { path: { run_id: runId } } }),
};
