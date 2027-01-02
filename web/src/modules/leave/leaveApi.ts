import type { ApiClient } from '@datropix/api-client';
import type {
  BalanceAdjustmentInput,
  DayPart,
  EmployeeBalanceYearInput,
  EmployeeEntitlementInput,
  HolidayInput,
  LeaveChangeInput,
  LeaveChangeKind,
  LeaveEntitlementInput,
  LeaveEntitlementRecalculationInput,
  LeaveRequestInput,
  LeaveStatus,
  LeaveTypeCreateInput,
  LeaveTypeVersionInput,
  LeaveYearEndCorrectionInput,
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
  /**
   * With an ACCRUAL type also the balance a request for these dates is checked against; `employee_id` omitted = mine.
   * `day_part` (T-0253): asked as a half day of the one date, the answer carries the half's clock times, or the 400 on
   * `day_part` a submit would give.
   */
  dayCount: (
    client: ApiClient,
    query: { leave_type_code: string; start_date: string; end_date: string; employee_id?: string; day_part?: DayPart },
  ) =>
    client.GET('/v1/leave/day-count', { params: { query: compact(query) } }),
  listRequests: (client: ApiClient, query: RequestQuery = {}) =>
    client.GET('/v1/leave/requests', { params: { query: compact({ limit: LEAVE_PAGE_SIZE, ...query }) } }),
  /**
   * T-0254 S5: the pending and approved leave that touches `from`..`to` (at most 62 days), of everyone the reader's
   * `leave.request.read` covers and his own, earliest start first. One page; read on while `page.has_more`.
   */
  calendar: (client: ApiClient, query: { from: string; to: string; limit?: number; cursor?: string }) =>
    client.GET('/v1/leave/calendar', { params: { query: compact(query) } }),
  getRequest: (client: ApiClient, id: string) =>
    client.GET('/v1/leave/requests/{leave_request_id}', { params: { path: { leave_request_id: id } } }),
  submitRequest: (client: ApiClient, body: LeaveRequestInput) => client.POST('/v1/leave/requests', { body }),
  /** T-0221: the effect of taking back an approved leave. Changes nothing. */
  previewCancellation: (client: ApiClient, id: string) =>
    client.GET('/v1/leave/requests/{leave_request_id}/cancellation', { params: { path: { leave_request_id: id } } }),
  /** Takes it back. Pressed again: the same answer, nothing happens twice. */
  cancelApproved: (client: ApiClient, id: string, reason: string) =>
    client.POST('/v1/leave/requests/{leave_request_id}/cancellation', { params: { path: { leave_request_id: id } }, body: { reason } }),
  /** T-0153: the changes of one leave, and which change the reader may send now. */
  changesOf: (client: ApiClient, id: string) =>
    client.GET('/v1/leave/requests/{leave_request_id}/changes', { params: { path: { leave_request_id: id } } }),
  /** What a change would do once approved. Changes nothing. */
  previewChange: (client: ApiClient, id: string, body: LeaveChangeInput) =>
    client.POST('/v1/leave/requests/{leave_request_id}/changes/preview', { params: { path: { leave_request_id: id } }, body }),
  /** Waits for approval; the leave stays as it is until then. */
  submitChange: (client: ApiClient, id: string, body: LeaveChangeInput) =>
    client.POST('/v1/leave/requests/{leave_request_id}/changes', { params: { path: { leave_request_id: id } }, body }),
  /** Everyone the reader's `leave.request.read` covers and himself. A page can be short: read on while `page.has_more`. */
  listChanges: (client: ApiClient, query: { employee_id?: string; status?: LeaveStatus; kind?: LeaveChangeKind; cursor?: string } = {}) =>
    client.GET('/v1/leave/changes', { params: { query: compact({ limit: LEAVE_PAGE_SIZE, ...query }) } }),
  /** Who has not confirmed the return from an annual leave that ended; the same reach. */
  listNotBack: (client: ApiClient, query: { cursor?: string } = {}) =>
    client.GET('/v1/leave/not-back', { params: { query: compact({ limit: LEAVE_PAGE_SIZE, ...query }) } }),
  listHolidays: (client: ApiClient, year: number) => client.GET('/v1/leave/holidays', { params: { query: { year } } }),
  createHoliday: (client: ApiClient, body: HolidayInput) => client.POST('/v1/leave/holidays', { body }),
  updateHoliday: (client: ApiClient, id: string, body: HolidayInput) =>
    client.PUT('/v1/leave/holidays/{holiday_id}', { params: { path: { holiday_id: id } }, body }),
  deleteHoliday: (client: ApiClient, id: string) =>
    client.DELETE('/v1/leave/holidays/{holiday_id}', { params: { path: { holiday_id: id } } }),
  /** T-0252 S1: the company's annual entitlements (read: `leave.request.read`; change: `leave.type.manage`). */
  listEntitlements: (client: ApiClient) => client.GET('/v1/leave/entitlements'),
  createEntitlement: (client: ApiClient, body: LeaveEntitlementInput) => client.POST('/v1/leave/entitlements', { body }),
  /** Every field again; no employee changes until assigned or recalculated. */
  updateEntitlement: (client: ApiClient, id: string, body: LeaveEntitlementInput) =>
    client.PUT('/v1/leave/entitlements/{entitlement_id}', { params: { path: { entitlement_id: id } }, body }),
  employeeEntitlements: (client: ApiClient, employeeId: string) =>
    client.GET('/v1/leave/employees/{employee_id}/entitlements', { params: { path: { employee_id: employeeId } } }),
  assignEntitlement: (client: ApiClient, employeeId: string, body: EmployeeEntitlementInput) =>
    client.POST('/v1/leave/employees/{employee_id}/entitlements', { params: { path: { employee_id: employeeId } }, body }),
  /** What a recalculation would change; nothing stored. */
  previewRecalculation: (client: ApiClient, body: LeaveEntitlementRecalculationInput) =>
    client.POST('/v1/leave/entitlement-recalculations/preview', { body }),
  recalculate: (client: ApiClient, body: LeaveEntitlementRecalculationInput) =>
    client.POST('/v1/leave/entitlement-recalculations', { body }),
  /** T-0252 S3: his leave year and the year ends written for him (`leave.request.read` on him). */
  balanceYear: (client: ApiClient, employeeId: string) =>
    client.GET('/v1/leave/employees/{employee_id}/balance-year', { params: { path: { employee_id: employeeId } } }),
  /** His own year, or `own: null` for the company's (`leave.type.manage`; never one's own: OWN_BALANCE_YEAR). */
  setBalanceYear: (client: ApiClient, employeeId: string, body: EmployeeBalanceYearInput) =>
    client.PUT('/v1/leave/employees/{employee_id}/balance-year', { params: { path: { employee_id: employeeId } }, body }),
  /** A correction line for a written year end; the line stays (`leave.type.manage`; never one's own: OWN_BALANCE_YEAR). */
  correctYearEnd: (client: ApiClient, employeeId: string, body: LeaveYearEndCorrectionInput) =>
    client.POST('/v1/leave/employees/{employee_id}/year-end-corrections', { params: { path: { employee_id: employeeId } }, body }),
};
