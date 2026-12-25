import type { ApiClient, Schemas } from '@datropix/api-client';

/** The structure overview, its gap lists and the assignment in place (T-0263 S1): the generated client only. */
export type StructureOverview = Schemas['StructureOverview'];
export type StructureGapPage = Schemas['StructureGapPage'];
export type StructureGapRow = Schemas['StructureGapRow'];
export type StructureAssignInput = Schemas['StructureAssignInput'];
export type StructureAssignResult = Schemas['StructureAssignResult'];
export type StructureAssignRow = Schemas['StructureAssignRow'];
export type StructureGap = 'WITHOUT_MANAGER' | 'WITHOUT_ORG_UNIT' | 'WITHOUT_WORK_LOCATION';

export const structureApi = {
  overview: (client: ApiClient) => client.GET('/v1/people/structure'),
  gap: (client: ApiClient, query: { gap: StructureGap; limit: number; cursor?: string }) =>
    client.GET('/v1/people/structure/gaps', { params: { query } }),
  /** One value for 1–100 employees; each row comes back DONE or REFUSED (a whole-request problem is a 400). */
  assign: (client: ApiClient, body: StructureAssignInput) => client.POST('/v1/people/structure/assign', { body }),
};
