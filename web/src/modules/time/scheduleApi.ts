import type { ApiClient } from '@datropix/api-client';
import type {
  EmployeeRuleBatchInput,
  EmployeeRuleDetails,
  EmployeeRuleEndInput,
  EmployeeRuleInput,
  EmployeeRuleKind,
  RosterChangeInput,
  RosterPublishInput,
  RosterScopeInput,
  WorkPatternInput,
} from './scheduleTypes';

/**
 * Filters shared by the roster read, its export and its draft scope (`q` not in the scope). With `work_location_id`
 * or `unassigned` set, the scope leaves org-unit drafts out (T-0116 u737-9).
 */
export interface RosterFilters {
  legal_entity_id?: string;
  org_unit_id?: string;
  shift_id?: string;
  q?: string;
  work_location_id?: string;
  unassigned?: boolean;
}

/** The roster read alone takes the grouping (T-0262 S1). */
export interface RosterViewFilters extends RosterFilters {
  group_by?: RosterGroupBy;
}
export type RosterGroupBy = 'ORG_UNIT' | 'WORK_LOCATION';

export const ROSTER_PAGE_SIZE = 50;
/** Most `employee_ids` one scope names: the server's `MAX_CHANGE_EMPLOYEES` (attendance `roster.rs`). */
export const MAX_SCOPE_EMPLOYEES = 500;

/** The contract types binary content as `string`; the browser sends the bytes themselves. */
const excelBody = (content: ArrayBuffer) => ({
  headers: { 'Content-Type': 'application/octet-stream' },
  body: content as unknown as string,
  bodySerializer: (body: unknown) => body as BodyInit,
});

function compact<T extends object>(query: T): T {
  return Object.fromEntries(Object.entries(query).filter(([, value]) => value !== undefined && value !== '')) as T;
}

/** Every work-pattern / roster / special-case call (PROTOCOL §4: the generated client only). T-0144 contract. */
export const scheduleApi = {
  listPatterns: (client: ApiClient, includeInactive = false) =>
    client.GET('/v1/time/patterns', { params: { query: includeInactive ? { include_inactive: true } : {} } }),
  getPattern: (client: ApiClient, id: string) =>
    client.GET('/v1/time/patterns/{pattern_id}', { params: { path: { pattern_id: id } } }),
  createPattern: (client: ApiClient, body: WorkPatternInput) => client.POST('/v1/time/patterns', { body }),
  updatePattern: (client: ApiClient, id: string, body: WorkPatternInput) =>
    client.PUT('/v1/time/patterns/{pattern_id}', { params: { path: { pattern_id: id } }, body }),
  deactivatePattern: (client: ApiClient, id: string) =>
    client.POST('/v1/time/patterns/{pattern_id}/deactivate', { params: { path: { pattern_id: id } } }),
  activatePattern: (client: ApiClient, id: string) =>
    client.POST('/v1/time/patterns/{pattern_id}/activate', { params: { path: { pattern_id: id } } }),

  roster: (
    client: ApiClient,
    query: RosterViewFilters & { from: string; to: string; include_drafts?: boolean; cursor?: string; limit?: number },
  ) => client.GET('/v1/time/roster', { params: { query: compact({ limit: ROSTER_PAGE_SIZE, ...query }) } }),
  exportRoster: (client: ApiClient, query: RosterFilters & { from: string; to: string }) =>
    client.GET('/v1/time/roster/export', { params: { query: compact(query) } }),
  createChanges: (client: ApiClient, body: RosterChangeInput) => client.POST('/v1/time/roster/changes', { body }),
  deleteChange: (client: ApiClient, assignmentId: string) =>
    client.DELETE('/v1/time/roster/changes/{assignment_id}', { params: { path: { assignment_id: assignmentId } } }),
  discardDrafts: (client: ApiClient, body: RosterScopeInput) => client.POST('/v1/time/roster/discard', { body }),
  previewPublish: (client: ApiClient, body: RosterScopeInput) => client.POST('/v1/time/roster/publish/preview', { body }),
  publish: (client: ApiClient, body: RosterPublishInput) => client.POST('/v1/time/roster/publish', { body }),
  unpublish: (client: ApiClient, assignmentIds: string[]) =>
    client.POST('/v1/time/roster/unpublish', { body: { assignment_ids: assignmentIds } }),
  /** The roster from one Excel file (T-0262 S2): the template, then the same file for the drafts and for its rejected rows. */
  rosterImportTemplate: (client: ApiClient) => client.GET('/v1/time/roster/import/template', { parseAs: 'blob' }),
  importRoster: (client: ApiClient, content: ArrayBuffer) => client.POST('/v1/time/roster/import', excelBody(content)),
  rejectedRosterRows: (client: ApiClient, content: ArrayBuffer) =>
    client.POST('/v1/time/roster/import/rejected', { parseAs: 'blob', ...excelBody(content) }),

  listRules: (client: ApiClient, employeeId?: string) =>
    client.GET('/v1/time/employee-rules', { params: { query: compact({ employee_id: employeeId }) } }),
  /** A page of one kind, with where each employee works (T-0284). */
  listRulesOf: (client: ApiClient, query: { kind: EmployeeRuleKind; limit: number; cursor?: string }) =>
    client.GET('/v1/time/employee-rules', { params: { query: compact(query) } }),
  /** The same special case for up to 200 employees; each is answered on its own. */
  createRules: (client: ApiClient, body: EmployeeRuleBatchInput) => client.POST('/v1/time/employee-rules/batch', { body }),
  /** Ends up to 200 special cases on a day; each is answered on its own. */
  endRules: (client: ApiClient, body: EmployeeRuleEndInput) => client.POST('/v1/time/employee-rules/end', { body }),
  createRule: (client: ApiClient, body: EmployeeRuleInput) => client.POST('/v1/time/employee-rules', { body }),
  updateRule: (client: ApiClient, id: string, body: EmployeeRuleDetails) =>
    client.PUT('/v1/time/employee-rules/{rule_id}', { params: { path: { rule_id: id } }, body }),
  deleteRule: (client: ApiClient, id: string) =>
    client.DELETE('/v1/time/employee-rules/{rule_id}', { params: { path: { rule_id: id } } }),

  mySchedule: (client: ApiClient, from: string, to: string) => client.GET('/v1/me/schedule', { params: { query: { from, to } } }),
};
