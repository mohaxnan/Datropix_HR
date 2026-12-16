import type { ApiClient, Schemas } from '@datropix/api-client';

export type HeadcountReport = Schemas['HeadcountReport'];
export type AttendanceReport = Schemas['AttendanceReport'];
export type LeaveReport = Schemas['LeaveReport'];
export type PayrollReport = Schemas['PayrollReport'];
export type ExpiringDocumentsReport = Schemas['ExpiringDocumentsReport'];
export type EosLiabilityReport = Schemas['EosLiabilityReport'];
export type LoansReport = Schemas['LoansReport'];
export type DisciplineReport = Schemas['DisciplineReport'];
export type GroupCount = Schemas['GroupCount'];
export type ReportEmployee = Schemas['ReportEmployee'];
export type PayrollRun = Schemas['PayrollRun'];
/** Who is on the salary handover sheet (T-0168): the whole run, one department, or chosen people. */
export type HandoverInput = Schemas['HandoverInput'];

/**
 * The filters a report page keeps in its URL (decision R3). Each call sends only the ones its
 * operation takes; an unset filter is left out and the server applies its default.
 */
export interface ReportFilters {
  from?: string;
  to?: string;
  as_of?: string;
  legal_entity_id?: string;
  org_unit_id?: string;
  within_days?: number;
  run_id?: string;
}

const RUNS_PAGE = 100;
/** The workbook as bytes: `parseAs: 'blob'` (the contract's xlsx response). */
const xlsx = { parseAs: 'blob' } as const;

const scope = (f: ReportFilters) => ({ legal_entity_id: f.legal_entity_id, org_unit_id: f.org_unit_id });
const period = (f: ReportFilters) => ({ ...scope(f), from: f.from, to: f.to });

/** Every `/v1/reports/*` call, through the generated client (PROTOCOL §4). */
export const reportsApi = {
  catalog: (client: ApiClient) => client.GET('/v1/reports'),

  headcount: (client: ApiClient, f: ReportFilters) =>
    client.GET('/v1/reports/headcount', { params: { query: { ...period(f), as_of: f.as_of } } }),
  headcountXlsx: (client: ApiClient, f: ReportFilters) =>
    client.GET('/v1/reports/headcount/xlsx', { params: { query: { ...period(f), as_of: f.as_of } }, ...xlsx }),

  attendance: (client: ApiClient, f: ReportFilters) =>
    client.GET('/v1/reports/attendance', { params: { query: period(f) } }),
  attendanceXlsx: (client: ApiClient, f: ReportFilters) =>
    client.GET('/v1/reports/attendance/xlsx', { params: { query: period(f) }, ...xlsx }),

  leave: (client: ApiClient, f: ReportFilters) =>
    client.GET('/v1/reports/leave', { params: { query: { ...scope(f), from: f.from, as_of: f.as_of } } }),
  leaveXlsx: (client: ApiClient, f: ReportFilters) =>
    client.GET('/v1/reports/leave/xlsx', { params: { query: { ...scope(f), from: f.from, as_of: f.as_of } }, ...xlsx }),

  /** Needs a run: the caller does not call it before one is picked. */
  payroll: (client: ApiClient, f: ReportFilters & { run_id: string }) =>
    client.GET('/v1/reports/payroll', { params: { query: { run_id: f.run_id, org_unit_id: f.org_unit_id } } }),
  payrollXlsx: (client: ApiClient, f: ReportFilters & { run_id: string }) =>
    client.GET('/v1/reports/payroll/xlsx', { params: { query: { run_id: f.run_id, org_unit_id: f.org_unit_id } }, ...xlsx }),

  /** The salary handover sheet (POST: a list of people does not fit a URL). */
  handoverPdf: (client: ApiClient, body: HandoverInput) =>
    client.POST('/v1/reports/payroll/handover/pdf', { body, parseAs: 'blob' }),
  handoverXlsx: (client: ApiClient, body: HandoverInput) =>
    client.POST('/v1/reports/payroll/handover/xlsx', { body, parseAs: 'blob' }),

  expiringDocuments: (client: ApiClient, f: ReportFilters) =>
    client.GET('/v1/reports/expiring-documents', { params: { query: { ...scope(f), within_days: f.within_days } } }),
  expiringDocumentsXlsx: (client: ApiClient, f: ReportFilters) =>
    client.GET('/v1/reports/expiring-documents/xlsx', { params: { query: { ...scope(f), within_days: f.within_days } }, ...xlsx }),

  eosLiability: (client: ApiClient, f: ReportFilters) =>
    client.GET('/v1/reports/eos-liability', { params: { query: { ...scope(f), as_of: f.as_of } } }),
  eosLiabilityXlsx: (client: ApiClient, f: ReportFilters) =>
    client.GET('/v1/reports/eos-liability/xlsx', { params: { query: { ...scope(f), as_of: f.as_of } }, ...xlsx }),

  loans: (client: ApiClient, f: ReportFilters) => client.GET('/v1/reports/loans', { params: { query: scope(f) } }),
  loansXlsx: (client: ApiClient, f: ReportFilters) =>
    client.GET('/v1/reports/loans/xlsx', { params: { query: scope(f) }, ...xlsx }),

  discipline: (client: ApiClient, f: ReportFilters) =>
    client.GET('/v1/reports/discipline', { params: { query: period(f) } }),
  disciplineXlsx: (client: ApiClient, f: ReportFilters) =>
    client.GET('/v1/reports/discipline/xlsx', { params: { query: period(f) }, ...xlsx }),

  /** Runs to pick from for the payroll report (newest first), one entity or all. */
  runs: (client: ApiClient, legalEntityId: string | undefined) =>
    client.GET('/v1/payroll/runs', { params: { query: { legal_entity_id: legalEntityId, limit: RUNS_PAGE } } }),
  /** Filter options; a failure only leaves the select with "all". */
  legalEntities: (client: ApiClient) => client.GET('/v1/tenancy/legal-entities', { params: { query: { limit: 100 } } }),
  /** With an entity: the departments its employees are or were in, and the ones above them (T-0191). */
  orgUnits: (client: ApiClient, legalEntityId?: string) =>
    client.GET('/v1/people/org-units', { params: { query: { legal_entity_id: legalEntityId } } }),
};
