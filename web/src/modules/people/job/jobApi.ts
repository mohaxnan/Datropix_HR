import type { ApiClient, Schemas } from '@datropix/api-client';

/** Dated job changes and work locations (T-0200): shapes and calls, the generated client only. */
export type EmploymentField = Schemas['EmploymentField'];
export type EmploymentPlacement = Schemas['EmploymentPlacement'];
export type EmploymentChange = Schemas['EmploymentChange'];
export type EmploymentChangeInput = Schemas['EmploymentChangeInput'];
export type EmploymentChangeList = Schemas['EmploymentChangeList'];
export type EmploymentChangeStatus = Schemas['EmploymentChangeStatus'];
export type WorkLocation = Schemas['WorkLocation'];
export type WorkLocationInput = Schemas['WorkLocationInput'];
export type WorkLocationHeadInput = Schemas['WorkLocationHeadInput'];

const employee = (id: string) => ({ params: { path: { employee_id: id } } });

export const jobApi = {
  listChanges: (client: ApiClient, id: string) =>
    client.GET('/v1/people/employees/{employee_id}/employment-changes', employee(id)),
  createChange: (client: ApiClient, id: string, body: EmploymentChangeInput) =>
    client.POST('/v1/people/employees/{employee_id}/employment-changes', { ...employee(id), body }),
  cancelChange: (client: ApiClient, id: string, changeId: string) =>
    client.POST('/v1/people/employees/{employee_id}/employment-changes/{change_id}/cancel', {
      params: { path: { employee_id: id, change_id: changeId } },
    }),
  listCompanyChanges: (client: ApiClient, query: { status: EmploymentChangeStatus; limit: number; cursor?: string }) =>
    client.GET('/v1/people/employment-changes', { params: { query } }),
  listWorkLocations: (client: ApiClient) => client.GET('/v1/people/work-locations'),
  saveWorkLocation: (client: ApiClient, locationId: string | null, body: WorkLocationInput) =>
    locationId
      ? client.PUT('/v1/people/work-locations/{work_location_id}', { params: { path: { work_location_id: locationId } }, body })
      : client.POST('/v1/people/work-locations', { body }),
  /** The manager of a place (approval step «branch manager», T-0236); `employee_id` null clears him. */
  setWorkLocationHead: (client: ApiClient, locationId: string, body: WorkLocationHeadInput) =>
    client.PUT('/v1/people/work-locations/{work_location_id}/head', { params: { path: { work_location_id: locationId } }, body }),
};
