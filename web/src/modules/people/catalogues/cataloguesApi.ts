import type { ApiClient, Schemas } from '@datropix/api-client';

/** The company's business units and grades (T-0249 S1): shapes and calls, the generated client only. */
export type BusinessUnit = Schemas['BusinessUnit'];
export type BusinessUnitInput = Schemas['BusinessUnitInput'];
export type BusinessUnitList = Schemas['BusinessUnitList'];
export type Grade = Schemas['Grade'];
export type GradeInput = Schemas['GradeInput'];
export type GradeList = Schemas['GradeList'];
/** Areas above the work locations (T-0249 S2). */
export type Area = Schemas['Area'];
export type AreaInput = Schemas['AreaInput'];
export type AreaList = Schemas['AreaList'];

const unit = (id: string) => ({ params: { path: { business_unit_id: id } } });
const grade = (id: string) => ({ params: { path: { grade_id: id } } });
const area = (id: string) => ({ params: { path: { area_id: id } } });

export const cataloguesApi = {
  /** Read with `people.employee.read` at any scope; managers and counts follow the reader's reach (`limited`). */
  listBusinessUnits: (client: ApiClient) => client.GET('/v1/people/business-units'),
  /** Written with `people.employee.write` for the whole company. 409 `code` DUPLICATE. */
  saveBusinessUnit: (client: ApiClient, id: string | null, body: BusinessUnitInput) =>
    id ? client.PUT('/v1/people/business-units/{business_unit_id}', { ...unit(id), body }) : client.POST('/v1/people/business-units', { body }),
  /** 409 `id` IN_USE while an employee or a dated change names it. */
  deleteBusinessUnit: (client: ApiClient, id: string) => client.DELETE('/v1/people/business-units/{business_unit_id}', unit(id)),
  listGrades: (client: ApiClient) => client.GET('/v1/people/grades'),
  saveGrade: (client: ApiClient, id: string | null, body: GradeInput) =>
    id ? client.PUT('/v1/people/grades/{grade_id}', { ...grade(id), body }) : client.POST('/v1/people/grades', { body }),
  deleteGrade: (client: ApiClient, id: string) => client.DELETE('/v1/people/grades/{grade_id}', grade(id)),
  /** Read with `people.employee.read` at any scope; the manager and the people count follow the reader's reach. */
  listAreas: (client: ApiClient) => client.GET('/v1/people/areas'),
  /** 400 `country` INVALID_VALUE (not a known alpha-3 code), 409 `code` DUPLICATE, 400 manager INACTIVE. */
  saveArea: (client: ApiClient, id: string | null, body: AreaInput) =>
    id ? client.PUT('/v1/people/areas/{area_id}', { ...area(id), body }) : client.POST('/v1/people/areas', { body }),
  /** 409 `id` IN_USE while a work location (also a closed one) is in the area. */
  deleteArea: (client: ApiClient, id: string) => client.DELETE('/v1/people/areas/{area_id}', area(id)),
  /** One page of the company's waiting dated changes (q689-6: the ones that name a value about to be switched off). */
  waitingChanges: (client: ApiClient, cursor?: string) =>
    client.GET('/v1/people/employment-changes', { params: { query: { status: 'SCHEDULED', limit: 200, ...(cursor ? { cursor } : {}) } } }),
};
