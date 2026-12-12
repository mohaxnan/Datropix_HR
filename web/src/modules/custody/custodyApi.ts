import type { ApiClient } from '@datropix/api-client';
import type { AssetCategory, AssetInput, AssetStatus, AssetUpdate, AssignmentInput, AssignmentStatus, ReturnInput } from './custodyTypes';

export const CUSTODY_PAGE_SIZE = 50;
/** The largest page the API allows (the "assign" picker reads the available assets with it). */
export const CUSTODY_MAX_PAGE = 200;

function compact<T extends object>(query: T): T {
  return Object.fromEntries(Object.entries(query).filter(([, value]) => value !== undefined && value !== '')) as T;
}

const asset = (id: string) => ({ path: { asset_id: id } });
const assignment = (id: string) => ({ path: { assignment_id: id } });

/** Every custody call (PROTOCOL §4: the generated client only — T-0124 contract). */
export const custodyApi = {
  listAssets: (
    client: ApiClient,
    query: { status?: AssetStatus; category?: AssetCategory; cursor?: string; limit?: number } = {},
  ) => client.GET('/v1/custody/assets', { params: { query: compact({ limit: CUSTODY_PAGE_SIZE, ...query }) } }),
  createAsset: (client: ApiClient, body: AssetInput) => client.POST('/v1/custody/assets', { body }),
  updateAsset: (client: ApiClient, id: string, body: AssetUpdate) =>
    client.PUT('/v1/custody/assets/{asset_id}', { params: asset(id), body }),
  /** 409 while the asset is with an employee. */
  retireAsset: (client: ApiClient, id: string) => client.POST('/v1/custody/assets/{asset_id}/retire', { params: asset(id) }),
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
  acknowledge: (client: ApiClient, id: string) =>
    client.POST('/v1/custody/assignments/{assignment_id}/acknowledge', { params: assignment(id) }),
  returnAssignment: (client: ApiClient, id: string, body: ReturnInput) =>
    client.POST('/v1/custody/assignments/{assignment_id}/return', { params: assignment(id), body }),
  clearance: (client: ApiClient, employeeId: string) =>
    client.GET('/v1/custody/employees/{employee_id}/clearance', { params: { path: { employee_id: employeeId } } }),
};
