import type { ApiClient, Schemas } from '@datropix/api-client';
import type {
  SheetBoardActionInput,
  SheetBoardKind,
  SheetBoardState,
  SheetConfirmInput,
  SheetDecisionInput,
  SheetDifferenceInput,
  SheetDifferenceStatus,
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

export interface DifferenceQuery {
  status?: SheetDifferenceStatus;
  /** Days of this month only. */
  month?: string;
  limit?: number;
  cursor?: string;
}

/** The board's window and filters (T-0256); `from` = `to` for one day. */
export interface BoardQuery {
  from?: string;
  to?: string;
  kind?: SheetBoardKind;
  state?: SheetBoardState;
  org_unit_id?: string;
  /** People whose work location on their record (today) is this one; the counts follow it (T-0254 add-on). */
  work_location_id?: string;
  employee_id?: string;
  q?: string;
  limit?: number;
  cursor?: string;
}

/** The people a file holds (the server prints the filter on it). */
export interface FileQuery {
  org_unit_id?: string;
}

function compact<T extends object>(query: T): T {
  return Object.fromEntries(Object.entries(query).filter(([, value]) => value !== undefined && value !== '')) as T;
}

const path = ({ entity, month }: SheetKey) => ({ legal_entity_id: entity, month });
/** The sheet of a pay group is asked for by its id; without it the server takes the one of the legal entity. */
const of = ({ group }: SheetKey) => (group ? { pay_group_id: group } : {});

/** Every call of the monthly attendance sheet (PROTOCOL §4: the generated client only). */
export const sheetApi = {
  get: (client: ApiClient, key: SheetKey) =>
    client.GET('/v1/time/sheets/{legal_entity_id}/{month}', { params: { path: path(key), query: of(key) } }),
  employees: (client: ApiClient, key: SheetKey, query: EmployeeQuery = {}) =>
    client.GET('/v1/time/sheets/{legal_entity_id}/{month}/employees', {
      params: { path: path(key), query: { ...of(key), ...compact({ limit: SHEET_PAGE_SIZE, ...query }) } },
    }),
  items: (client: ApiClient, key: SheetKey, query: ItemQuery = {}) =>
    client.GET('/v1/time/sheets/{legal_entity_id}/{month}/items', {
      params: { path: path(key), query: { ...of(key), ...compact({ limit: SHEET_PAGE_SIZE, ...query }) } },
    }),
  decide: (client: ApiClient, key: SheetKey, decisions: SheetDecisionInput[]) =>
    client.POST('/v1/time/sheets/{legal_entity_id}/{month}/decisions', { params: { path: path(key), query: of(key) }, body: { decisions } }),
  undo: (client: ApiClient, key: SheetKey, decisionId: string) =>
    client.DELETE('/v1/time/sheets/{legal_entity_id}/{month}/decisions/{decision_id}', {
      params: { path: { ...path(key), decision_id: decisionId }, query: of(key) },
    }),
  exclude: (client: ApiClient, key: SheetKey, employeeId: string, reason: string) =>
    client.PUT('/v1/time/sheets/{legal_entity_id}/{month}/exclusions/{employee_id}', {
      params: { path: { ...path(key), employee_id: employeeId }, query: of(key) },
      body: { reason },
    }),
  include: (client: ApiClient, key: SheetKey, employeeId: string) =>
    client.DELETE('/v1/time/sheets/{legal_entity_id}/{month}/exclusions/{employee_id}', {
      params: { path: { ...path(key), employee_id: employeeId }, query: of(key) },
    }),
  giveOpinion: (client: ApiClient, key: SheetKey, body: SheetOpinionInput) =>
    client.POST('/v1/time/sheets/{legal_entity_id}/{month}/opinions', { params: { path: path(key), query: of(key) }, body }),
  teamReviewed: (client: ApiClient, key: SheetKey) =>
    client.POST('/v1/time/sheets/{legal_entity_id}/{month}/team-review', { params: { path: path(key), query: of(key) } }),
  /** The sheets of a month within the caller's reach: how anyone finds his sheet without company settings. */
  list: (client: ApiClient, month: string) => client.GET('/v1/time/sheets', { params: { query: { month } } }),
  confirm: (client: ApiClient, key: SheetKey, body: SheetConfirmInput) =>
    client.POST('/v1/time/sheets/{legal_entity_id}/{month}/confirm', { params: { path: path(key), query: of(key) }, body }),
  reopen: (client: ApiClient, key: SheetKey, reason: string) =>
    client.POST('/v1/time/sheets/{legal_entity_id}/{month}/reopen', { params: { path: path(key), query: of(key) }, body: { reason } }),
  history: (client: ApiClient, key: SheetKey) =>
    client.GET('/v1/time/sheets/{legal_entity_id}/{month}/history', { params: { path: path(key), query: of(key) } }),
  pdf: (client: ApiClient, key: SheetKey, query: FileQuery) =>
    client.GET('/v1/time/sheets/{legal_entity_id}/{month}/pdf', { params: { path: path(key), query: { ...of(key), ...compact(query) } }, parseAs: 'blob' }),
  xlsx: (client: ApiClient, key: SheetKey, query: FileQuery) =>
    client.GET('/v1/time/sheets/{legal_entity_id}/{month}/xlsx', { params: { path: path(key), query: { ...of(key), ...compact(query) } }, parseAs: 'blob' }),
  differences: (client: ApiClient, entity: string, query: DifferenceQuery = {}) =>
    client.GET('/v1/time/sheet-differences', {
      params: { query: { legal_entity_id: entity, ...compact({ limit: SHEET_PAGE_SIZE, ...query }) } },
    }),
  /** One of them in any status; 404 when unknown or out of reach. */
  difference: (client: ApiClient, id: string) =>
    client.GET('/v1/time/sheet-differences/{difference_id}', { params: { path: { difference_id: id } } }),
  decideDifference: (client: ApiClient, id: string, body: SheetDifferenceInput) =>
    client.POST('/v1/time/sheet-differences/{difference_id}/decide', { params: { path: { difference_id: id } }, body }),
  /** An ADDED difference to another salary, or settled outside payroll (T-0231 slice 2); `expected_month` = the `added_to_month` shown. */
  moveDifference: (client: ApiClient, id: string, body: Schemas['SheetDifferenceMoveInput']) =>
    client.POST('/v1/time/sheet-differences/{difference_id}/move', { params: { path: { difference_id: id } }, body }),
  /** The daily issues board (T-0256): the issues of a day or a range, the counts per kind and state. */
  board: (client: ApiClient, key: SheetKey, query: BoardQuery = {}) =>
    client.GET('/v1/time/sheets/{legal_entity_id}/{month}/board', {
      params: { path: path(key), query: { ...of(key), ...compact({ limit: SHEET_PAGE_SIZE, ...query }) } },
    }),
  /** APPLY / WAIVE / UNDO on 1–200 issues: always 200 with a result per issue (409 on a confirmed sheet). */
  boardAct: (client: ApiClient, key: SheetKey, body: SheetBoardActionInput) =>
    client.POST('/v1/time/sheets/{legal_entity_id}/{month}/board/actions', { params: { path: path(key), query: of(key) }, body }),
  readyDays: (client: ApiClient, key: SheetKey) =>
    client.GET('/v1/time/sheets/{legal_entity_id}/{month}/ready-days', { params: { path: path(key), query: of(key) } }),
  /** Marks the days of the range that hold no open row; the others come back in `skipped`. */
  markReady: (client: ApiClient, key: SheetKey, from: string, to: string) =>
    client.POST('/v1/time/sheets/{legal_entity_id}/{month}/ready-days', { params: { path: path(key), query: of(key) }, body: { from, to } }),
  clearReady: (client: ApiClient, key: SheetKey, from: string, to: string) =>
    client.DELETE('/v1/time/sheets/{legal_entity_id}/{month}/ready-days', { params: { path: path(key), query: { ...of(key), from, to } } }),
  /** The caller's own month: the person comes from the session. */
  myMonth: (client: ApiClient, month: string) => client.GET('/v1/me/attendance-months/{month}', { params: { path: { month } } }),
};
