import type { ApiClient, Schemas, paths } from '@datropix/api-client';
import type {
  AfterApproval,
  Audience,
  DryRunInput,
  ChainInput,
  DecisionInput,
  DelegationInput,
  RequestFormInput,
  RequestTypeInput,
  RequestTypeUpdate,
  ResubmitInput,
  SubmitInput,
} from './approvalsTypes';

/** What the list of all requests and its Excel file are asked with: the same filter (T-0206). */
export type AllRequestsQuery = NonNullable<paths['/v1/approvals/all-requests/xlsx']['get']['parameters']['query']>;

type Paging = { limit?: number; cursor?: string };

function paging(query: Paging): Paging {
  return Object.fromEntries(Object.entries(query).filter(([, value]) => value !== undefined && value !== '')) as Paging;
}

export const APPROVALS_PAGE_SIZE = 50;

/** Every approvals call (PROTOCOL §4: the generated client only). */
export const approvalsApi = {
  listRequestTypes: (client: ApiClient) => client.GET('/v1/approvals/request-types'),
  getRequestType: (client: ApiClient, id: string) =>
    client.GET('/v1/approvals/request-types/{request_type_id}', { params: { path: { request_type_id: id } } }),
  createRequestType: (client: ApiClient, body: RequestTypeInput) => client.POST('/v1/approvals/request-types', { body }),
  updateRequestType: (client: ApiClient, id: string, body: RequestTypeUpdate) =>
    client.PUT('/v1/approvals/request-types/{request_type_id}', { params: { path: { request_type_id: id } }, body }),
  deleteRequestType: (client: ApiClient, id: string) =>
    client.DELETE('/v1/approvals/request-types/{request_type_id}', { params: { path: { request_type_id: id } } }),

  // Request designer (T-0147).
  getForm: (client: ApiClient, id: string, version: 'draft' | 'published' | number = 'draft') =>
    client.GET('/v1/approvals/request-types/{request_type_id}/form', {
      params: { path: { request_type_id: id }, query: { version: String(version) } },
    }),
  saveForm: (client: ApiClient, id: string, body: RequestFormInput) =>
    client.PUT('/v1/approvals/request-types/{request_type_id}/form', { params: { path: { request_type_id: id } }, body }),
  discardFormDraft: (client: ApiClient, id: string) =>
    client.DELETE('/v1/approvals/request-types/{request_type_id}/form', { params: { path: { request_type_id: id } } }),
  saveAudience: (client: ApiClient, id: string, body: Audience) =>
    client.PUT('/v1/approvals/request-types/{request_type_id}/audience', { params: { path: { request_type_id: id } }, body }),
  previewAudience: (client: ApiClient, id: string, body: Audience) =>
    client.POST('/v1/approvals/request-types/{request_type_id}/audience/preview', {
      params: { path: { request_type_id: id } },
      body,
    }),
  saveAfterApproval: (client: ApiClient, id: string, body: AfterApproval) =>
    client.PUT('/v1/approvals/request-types/{request_type_id}/after-approval', {
      params: { path: { request_type_id: id } },
      body,
    }),
  checkPublish: (client: ApiClient, id: string) =>
    client.POST('/v1/approvals/request-types/{request_type_id}/publish/check', { params: { path: { request_type_id: id } } }),
  publish: (client: ApiClient, id: string, expected_draft_version: number) =>
    client.POST('/v1/approvals/request-types/{request_type_id}/publish', {
      params: { path: { request_type_id: id } },
      body: { expected_draft_version },
    }),
  listAvailableTypes: (client: ApiClient, subjectEmployeeId?: string | null) =>
    client.GET('/v1/approvals/request-types/available', {
      params: { query: subjectEmployeeId ? { subject_employee_id: subjectEmployeeId } : {} },
    }),
  dryRun: (client: ApiClient, body: DryRunInput) => client.POST('/v1/approvals/requests/dry-run', { body }),
  /** Legal entities and org units for the audience rules (both may be refused → the rule shows a notice). */
  listLegalEntities: (client: ApiClient) => client.GET('/v1/tenancy/legal-entities', { params: { query: { limit: 100 } } }),
  listOrgUnits: (client: ApiClient) => client.GET('/v1/people/org-units'),

  listChains: (client: ApiClient, typeId: string) =>
    client.GET('/v1/approvals/request-types/{request_type_id}/chains', { params: { path: { request_type_id: typeId } } }),
  /** What a path condition of this type may ask about (T-0236 A2). */
  listConditionFacts: (client: ApiClient, typeId: string) =>
    client.GET('/v1/approvals/request-types/{request_type_id}/condition-facts', { params: { path: { request_type_id: typeId } } }),
  createChain: (client: ApiClient, typeId: string, body: ChainInput) =>
    client.POST('/v1/approvals/request-types/{request_type_id}/chains', {
      params: { path: { request_type_id: typeId } },
      body,
    }),
  /** Same conditions, steps, tasks and actions under another name; switched off until somebody publishes it. */
  copyChain: (client: ApiClient, id: string, name: string) =>
    client.POST('/v1/approvals/chains/{chain_id}/copy', { params: { path: { chain_id: id } }, body: { name } }),
  /** 204. 409 `chain` LAST_FALLBACK, 409 `expected_version` STALE_VERSION. */
  removeChain: (client: ApiClient, id: string, expectedVersion: number) =>
    client.DELETE('/v1/approvals/chains/{chain_id}', { params: { path: { chain_id: id }, query: { expected_version: expectedVersion } } }),
  /** `expectedVersion`: the chain's `version` on the screen; another one now = 409 STALE_VERSION (q569-1). */
  updateChain: (client: ApiClient, id: string, body: ChainInput, expectedVersion?: number) =>
    client.PUT('/v1/approvals/chains/{chain_id}', {
      params: { path: { chain_id: id }, query: expectedVersion === undefined ? {} : { expected_version: expectedVersion } },
      body,
    }),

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

  listAllRequests: (client: ApiClient, query: AllRequestsQuery, cursor?: string) =>
    client.GET('/v1/approvals/all-requests', { params: { query: { ...query, ...paging({ limit: APPROVALS_PAGE_SIZE, cursor }) } } }),
  exportAllRequests: (client: ApiClient, query: AllRequestsQuery) =>
    client.GET('/v1/approvals/all-requests/xlsx', { params: { query }, parseAs: 'blob' }),
  /** The approver is away (T-0206): his step goes to somebody else, or is decided in his place. */
  handOver: (client: ApiClient, id: string, body: Schemas['HandOverInput']) =>
    client.POST('/v1/approvals/requests/{request_id}/hand-over', { params: { path: { request_id: id } }, body }),
  decideFor: (client: ApiClient, id: string, body: Schemas['DecideForInput']) =>
    client.POST('/v1/approvals/requests/{request_id}/decide-for', { params: { path: { request_id: id } }, body }),
  remind: (client: ApiClient, id: string) =>
    client.POST('/v1/approvals/requests/{request_id}/remind', { params: { path: { request_id: id } } }),
  requestPdf: (client: ApiClient, id: string, language: 'AR' | 'EN') =>
    client.GET('/v1/approvals/requests/{request_id}/pdf', {
      params: { path: { request_id: id }, query: { language } },
      parseAs: 'blob',
    }),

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
  listUsers: (client: ApiClient, cursor?: string) => client.GET('/v1/access/users', { params: { query: paging({ limit: 200, cursor }) } }),
  listRoles: (client: ApiClient) => client.GET('/v1/access/roles'),
};
