import type { ApiClient } from '@datropix/api-client';
import type {
  ObjectionDecisionInput,
  ObjectionStatus,
  PenaltyPreviewInput,
  ViolationInput,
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
