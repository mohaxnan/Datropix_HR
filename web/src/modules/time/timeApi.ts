import type { ApiClient } from '@datropix/api-client';
import type {
  CorrectionInput,
  CorrectionStatus,
  ExcuseReasonKind,
  OutsidePunchState,
  OvertimeRequestInput,
  OvertimeRequestStatus,
  PunchInput,
  ShiftAssignmentInput,
  ShiftDetails,
  ShiftInput,
  ShortAbsenceInput,
  ShortAbsenceStatus,
} from './timeTypes';

function compact<T extends object>(query: T): T {
  return Object.fromEntries(Object.entries(query).filter(([, value]) => value !== undefined && value !== '')) as T;
}

export const TIME_PAGE_SIZE = 50;

/** Every time & attendance call (PROTOCOL §4: the generated client only). */
export const timeApi = {
  listShifts: (client: ApiClient) => client.GET('/v1/time/shifts'),
  createShift: (client: ApiClient, body: ShiftInput) => client.POST('/v1/time/shifts', { body }),
  updateShift: (client: ApiClient, id: string, body: ShiftDetails) =>
    client.PUT('/v1/time/shifts/{shift_id}', { params: { path: { shift_id: id } }, body }),
  listAssignments: (client: ApiClient, query: { employee_id?: string; org_unit_id?: string; shift_id?: string } = {}) =>
    client.GET('/v1/time/shift-assignments', { params: { query: compact(query) } }),
  createAssignment: (client: ApiClient, body: ShiftAssignmentInput) => client.POST('/v1/time/shift-assignments', { body }),
  deleteAssignment: (client: ApiClient, id: string) =>
    client.DELETE('/v1/time/shift-assignments/{assignment_id}', { params: { path: { assignment_id: id } } }),
  listPunches: (client: ApiClient, query: { employee_id: string; from: string; to: string; limit?: number; cursor?: string }) =>
    client.GET('/v1/time/punches', { params: { query: compact({ limit: 200, ...query }) } }),
  createPunch: (client: ApiClient, body: PunchInput) => client.POST('/v1/time/punches', { body }),
  importPunches: (client: ApiClient, csv: string) => client.POST('/v1/time/punches/import', { body: { csv } }),
  /** Without an employee: everybody the reader may see. At most 31 days. */
  listOutsidePunches: (
    client: ApiClient,
    query: { employee_id?: string; from: string; to: string; state?: OutsidePunchState; limit?: number; cursor?: string },
  ) => client.GET('/v1/time/outside-punches', { params: { query: compact({ limit: TIME_PAGE_SIZE, ...query }) } }),
  acceptOutsidePunch: (client: ApiClient, id: string, workDate: string) =>
    client.POST('/v1/time/outside-punches/{punch_id}/acceptance', { params: { path: { punch_id: id } }, body: { work_date: workDate } }),
  takeBackOutsidePunch: (client: ApiClient, id: string) =>
    client.DELETE('/v1/time/outside-punches/{punch_id}/acceptance', { params: { path: { punch_id: id } } }),
  employeeAttendance: (client: ApiClient, employeeId: string, from: string, to: string) =>
    client.GET('/v1/time/employees/{employee_id}/attendance', {
      params: { path: { employee_id: employeeId }, query: { from, to } },
    }),
  listCorrections: (
    client: ApiClient,
    query: { employee_id?: string; status?: CorrectionStatus; limit?: number; cursor?: string } = {},
  ) => client.GET('/v1/time/corrections', { params: { query: compact({ limit: TIME_PAGE_SIZE, ...query }) } }),
  getCorrection: (client: ApiClient, id: string) =>
    client.GET('/v1/time/corrections/{correction_id}', { params: { path: { correction_id: id } } }),
  submitCorrection: (client: ApiClient, body: CorrectionInput) => client.POST('/v1/time/corrections', { body }),
  listShortAbsences: (
    client: ApiClient,
    query: { employee_id?: string; status?: ShortAbsenceStatus; limit?: number; cursor?: string } = {},
  ) => client.GET('/v1/time/short-absences', { params: { query: compact({ limit: TIME_PAGE_SIZE, ...query }) } }),
  getShortAbsence: (client: ApiClient, id: string) =>
    client.GET('/v1/time/short-absences/{short_absence_id}', { params: { path: { short_absence_id: id } } }),
  /** Nothing is stored. Both times or none. */
  previewShortAbsence: (
    client: ApiClient,
    query: { work_date: string; starts_at?: string; ends_at?: string; whole_day?: boolean; employee_id?: string; reason_kind?: ExcuseReasonKind },
  ) =>
    client.GET('/v1/time/short-absences/preview', { params: { query: compact(query) } }),
  submitShortAbsence: (client: ApiClient, body: ShortAbsenceInput) => client.POST('/v1/time/short-absences', { body }),
  withdrawShortAbsence: (client: ApiClient, id: string, reason: string) =>
    client.POST('/v1/time/short-absences/{short_absence_id}/withdrawal', { params: { path: { short_absence_id: id } }, body: { reason } }),
  listOvertimeRequests: (
    client: ApiClient,
    query: { employee_id?: string; status?: OvertimeRequestStatus; limit?: number; cursor?: string } = {},
  ) => client.GET('/v1/time/overtime-requests', { params: { query: compact({ limit: TIME_PAGE_SIZE, ...query }) } }),
  getOvertimeRequest: (client: ApiClient, id: string) =>
    client.GET('/v1/time/overtime-requests/{overtime_request_id}', { params: { path: { overtime_request_id: id } } }),
  /** Nothing is stored. Without `minutes` only the day is answered. */
  previewOvertimeRequest: (client: ApiClient, query: { work_date: string; minutes?: number; employee_id?: string }) =>
    client.GET('/v1/time/overtime-requests/preview', { params: { query: compact(query) } }),
  submitOvertimeRequest: (client: ApiClient, body: OvertimeRequestInput) => client.POST('/v1/time/overtime-requests', { body }),
  withdrawOvertimeRequest: (client: ApiClient, id: string, reason: string) =>
    client.POST('/v1/time/overtime-requests/{overtime_request_id}/withdrawal', {
      params: { path: { overtime_request_id: id } },
      body: { reason },
    }),
};
