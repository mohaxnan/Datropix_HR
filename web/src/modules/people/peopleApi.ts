import type { ApiClient } from '@datropix/api-client';
import type { ClientResult } from '@/lib/apiResult';
import type {
  Employee,
  EmployeeInput,
  EmployeeListQuery,
  EmployeeSummary,
  EmploymentContract,
  EmploymentEvent,
  ExpiringDocument,
  IdentityDocument,
  ListOf,
  OrgUnit,
  Position,
} from './peopleTypes';

/**
 * Every people call goes through here (PROTOCOL §4: the generated client, never a hand-written fetch).
 * DRAFT: the people paths are not in the generated `paths` yet, so the client is used untyped. When
 * the T-0117 contract is generated, delete `Untyped` and call `client.GET('/v1/people/...')` directly.
 */
type Init = { params?: { path?: Record<string, string>; query?: Record<string, unknown> }; body?: unknown };
type Untyped = {
  GET: (path: string, init?: Init) => Promise<ClientResult<unknown>>;
  POST: (path: string, init?: Init) => Promise<ClientResult<unknown>>;
  PUT: (path: string, init?: Init) => Promise<ClientResult<unknown>>;
};

function untyped(client: ApiClient): Untyped {
  return client as unknown as Untyped;
}

function as<T>(promise: Promise<ClientResult<unknown>>): Promise<ClientResult<T>> {
  return promise as Promise<ClientResult<T>>;
}

/** Drops empty filters so the URL only carries what the user chose. */
function compact(query: Record<string, unknown>): Record<string, unknown> {
  return Object.fromEntries(Object.entries(query).filter(([, value]) => value !== undefined && value !== ''));
}

export const PEOPLE_PAGE_SIZE = 25;

export const peopleApi = {
  listEmployees: (client: ApiClient, query: EmployeeListQuery) =>
    as<ListOf<EmployeeSummary>>(untyped(client).GET('/v1/people/employees', { params: { query: compact({ ...query }) } })),
  getEmployee: (client: ApiClient, id: string) =>
    as<Employee>(untyped(client).GET('/v1/people/employees/{employee_id}', { params: { path: { employee_id: id } } })),
  createEmployee: (client: ApiClient, body: EmployeeInput) =>
    as<Employee>(untyped(client).POST('/v1/people/employees', { body })),
  updateEmployee: (client: ApiClient, id: string, body: EmployeeInput) =>
    as<Employee>(untyped(client).PUT('/v1/people/employees/{employee_id}', { params: { path: { employee_id: id } }, body })),
  listDocuments: (client: ApiClient, id: string) =>
    as<{ items: IdentityDocument[] }>(
      untyped(client).GET('/v1/people/employees/{employee_id}/documents', { params: { path: { employee_id: id } } }),
    ),
  listContracts: (client: ApiClient, id: string) =>
    as<{ items: EmploymentContract[] }>(
      untyped(client).GET('/v1/people/employees/{employee_id}/contracts', { params: { path: { employee_id: id } } }),
    ),
  listEvents: (client: ApiClient, id: string) =>
    as<{ items: EmploymentEvent[] }>(
      untyped(client).GET('/v1/people/employees/{employee_id}/events', { params: { path: { employee_id: id } } }),
    ),
  listOrgUnits: (client: ApiClient) => as<{ items: OrgUnit[] }>(untyped(client).GET('/v1/people/org-units')),
  listPositions: (client: ApiClient, query: { limit?: number; cursor?: string }) =>
    as<ListOf<Position>>(untyped(client).GET('/v1/people/positions', { params: { query: compact(query) } })),
  listExpiringDocuments: (client: ApiClient, withinDays: number) =>
    as<{ items: ExpiringDocument[] }>(
      untyped(client).GET('/v1/people/documents/expiring', { params: { query: { within_days: withinDays } } }),
    ),
};
