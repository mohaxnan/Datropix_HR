import type { ApiClient, operations } from '@datropix/api-client';
import type { ExitCancelReason, ExitCaseInput, ExitCasePatch, ExitCloseReason } from './exitModel';

export type CaseQuery = NonNullable<operations['listExitCases']['parameters']['query']>;

/** Every exit case call. Reading needs `eos.exit.read`, the rest `eos.exit.manage`; nobody handles his own case. */
export const exitApi = {
  /** 409 OPEN_CASE: one open case for each employee. */
  create: (client: ApiClient, body: ExitCaseInput) => client.POST('/v1/eos/exit-cases', { body }),
  /** Newest first unless asked otherwise, with how many are in each group. */
  list: (client: ApiClient, query: CaseQuery) => client.GET('/v1/eos/exit-cases', { params: { query: { limit: 50, ...query } } }),
  /** Only the fields sent change. 409 STALE_VERSION; of a confirmed case also the settlement draft is recalculated. */
  update: (client: ApiClient, id: string, body: ExitCasePatch) => client.PATCH('/v1/eos/exit-cases/{case_id}', { params: { path: { case_id: id } }, body }),
  cancel: (client: ApiClient, id: string, body: { version: number; reason: ExitCancelReason; note: string | null }) => client.POST('/v1/eos/exit-cases/{case_id}/cancel', { params: { path: { case_id: id } }, body }),
  /** IN_PROGRESS → COMPLETED by hand: only where the employee owes, or it is settled and still open. 409 NOTHING_OWED. */
  close: (client: ApiClient, id: string, body: { version: number; reason: ExitCloseReason; note: string }) => client.POST('/v1/eos/exit-cases/{case_id}/close', { params: { path: { case_id: id } }, body }),
  resignations: (client: ApiClient, cursor?: string) => client.GET('/v1/eos/resignation-requests', { params: { query: { limit: 50, ...(cursor ? { cursor } : {}) } } }),
  resignation: (client: ApiClient, id: string) => client.GET('/v1/eos/resignation-requests/{request_id}', { params: { path: { request_id: id } } }),
  resignationSettings: (client: ApiClient) => client.GET('/v1/eos/resignation-settings'),
  get: (client: ApiClient, id: string) => client.GET('/v1/eos/exit-cases/{case_id}', { params: { path: { case_id: id } } }),
  /** The open case of an employee, else the completed one he left with; 404 when there is none. */
  openOf: (client: ApiClient, employeeId: string) => client.GET('/v1/people/employees/{employee_id}/exit-case', { params: { path: { employee_id: employeeId } } }),
  /** DRAFT → IN_PROGRESS: makes the settlement draft and opens the tasks of the exit plan. */
  confirm: (client: ApiClient, id: string, version: number) => client.POST('/v1/eos/exit-cases/{case_id}/confirm', { params: { path: { case_id: id } }, body: { version } }),
};
