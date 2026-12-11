import type { ApiClient } from '@datropix/api-client';
import type {
  CorrectionInput,
  CorrectionStatus,
  PunchInput,
  ShiftAssignmentInput,
  ShiftDetails,
  ShiftInput,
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
  employeeAttendance: (client: ApiClient, employeeId: string, from: string, to: string) =>
    client.GET('/v1/time/employees/{employee_id}/attendance', {
      params: { path: { employee_id: employeeId }, query: { from, to } },
    }),
  summary: (client: ApiClient, month: string, query: { limit?: number; cursor?: string } = {}) =>
    client.GET('/v1/time/attendance/summary', { params: { query: compact({ month, limit: TIME_PAGE_SIZE, ...query }) } }),
  listCorrections: (
    client: ApiClient,
    query: { employee_id?: string; status?: CorrectionStatus; limit?: number; cursor?: string } = {},
  ) => client.GET('/v1/time/corrections', { params: { query: compact({ limit: TIME_PAGE_SIZE, ...query }) } }),
  getCorrection: (client: ApiClient, id: string) =>
    client.GET('/v1/time/corrections/{correction_id}', { params: { path: { correction_id: id } } }),
  submitCorrection: (client: ApiClient, body: CorrectionInput) => client.POST('/v1/time/corrections', { body }),
};
