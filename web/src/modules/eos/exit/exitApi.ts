import type { ApiClient } from '@datropix/api-client';
import type { ExitCaseInput } from './exitModel';

/** Every exit case call. Reading needs `eos.exit.read`, the rest `eos.exit.manage`; nobody handles his own case. */
export const exitApi = {
  /** 409 OPEN_CASE: one open case for each employee. */
  create: (client: ApiClient, body: ExitCaseInput) => client.POST('/v1/eos/exit-cases', { body }),
  get: (client: ApiClient, id: string) => client.GET('/v1/eos/exit-cases/{case_id}', { params: { path: { case_id: id } } }),
  /** The open case of an employee; 404 when there is none. */
  openOf: (client: ApiClient, employeeId: string) => client.GET('/v1/people/employees/{employee_id}/exit-case', { params: { path: { employee_id: employeeId } } }),
  /** DRAFT → IN_PROGRESS: makes the settlement draft and opens the tasks of the exit plan. */
  confirm: (client: ApiClient, id: string, version: number) => client.POST('/v1/eos/exit-cases/{case_id}/confirm', { params: { path: { case_id: id } }, body: { version } }),
};
