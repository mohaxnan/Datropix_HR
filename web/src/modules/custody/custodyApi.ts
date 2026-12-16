import type { ApiClient } from '@datropix/api-client';
import type {
  AssetCategory,
  AssetInput,
  AssetState,
  AssetUpdate,
  AssignmentInput,
  AssignmentStatus,
  CorrectionInput,
  CustodyRequestInput,
  CustodyRequestKind,
  CustodyRequestStatus,
  DisputeInput,
  ReturnInput,
  TransferInput,
} from './custodyTypes';

export const CUSTODY_PAGE_SIZE = 50;
/** The largest page the API allows (the "assign" picker reads the available assets with it). */
export const CUSTODY_MAX_PAGE = 200;

function compact<T extends object>(query: T): T {
  return Object.fromEntries(Object.entries(query).filter(([, value]) => value !== undefined && value !== '')) as T;
}

const asset = (id: string) => ({ path: { asset_id: id } });
const request = (id: string) => ({ path: { request_id: id } });
const assignment = (id: string) => ({ path: { assignment_id: id } });

/** Every custody call (PROTOCOL §4: the generated client only — T-0124 contract). */
export const custodyApi = {
  listAssets: (
    client: ApiClient,
    query: { state?: AssetState; type_id?: string; category?: AssetCategory; cursor?: string; limit?: number } = {},
  ) => client.GET('/v1/custody/assets', { params: { query: compact({ limit: CUSTODY_PAGE_SIZE, ...query }) } }),
  createAsset: (client: ApiClient, body: AssetInput) => client.POST('/v1/custody/assets', { body }),
  updateAsset: (client: ApiClient, id: string, body: AssetUpdate) =>
    client.PUT('/v1/custody/assets/{asset_id}', { params: asset(id), body }),
  /** 409 while the asset is with an employee. */
  retireAsset: (client: ApiClient, id: string) => client.POST('/v1/custody/assets/{asset_id}/retire', { params: asset(id) }),
  /** `true`: an item in stock goes to maintenance; `false`: back in stock, repaired or (a lost one) found. */
  setMaintenance: (client: ApiClient, id: string, inMaintenance: boolean) =>
    client.POST('/v1/custody/assets/{asset_id}/maintenance', { params: asset(id), body: { in_maintenance: inMaintenance } }),
  listAssignments: (
    client: ApiClient,
    query: { employee_id?: string; asset_id?: string; status?: AssignmentStatus; cursor?: string } = {},
  ) =>
    client.GET('/v1/custody/assignments', { params: { query: compact({ limit: CUSTODY_PAGE_SIZE, ...query }) } }),
  getAssignment: (client: ApiClient, id: string) =>
    client.GET('/v1/custody/assignments/{assignment_id}', { params: assignment(id) }),
  /** 409 NOT_AVAILABLE when the asset is already with someone. */
  assign: (client: ApiClient, body: AssignmentInput) => client.POST('/v1/custody/assignments', { body }),
  /** The employee himself (EMPLOYEE) or HR recording the signed paper form (SIGNED_FORM): the server decides. */
  acknowledge: (client: ApiClient, id: string, undertakingId?: string) =>
    client.POST('/v1/custody/assignments/{assignment_id}/acknowledge', {
      params: assignment(id),
      body: undertakingId ? { undertaking_id: undertakingId } : null,
    }),
  /** Only the employee himself: HR is told, and corrects or cancels the hand-over. */
  dispute: (client: ApiClient, id: string, body: DisputeInput) =>
    client.POST('/v1/custody/assignments/{assignment_id}/dispute', { params: assignment(id), body }),
  correct: (client: ApiClient, id: string, body: CorrectionInput) =>
    client.POST('/v1/custody/assignments/{assignment_id}/correct', { params: assignment(id), body }),
  cancelHandover: (client: ApiClient, id: string) =>
    client.POST('/v1/custody/assignments/{assignment_id}/cancel', { params: assignment(id) }),
  transfer: (client: ApiClient, id: string, body: TransferInput) =>
    client.POST('/v1/custody/assignments/{assignment_id}/transfer', { params: assignment(id), body }),
  returnAssignment: (client: ApiClient, id: string, body: ReturnInput) =>
    client.POST('/v1/custody/assignments/{assignment_id}/return', { params: assignment(id), body }),
  clearance: (client: ApiClient, employeeId: string) =>
    client.GET('/v1/custody/employees/{employee_id}/clearance', { params: { path: { employee_id: employeeId } } }),
  /** Every type, archived ones last. */
  types: (client: ApiClient) => client.GET('/v1/custody/types'),
  /** The wording in force: what the employee reads before he confirms. */
  undertaking: (client: ApiClient) => client.GET('/v1/custody/undertaking'),
  summary: (client: ApiClient) => client.GET('/v1/custody/summary'),
  listRequests: (
    client: ApiClient,
    query: { employee_id?: string; kind?: CustodyRequestKind; status?: CustodyRequestStatus; cursor?: string } = {},
  ) => client.GET('/v1/custody/requests', { params: { query: compact({ limit: CUSTODY_PAGE_SIZE, ...query }) } }),
  getRequest: (client: ApiClient, id: string) => client.GET('/v1/custody/requests/{request_id}', { params: request(id) }),
  /** The caller's own request: an item of a type, or to give one back. */
  createRequest: (client: ApiClient, body: CustodyRequestInput) => client.POST('/v1/custody/requests', { body }),
  /** Only while it waits for the hand-over or the collection; a PENDING one is cancelled through its approval. */
  cancelRequest: (client: ApiClient, id: string) => client.POST('/v1/custody/requests/{request_id}/cancel', { params: request(id) }),
  receiptPdf: (client: ApiClient, id: string, kind: 'HANDOVER' | 'RETURN', language: 'AR' | 'EN') =>
    client.GET('/v1/custody/assignments/{assignment_id}/receipt/pdf', {
      params: { ...assignment(id), query: { kind, language } },
      parseAs: 'blob',
    }),
  /** 409 while anything is still with him. */
  clearancePdf: (client: ApiClient, employeeId: string, language: 'AR' | 'EN') =>
    client.GET('/v1/custody/employees/{employee_id}/clearance/pdf', {
      params: { path: { employee_id: employeeId }, query: { language } },
      parseAs: 'blob',
    }),
};
