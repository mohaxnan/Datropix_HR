import type { ApiClient } from '@datropix/api-client';
import type {
  SheetDecisionInput,
  SheetEmployeeState,
  SheetItemGroup,
  SheetItemState,
  SheetItemType,
  SheetKey,
  SheetOpinionCode,
  SheetOpinionInput,
} from './sheetTypes';

export const SHEET_PAGE_SIZE = 50;
/** The server takes at most this many rows a page and decisions a call. */
export const SHEET_MAX = 200;

export interface ItemQuery {
  group?: SheetItemGroup;
  type?: SheetItemType;
  state?: SheetItemState;
  org_unit_id?: string;
  employee_id?: string;
  opinion?: SheetOpinionCode;
  q?: string;
  sort?: 'DATE' | 'EMPLOYEE';
  limit?: number;
  cursor?: string;
}

export interface EmployeeQuery {
  org_unit_id?: string;
  state?: SheetEmployeeState;
  q?: string;
  limit?: number;
  cursor?: string;
}

function compact<T extends object>(query: T): T {
  return Object.fromEntries(Object.entries(query).filter(([, value]) => value !== undefined && value !== '')) as T;
}

const path = ({ entity, month }: SheetKey) => ({ legal_entity_id: entity, month });

/** Every call of the monthly attendance sheet (PROTOCOL §4: the generated client only). */
export const sheetApi = {
  get: (client: ApiClient, key: SheetKey) =>
    client.GET('/v1/time/sheets/{legal_entity_id}/{month}', { params: { path: path(key) } }),
  employees: (client: ApiClient, key: SheetKey, query: EmployeeQuery = {}) =>
    client.GET('/v1/time/sheets/{legal_entity_id}/{month}/employees', {
      params: { path: path(key), query: compact({ limit: SHEET_PAGE_SIZE, ...query }) },
    }),
  items: (client: ApiClient, key: SheetKey, query: ItemQuery = {}) =>
    client.GET('/v1/time/sheets/{legal_entity_id}/{month}/items', {
      params: { path: path(key), query: compact({ limit: SHEET_PAGE_SIZE, ...query }) },
    }),
  decide: (client: ApiClient, key: SheetKey, decisions: SheetDecisionInput[]) =>
    client.POST('/v1/time/sheets/{legal_entity_id}/{month}/decisions', { params: { path: path(key) }, body: { decisions } }),
  undo: (client: ApiClient, key: SheetKey, decisionId: string) =>
    client.DELETE('/v1/time/sheets/{legal_entity_id}/{month}/decisions/{decision_id}', {
      params: { path: { ...path(key), decision_id: decisionId } },
    }),
  exclude: (client: ApiClient, key: SheetKey, employeeId: string, reason: string) =>
    client.PUT('/v1/time/sheets/{legal_entity_id}/{month}/exclusions/{employee_id}', {
      params: { path: { ...path(key), employee_id: employeeId } },
      body: { reason },
    }),
  include: (client: ApiClient, key: SheetKey, employeeId: string) =>
    client.DELETE('/v1/time/sheets/{legal_entity_id}/{month}/exclusions/{employee_id}', {
      params: { path: { ...path(key), employee_id: employeeId } },
    }),
  giveOpinion: (client: ApiClient, key: SheetKey, body: SheetOpinionInput) =>
    client.POST('/v1/time/sheets/{legal_entity_id}/{month}/opinions', { params: { path: path(key) }, body }),
  teamReviewed: (client: ApiClient, key: SheetKey) =>
    client.POST('/v1/time/sheets/{legal_entity_id}/{month}/team-review', { params: { path: path(key) } }),
};
