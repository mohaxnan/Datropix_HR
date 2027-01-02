import type { Schemas, operations } from '@datropix/api-client';

// The list of the attendance sheets of settlements (T-0326). What is in it and who sees what is the server's.

export type SheetItem = Schemas['SettlementSheetItem'];
export type SheetsQuery = NonNullable<operations['listEosSettlementSheets']['parameters']['query']>;

/** A settlement nobody asked a sheet for has none. */
export const SHEETS_STATES = ['PENDING', 'CONFIRMED', 'DISMISSED'] as const;
export const SHEET_KINDS = ['FINAL', 'LEAVE'] as const satisfies ReadonlyArray<Schemas['SettlementSheetKind']>;

export interface SheetFilters {
  q: string;
  state: '' | (typeof SHEETS_STATES)[number];
  kind: '' | (typeof SHEET_KINDS)[number];
  from: string;
  to: string;
  payGroup: string;
  entity: string;
}
export const NO_SHEET_FILTERS: SheetFilters = { q: '', state: '', kind: '', from: '', to: '', payGroup: '', entity: '' };
const PANEL = ['kind', 'from', 'to', 'payGroup', 'entity'] as const;
/** How many of the filters behind the button are set. */
export const sheetPanelCount = (f: SheetFilters) => PANEL.filter((key) => f[key]).length;
/** Those taken off; the search and the state stay. */
export const withoutSheetPanel = (f: SheetFilters): SheetFilters => ({ ...NO_SHEET_FILTERS, q: f.q, state: f.state });

export function sheetsQuery(f: SheetFilters): SheetsQuery {
  const query = { q: f.q.trim(), state: f.state, kind: f.kind, last_day_from: f.from, last_day_to: f.to, pay_group_id: f.payGroup, legal_entity_id: f.entity };
  return Object.fromEntries(Object.entries(query).filter(([, value]) => value !== '')) as SheetsQuery;
}
