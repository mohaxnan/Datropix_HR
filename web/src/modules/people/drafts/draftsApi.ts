import type { ApiClient, Schemas } from '@datropix/api-client';
import type { ApiFailure, ClientResult } from '@/lib/apiResult';

/** People who are not entered completely yet (T-0210). Their data is never kept in the browser. */
export type EmployeeDraft = Schemas['EmployeeDraft'];
export type EmployeeDraftData = Schemas['EmployeeDraftData'];
export type EmployeeDraftItem = Schemas['EmployeeDraftItem'];

const path = (id: string) => ({ params: { path: { draft_id: id } } });

export const draftsApi = {
  list: (client: ApiClient) => client.GET('/v1/people/employee-drafts'),
  get: (client: ApiClient, id: string) => client.GET('/v1/people/employee-drafts/{draft_id}', path(id)),
  create: (client: ApiClient, body: EmployeeDraftData) => client.POST('/v1/people/employee-drafts', { body }),
  update: (client: ApiClient, id: string, version: number, data: EmployeeDraftData) =>
    client.PUT('/v1/people/employee-drafts/{draft_id}', { ...path(id), body: { version, data } }),
  discard: async (client: ApiClient, id: string): Promise<ClientResult<true>> => {
    const { error, response } = await client.DELETE('/v1/people/employee-drafts/{draft_id}', path(id));
    return { data: response.ok ? true : undefined, error, response };
  },
  finish: (client: ApiClient, id: string, version: number) =>
    client.POST('/v1/people/employee-drafts/{draft_id}/finish', { ...path(id), body: { version } }),
};

const has = (failure: ApiFailure, code: string) => failure.details.some((detail) => detail.code === code);
/** Somebody saved the same person meanwhile. */
export const isChanged = (failure: ApiFailure) => has(failure, 'DRAFT_CHANGED');
/** A new hire joined the draft's pre-hire space (T-0264 S2): his file is published from HR's review, not finished here. */
export const isJoined = (failure: ApiFailure) => failure.details.some((detail) => detail.field === 'space' && detail.code === 'JOINED');
/** The company has 100 unfinished people. */
export const isFull = (failure: ApiFailure) => has(failure, 'LIMIT_REACHED');
