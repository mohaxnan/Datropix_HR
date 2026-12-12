import type { ApiClient } from '@datropix/api-client';
import type { PenaltyPreviewInput, ViolationInput, ViolationStatus, ViolationTypeInput, ViolationTypeUpdate } from './disciplineTypes';

export const DISCIPLINE_PAGE_SIZE = 50;

function compact<T extends object>(query: T): T {
  return Object.fromEntries(Object.entries(query).filter(([, value]) => value !== undefined && value !== '')) as T;
}

/** Every discipline call (PROTOCOL §4: the generated client only — T-0124 contract). */
export const disciplineApi = {
  /** The violation table (seeded from the model work regulation on first use). */
  listTypes: (client: ApiClient) => client.GET('/v1/discipline/violation-types'),
  createType: (client: ApiClient, body: ViolationTypeInput) => client.POST('/v1/discipline/violation-types', { body }),
  /** Recorded violations keep their frozen penalty: an edit only changes the future. */
  updateType: (client: ApiClient, code: string, body: ViolationTypeUpdate) =>
    client.PUT('/v1/discipline/violation-types/{violation_code}', { params: { path: { violation_code: code } }, body }),
  listViolations: (client: ApiClient, query: { employee_id?: string; status?: ViolationStatus; cursor?: string } = {}) =>
    client.GET('/v1/discipline/violations', { params: { query: compact({ limit: DISCIPLINE_PAGE_SIZE, ...query }) } }),
  /** Records the violation AND opens its approval request (one transaction on the server). */
  record: (client: ApiClient, body: ViolationInput) => client.POST('/v1/discipline/violations', { body }),
  get: (client: ApiClient, id: string) =>
    client.GET('/v1/discipline/violations/{violation_id}', { params: { path: { violation_id: id } } }),
  /** Which penalty the table proposes (nothing is written). */
  preview: (client: ApiClient, body: PenaltyPreviewInput) => client.POST('/v1/discipline/violations/preview', { body }),
};
