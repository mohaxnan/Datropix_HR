import type { ApiClient } from '@datropix/api-client';
import type { CategoryNames } from './categories';
import type { LogQuery } from './logModel';
import type { SeverityChange } from './severities';
import type {
  ObjectionDecisionInput,
  ObjectionStatus,
  PenaltyPreviewInput,
  ViolationExemptionInput,
  ViolationInput,
  ViolationReportInput,
  ViolationReportStatus,
  ViolationReportUpdate,
  ViolationStatus,
  ViolationTypeInput,
  ViolationTypeUpdate,
} from './disciplineTypes';

export const DISCIPLINE_PAGE_SIZE = 50;

function compact<T extends object>(query: T): T {
  return Object.fromEntries(Object.entries(query).filter(([, value]) => value !== undefined && value !== '')) as T;
}

/** Every discipline call (PROTOCOL §4: the generated client only — T-0124 + T-0142 contract). */
export const disciplineApi = {
  /** The violation table (seeded from the model work regulation on first use). */
  listTypes: (client: ApiClient) => client.GET('/v1/discipline/violation-types'),
  /** Only the active ones that apply to this employee: for recording or reporting one. */
  listTypesFor: (client: ApiClient, employeeId: string) =>
    client.GET('/v1/discipline/violation-types', { params: { query: { employee_id: employeeId } } }),
  /** On or off and nothing else: a change of the rule that somebody else made meanwhile stays. */
  switchType: (client: ApiClient, code: string, active: boolean) =>
    client.PUT('/v1/discipline/violation-types/{violation_code}/active', { params: { path: { violation_code: code } }, body: { active } }),
  /** Only a rule the company added and that nothing names. */
  deleteType: async (client: ApiClient, code: string) => {
    const result = await client.DELETE('/v1/discipline/violation-types/{violation_code}', { params: { path: { violation_code: code } } });
    // 204 has no body: callApi needs `data` to count it a success.
    return { ...result, data: result.response.ok ? true : undefined };
  },
  /** The law's penalties of a rule again, all of them. */
  resetType: (client: ApiClient, code: string) =>
    client.POST('/v1/discipline/violation-types/{violation_code}/reset', { params: { path: { violation_code: code } }, body: {} }),
  listCategories: (client: ApiClient) => client.GET('/v1/discipline/categories'),
  /** The server makes the code; `code` names one that rules are in already without a name. */
  createCategory: (client: ApiClient, body: CategoryNames & { code?: string }) => client.POST('/v1/discipline/categories', { body }),
  updateCategory: (client: ApiClient, code: string, body: CategoryNames) =>
    client.PUT('/v1/discipline/categories/{category_code}', { params: { path: { category_code: code } }, body }),
  /** Only one that no rule is in. */
  deleteCategory: async (client: ApiClient, code: string) => {
    const result = await client.DELETE('/v1/discipline/categories/{category_code}', { params: { path: { category_code: code } } });
    return { ...result, data: result.response.ok ? true : undefined };
  },
  /** The severities of the company, the least serious first, with those switched off. */
  listSeverities: (client: ApiClient) => client.GET('/v1/discipline/severities'),
  /** The server makes the code and puts it last. */
  createSeverity: (client: ApiClient, body: CategoryNames) => client.POST('/v1/discipline/severities', { body }),
  /** A place that is left out stays. */
  updateSeverity: (client: ApiClient, code: string, body: SeverityChange) =>
    client.PUT('/v1/discipline/severities/{severity_code}', { params: { path: { severity_code: code } }, body }),
  log: (client: ApiClient, query: LogQuery, cursor?: string) =>
    client.GET('/v1/discipline/log', { params: { query: compact({ ...query, limit: DISCIPLINE_PAGE_SIZE, cursor }) } }),
  /** One violation of the log and its place in the list with the same filters. */
  logEntry: (client: ApiClient, id: string, query: LogQuery) =>
    client.GET('/v1/discipline/log/{violation_id}', { params: { path: { violation_id: id }, query } }),
  /** HR told the employee (T-0327): from now on he sees the violation and his days to answer run. */
  told: (client: ApiClient, id: string) => client.POST('/v1/discipline/violations/{violation_id}/told', { params: { path: { violation_id: id } } }),
  exempt: (client: ApiClient, id: string, body: ViolationExemptionInput) =>
    client.POST('/v1/discipline/violations/{violation_id}/exemption', { params: { path: { violation_id: id } }, body }),
  listReports: (client: ApiClient, query: { status?: ViolationReportStatus; mine?: boolean; cursor?: string } = {}) =>
    client.GET('/v1/discipline/reports', { params: { query: compact({ limit: DISCIPLINE_PAGE_SIZE, ...query }) } }),
  getReport: (client: ApiClient, id: string) => client.GET('/v1/discipline/reports/{report_id}', { params: { path: { report_id: id } } }),
  createReport: (client: ApiClient, body: ViolationReportInput) => client.POST('/v1/discipline/reports', { body }),
  /** Only while it is returned to who sent it; it is then sent again through its request. */
  updateReport: (client: ApiClient, id: string, body: ViolationReportUpdate) =>
    client.PUT('/v1/discipline/reports/{report_id}', { params: { path: { report_id: id } }, body }),
  createType: (client: ApiClient, body: ViolationTypeInput) => client.POST('/v1/discipline/violation-types', { body }),
  /** Recorded violations keep their frozen penalty: an edit only changes the future. */
  updateType: (client: ApiClient, code: string, body: ViolationTypeUpdate) =>
    client.PUT('/v1/discipline/violation-types/{violation_code}', { params: { path: { violation_code: code } }, body }),
  listViolations: (client: ApiClient, query: { employee_id?: string; status?: ViolationStatus; cursor?: string; limit?: number } = {}) =>
    client.GET('/v1/discipline/violations', { params: { query: compact({ limit: DISCIPLINE_PAGE_SIZE, ...query }) } }),
  /** Records the violation AND opens its approval request (one transaction on the server). */
  record: (client: ApiClient, body: ViolationInput) => client.POST('/v1/discipline/violations', { body }),
  get: (client: ApiClient, id: string) =>
    client.GET('/v1/discipline/violations/{violation_id}', { params: { path: { violation_id: id } } }),
  /** Which penalty the table proposes (nothing is written). */
  preview: (client: ApiClient, body: PenaltyPreviewInput) => client.POST('/v1/discipline/violations/preview', { body }),
  /** The case events, oldest first, with the computed deadlines (never the investigation notes). */
  timeline: (client: ApiClient, id: string) =>
    client.GET('/v1/discipline/violations/{violation_id}/timeline', { params: { path: { violation_id: id } } }),
  listObjections: (
    client: ApiClient,
    query: { employee_id?: string; status?: ObjectionStatus; overdue?: boolean; cursor?: string; limit?: number } = {},
  ) => client.GET('/v1/discipline/objections', { params: { query: compact({ limit: DISCIPLINE_PAGE_SIZE, ...query }) } }),
  getObjection: (client: ApiClient, id: string) =>
    client.GET('/v1/discipline/objections/{objection_id}', { params: { path: { objection_id: id } } }),
  /** Accept / amend (lower amount) / reject, with written reasons the employee reads. */
  decideObjection: (client: ApiClient, id: string, body: ObjectionDecisionInput) =>
    client.POST('/v1/discipline/objections/{objection_id}/decision', { params: { path: { objection_id: id } }, body }),
  /**
   * Cancelling a case = cancelling its approval request (the contract has no violation cancel call; the
   * server cancels the violation with its request, T-0124).
   */
  cancelRequest: (client: ApiClient, requestId: string, comment: string) =>
    client.POST('/v1/approvals/requests/{request_id}/cancel', { params: { path: { request_id: requestId } }, body: { comment } }),
};
