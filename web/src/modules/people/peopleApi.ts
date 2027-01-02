import type { ApiClient, Schemas } from '@datropix/api-client';
import type {
  ContractInput,
  DeactivateInput,
  EmployeeInput,
  IdentityDocumentInput,
  OrgUnitHeadInput,
  OrgUnitInput,
  PositionInput,
} from './peopleTypes';
import type { EmployeeListQuery } from './listModel';
import type { EmployeeViewInput } from './list/viewModel';

/** Drops empty filters so the URL only carries what the user chose. */
function compact<T extends object>(query: T): T {
  return Object.fromEntries(Object.entries(query).filter(([, value]) => value !== undefined && value !== '')) as T;
}

export const PEOPLE_PAGE_SIZE = 25;

/** What came of telling one person of a salary change. */
export type PayChangeTold = Schemas['PayChangeTold'];

export type FileUpdateExportQuery = Omit<EmployeeListQuery, 'limit' | 'cursor' | 'columns' | 'sort' | 'descending' | 'custom_columns'> & {
  columns: string;
  lacking_only: boolean;
};

/** The contract types binary content as `string`; the browser sends the bytes themselves. */
const excelBody = (content: ArrayBuffer) => ({
  headers: { 'Content-Type': 'application/octet-stream' },
  body: content as unknown as string,
  bodySerializer: (body: unknown) => body as BodyInit,
});

/** Every people call (PROTOCOL §4: the generated client only). */
export const peopleApi = {
  listEmployees: (client: ApiClient, query: EmployeeListQuery) =>
    client.GET('/v1/people/employees', { params: { query: compact(query) } }),
  /** How many people each quick card finds among those the other filters find (T-0239). */
  countEmployees: (client: ApiClient, query: Omit<EmployeeListQuery, 'limit' | 'cursor' | 'columns' | 'sort' | 'descending'>) =>
    client.GET('/v1/people/employees/counts', { params: { query: compact(query) } }),
  /** The same people as `listEmployees` finds, in its order, as a workbook; `columns` = codes in the order of the file. */
  downloadEmployees: (client: ApiClient, filters: Omit<EmployeeListQuery, 'limit' | 'cursor' | 'columns'>, columns: string) =>
    client.GET('/v1/people/employees/xlsx', { params: { query: compact({ ...filters, columns }) }, parseAs: 'blob' }),
  /** Many files from one Excel file (T-0151): the file to fill in, then the same bytes to check, save and get the rejected rows. */
  exportFileUpdate: (client: ApiClient, query: FileUpdateExportQuery) =>
    client.GET('/v1/people/employees/file-update/export', { params: { query }, parseAs: 'blob' }),
  checkFileUpdate: (client: ApiClient, content: ArrayBuffer) => client.POST('/v1/people/employees/file-update/check', excelBody(content)),
  commitFileUpdate: (client: ApiClient, content: ArrayBuffer) => client.POST('/v1/people/employees/file-update/commit', excelBody(content)),
  rejectedFileUpdateRows: (client: ApiClient, content: ArrayBuffer) =>
    client.POST('/v1/people/employees/file-update/rejected', { parseAs: 'blob', ...excelBody(content) }),
  /** Saved views of the list (T-0239): the reader's own, then those shared with the company. */
  listEmployeeViews: (client: ApiClient) => client.GET('/v1/people/employee-views'),
  createEmployeeView: (client: ApiClient, body: EmployeeViewInput) => client.POST('/v1/people/employee-views', { body }),
  /** `expectedVersion`: the view's `version` the person saw; another one now = 409 STALE_VERSION. */
  updateEmployeeView: (client: ApiClient, id: string, body: EmployeeViewInput, expectedVersion: number) =>
    client.PUT('/v1/people/employee-views/{view_id}', { params: { path: { view_id: id }, query: { expected_version: expectedVersion } }, body }),
  /** 204 has no body: `data` is `true` when the status says it went. */
  deleteEmployeeView: async (client: ApiClient, id: string, expectedVersion: number) => {
    const result = await client.DELETE('/v1/people/employee-views/{view_id}', { params: { path: { view_id: id }, query: { expected_version: expectedVersion } } });
    return { ...result, data: result.response.ok ? true : undefined };
  },
  /** The first page of the file in one call (T-0210). */
  getOverview: (client: ApiClient, id: string) =>
    client.GET('/v1/people/employees/{employee_id}/overview', { params: { path: { employee_id: id } } }),
  /** The caller's own reporting line (T-0140): names + codes only; for managers without `people.employee.read`. */
  listMyTeam: (client: ApiClient) => client.GET('/v1/people/team'),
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
  /** Tells chosen people of a salary change: `eventId` = its line in the history (T-0280 S7). */
  tellPayChange: (client: ApiClient, employeeId: string, eventId: string, employeeIds: readonly string[]) =>
    client.POST('/v1/people/employees/{employee_id}/events/{event_id}/notify', { params: { path: { employee_id: employeeId, event_id: eventId } }, body: { employee_ids: [...employeeIds] } }),
  listEvents: (client: ApiClient, id: string) =>
    client.GET('/v1/people/employees/{employee_id}/events', { params: { path: { employee_id: id } } }),
  createDocument: (client: ApiClient, id: string, body: IdentityDocumentInput) =>
    client.POST('/v1/people/employees/{employee_id}/documents', { params: { path: { employee_id: id } }, body }),
  updateDocument: (client: ApiClient, id: string, documentId: string, body: IdentityDocumentInput) =>
    client.PUT('/v1/people/employees/{employee_id}/documents/{document_id}', {
      params: { path: { employee_id: id, document_id: documentId } },
      body,
    }),
  deleteDocument: (client: ApiClient, id: string, documentId: string) =>
    client.DELETE('/v1/people/employees/{employee_id}/documents/{document_id}', {
      params: { path: { employee_id: id, document_id: documentId } },
    }),
  createContract: (client: ApiClient, id: string, body: ContractInput) =>
    client.POST('/v1/people/employees/{employee_id}/contracts', { params: { path: { employee_id: id } }, body }),
  updateContract: (client: ApiClient, id: string, contractId: string, body: ContractInput) =>
    client.PUT('/v1/people/employees/{employee_id}/contracts/{contract_id}', {
      params: { path: { employee_id: id, contract_id: contractId } },
      body,
    }),
  listOrgUnits: (client: ApiClient) => client.GET('/v1/people/org-units'),
  createOrgUnit: (client: ApiClient, body: OrgUnitInput) => client.POST('/v1/people/org-units', { body }),
  updateOrgUnit: (client: ApiClient, id: string, body: OrgUnitInput) =>
    client.PUT('/v1/people/org-units/{org_unit_id}', { params: { path: { org_unit_id: id } }, body }),
  /** The units whose own head cannot approve, and the unit above that covers each (T-0171). */
  listOrgUnitsWithoutHead: (client: ApiClient) => client.GET('/v1/people/org-units/without-head'),
  setOrgUnitHead: (client: ApiClient, id: string, body: OrgUnitHeadInput) =>
    client.PUT('/v1/people/org-units/{org_unit_id}/head', { params: { path: { org_unit_id: id } }, body }),
  listPositions: (client: ApiClient) => client.GET('/v1/people/positions'),
  createPosition: (client: ApiClient, body: PositionInput) => client.POST('/v1/people/positions', { body }),
  updatePosition: (client: ApiClient, id: string, body: PositionInput) =>
    client.PUT('/v1/people/positions/{position_id}', { params: { path: { position_id: id } }, body }),
  listExpiringDocuments: (client: ApiClient, query: { within_days: number; limit?: number; cursor?: string }) =>
    client.GET('/v1/people/documents/expiring', { params: { query: compact(query) } }),
};
