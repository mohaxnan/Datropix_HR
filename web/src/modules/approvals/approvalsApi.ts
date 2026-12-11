import type { ApiClient } from '@datropix/api-client';
import type {
  ChainInput,
  DecisionInput,
  DelegationInput,
  RequestTypeInput,
  RequestTypeUpdate,
  ResubmitInput,
  SubmitInput,
} from './approvalsTypes';

type Paging = { limit?: number; cursor?: string };

function paging(query: Paging): Paging {
  return Object.fromEntries(Object.entries(query).filter(([, value]) => value !== undefined && value !== '')) as Paging;
}

export const APPROVALS_PAGE_SIZE = 50;

/** Every approvals call (PROTOCOL §4: the generated client only). */
export const approvalsApi = {
  listRequestTypes: (client: ApiClient) => client.GET('/v1/approvals/request-types'),
  createRequestType: (client: ApiClient, body: RequestTypeInput) => client.POST('/v1/approvals/request-types', { body }),
  updateRequestType: (client: ApiClient, id: string, body: RequestTypeUpdate) =>
    client.PUT('/v1/approvals/request-types/{request_type_id}', { params: { path: { request_type_id: id } }, body }),
  listChains: (client: ApiClient, typeId: string) =>
    client.GET('/v1/approvals/request-types/{request_type_id}/chains', { params: { path: { request_type_id: typeId } } }),
  createChain: (client: ApiClient, typeId: string, body: ChainInput) =>
    client.POST('/v1/approvals/request-types/{request_type_id}/chains', {
      params: { path: { request_type_id: typeId } },
      body,
    }),
  updateChain: (client: ApiClient, id: string, body: ChainInput) =>
    client.PUT('/v1/approvals/chains/{chain_id}', { params: { path: { chain_id: id } }, body }),

  listMyRequests: (client: ApiClient, query: Paging = {}) =>
    client.GET('/v1/approvals/requests', { params: { query: paging({ limit: APPROVALS_PAGE_SIZE, ...query }) } }),
  submitRequest: (client: ApiClient, body: SubmitInput) => client.POST('/v1/approvals/requests', { body }),
  getRequest: (client: ApiClient, id: string) =>
    client.GET('/v1/approvals/requests/{request_id}', { params: { path: { request_id: id } } }),
  cancelRequest: (client: ApiClient, id: string, comment: string | null) =>
    client.POST('/v1/approvals/requests/{request_id}/cancel', {
      params: { path: { request_id: id } },
      body: { comment },
    }),
  resubmitRequest: (client: ApiClient, id: string, body: ResubmitInput) =>
    client.POST('/v1/approvals/requests/{request_id}/resubmit', { params: { path: { request_id: id } }, body }),
  decide: (client: ApiClient, id: string, body: DecisionInput) =>
    client.POST('/v1/approvals/requests/{request_id}/decision', { params: { path: { request_id: id } }, body }),

  listInbox: (client: ApiClient, query: Paging = {}) =>
    client.GET('/v1/approvals/inbox', { params: { query: paging({ limit: APPROVALS_PAGE_SIZE, ...query }) } }),
  listMyHistory: (client: ApiClient, query: Paging = {}) =>
    client.GET('/v1/approvals/history', { params: { query: paging({ limit: APPROVALS_PAGE_SIZE, ...query }) } }),

  listDelegations: (client: ApiClient, query: Paging = {}) =>
    client.GET('/v1/approvals/delegations', { params: { query: paging({ limit: APPROVALS_PAGE_SIZE, ...query }) } }),
  createDelegation: (client: ApiClient, body: DelegationInput) => client.POST('/v1/approvals/delegations', { body }),
  revokeDelegation: (client: ApiClient, id: string) =>
    client.POST('/v1/approvals/delegations/{delegation_id}/revoke', { params: { path: { delegation_id: id } } }),

  /** Pickers (access module): users and roles. Both may be refused (403) — the pickers fall back to typing. */
  listUsers: (client: ApiClient) => client.GET('/v1/access/users', { params: { query: { limit: 200 } } }),
  listRoles: (client: ApiClient) => client.GET('/v1/access/roles'),
};
