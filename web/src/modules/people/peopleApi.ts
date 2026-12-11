import type { ApiClient } from '@datropix/api-client';
import type { DeactivateInput, EmployeeInput, EmployeeListQuery } from './peopleTypes';

/** Drops empty filters so the URL only carries what the user chose. */
function compact<T extends object>(query: T): T {
  return Object.fromEntries(Object.entries(query).filter(([, value]) => value !== undefined && value !== '')) as T;
}

export const PEOPLE_PAGE_SIZE = 25;

/** Every people call (PROTOCOL §4: the generated client only). */
export const peopleApi = {
  listEmployees: (client: ApiClient, query: EmployeeListQuery) =>
    client.GET('/v1/people/employees', { params: { query: compact(query) } }),
  getEmployee: (client: ApiClient, id: string) =>
    client.GET('/v1/people/employees/{employee_id}', { params: { path: { employee_id: id } } }),
  createEmployee: (client: ApiClient, body: EmployeeInput) => client.POST('/v1/people/employees', { body }),
  updateEmployee: (client: ApiClient, id: string, body: EmployeeInput) =>
    client.PUT('/v1/people/employees/{employee_id}', { params: { path: { employee_id: id } }, body }),
  deactivateEmployee: (client: ApiClient, id: string, body: DeactivateInput) =>
    client.POST('/v1/people/employees/{employee_id}/deactivate', { params: { path: { employee_id: id } }, body }),
  listDocuments: (client: ApiClient, id: string) =>
    client.GET('/v1/people/employees/{employee_id}/documents', { params: { path: { employee_id: id } } }),
  listContracts: (client: ApiClient, id: string) =>
    client.GET('/v1/people/employees/{employee_id}/contracts', { params: { path: { employee_id: id } } }),
  listEvents: (client: ApiClient, id: string) =>
    client.GET('/v1/people/employees/{employee_id}/events', { params: { path: { employee_id: id } } }),
  listOrgUnits: (client: ApiClient) => client.GET('/v1/people/org-units'),
  listPositions: (client: ApiClient) => client.GET('/v1/people/positions'),
  listExpiringDocuments: (client: ApiClient, query: { within_days: number; limit?: number; cursor?: string }) =>
    client.GET('/v1/people/documents/expiring', { params: { query: compact(query) } }),
};
