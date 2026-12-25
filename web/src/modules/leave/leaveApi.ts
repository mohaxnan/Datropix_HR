import type { ApiClient } from '@datropix/api-client';
import type {
  BalanceAdjustmentInput,
  HolidayInput,
  LeaveRequestInput,
  LeaveStatus,
  LeaveTypeCreateInput,
  LeaveTypeVersionInput,
} from './leaveTypes';

type RequestQuery = { employee_id?: string; status?: LeaveStatus; limit?: number; cursor?: string };

function compact<T extends object>(query: T): T {
  return Object.fromEntries(Object.entries(query).filter(([, value]) => value !== undefined && value !== '')) as T;
}

export const LEAVE_PAGE_SIZE = 50;

/** Every leave call (PROTOCOL §4: the generated client only). */
export const leaveApi = {
  me: (client: ApiClient) => client.GET('/v1/leave/me'),
  listTypes: (client: ApiClient) => client.GET('/v1/leave/types'),
  /** T-0248: the company's own leave type (needs `leave.manage`); 409 `code` DUPLICATE. */
  createType: (client: ApiClient, body: LeaveTypeCreateInput) => client.POST('/v1/leave/types', { body }),
  createTypeVersion: (client: ApiClient, code: string, body: LeaveTypeVersionInput) =>
    client.POST('/v1/leave/types/{leave_type_code}/versions', { params: { path: { leave_type_code: code } }, body }),
  balances: (client: ApiClient, employeeId: string, asOf?: string) =>
    client.GET('/v1/leave/employees/{employee_id}/balances', {
      params: { path: { employee_id: employeeId }, query: compact({ as_of: asOf }) },
    }),
  adjustBalance: (client: ApiClient, employeeId: string, body: BalanceAdjustmentInput) =>
    client.POST('/v1/leave/employees/{employee_id}/balance-adjustments', {
      params: { path: { employee_id: employeeId } },
      body,
    }),
  dayCount: (client: ApiClient, query: { leave_type_code: string; start_date: string; end_date: string }) =>
    client.GET('/v1/leave/day-count', { params: { query } }),
  listRequests: (client: ApiClient, query: RequestQuery = {}) =>
    client.GET('/v1/leave/requests', { params: { query: compact({ limit: LEAVE_PAGE_SIZE, ...query }) } }),
  getRequest: (client: ApiClient, id: string) =>
    client.GET('/v1/leave/requests/{leave_request_id}', { params: { path: { leave_request_id: id } } }),
  submitRequest: (client: ApiClient, body: LeaveRequestInput) => client.POST('/v1/leave/requests', { body }),
  /** T-0221: the effect of taking back an approved leave. Changes nothing. */
  previewCancellation: (client: ApiClient, id: string) =>
    client.GET('/v1/leave/requests/{leave_request_id}/cancellation', { params: { path: { leave_request_id: id } } }),
  /** Takes it back. Pressed again: the same answer, nothing happens twice. */
  cancelApproved: (client: ApiClient, id: string, reason: string) =>
    client.POST('/v1/leave/requests/{leave_request_id}/cancellation', { params: { path: { leave_request_id: id } }, body: { reason } }),
  listHolidays: (client: ApiClient, year: number) => client.GET('/v1/leave/holidays', { params: { query: { year } } }),
  createHoliday: (client: ApiClient, body: HolidayInput) => client.POST('/v1/leave/holidays', { body }),
  deleteHoliday: (client: ApiClient, id: string) =>
    client.DELETE('/v1/leave/holidays/{holiday_id}', { params: { path: { holiday_id: id } } }),
};
