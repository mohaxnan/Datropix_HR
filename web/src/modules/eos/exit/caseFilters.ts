import type { Places } from '../list/PlaceFilters';
import type { Settlement } from '../eosTypes';
import type { CaseQuery } from './exitApi';
import { type ExitCase, type ExitInitiator, type ExitReason, paymentOf } from './exitModel';

/** The groups the server counts; those ticked are joined by "or". */
export const CASE_GROUPS = ['LAST_DAY_THIS_WEEK', 'WAITING_TO_START', 'UNDER_WAY', 'COMPLETED', 'CANCELLED'] as const;
export type CaseGroup = (typeof CASE_GROUPS)[number];

/** What the list is narrowed to. Everything besides the groups is joined by "and". */
export interface CaseFilters extends Places {
  q: string;
  groups: readonly CaseGroup[];
  from: string;
  to: string;
  reason: ExitReason | '';
  by: ExitInitiator | '';
  settlement: 'NONE' | NonNullable<ExitCase['settlement_status']> | '';
  source: NonNullable<CaseQuery['source']> | '';
  businessUnit: string;
  payGroup: string;
  /** The server says which: the last day to pay has passed and the dues are not settled. */
  overdue: '' | '1';
}
export const NO_FILTERS: CaseFilters = { q: '', groups: [], from: '', to: '', reason: '', by: '', settlement: '', source: '', businessUnit: '', payGroup: '', overdue: '', entity: '', unit: '', position: '', location: '' };
const PANEL = ['from', 'to', 'reason', 'by', 'settlement', 'source', 'businessUnit', 'payGroup', 'overdue', 'entity', 'unit', 'position', 'location'] as const;
/** How many of the filters behind the button are set. */
export const panelCount = (f: CaseFilters) => PANEL.filter((key) => f[key]).length;
/** The filters behind the button taken off; the search and the ticked groups stay. */
export const withoutPanel = (f: CaseFilters): CaseFilters => ({ ...NO_FILTERS, q: f.q, groups: f.groups });

export type CaseSort = 'LAST_WORKING_DAY' | 'NAME' | 'PROGRESS';
export interface CaseOrder {
  sort: CaseSort;
  descending: boolean;
}
/** The nearest last working day first. */
export const DEFAULT_ORDER: CaseOrder = { sort: 'LAST_WORKING_DAY', descending: false };

/** Another column starts with its first value; the same one turns round. */
export const sortedBy = (now: CaseOrder, sort: CaseSort): CaseOrder => ({ sort, descending: now.sort === sort && !now.descending });

/** What the server is asked for; names are sorted in the language of the page. `groups` stand apart: they narrow the rows and never the counts. */
export function queryOf(f: CaseFilters, order: CaseOrder, language: 'ar' | 'en'): { rest: CaseQuery; group?: string } {
  const query: CaseQuery = {
    q: f.q.trim(),
    last_day_from: f.from,
    last_day_to: f.to,
    legal_reason: f.reason,
    initiated_by: f.by,
    settlement: f.settlement,
    source: f.source || undefined,
    legal_entity_id: f.entity,
    business_unit_id: f.businessUnit,
    pay_group_id: f.payGroup,
    overdue: f.overdue ? true : undefined,
    org_unit_id: f.unit,
    position_id: f.position,
    work_location_id: f.location,
    sort: order.sort !== 'NAME' ? order.sort : language === 'en' ? 'NAME_EN' : 'NAME_AR',
    order: order.descending ? 'DESC' : 'ASC',
  };
  const rest = Object.fromEntries(Object.entries(query).filter(([, value]) => value)) as CaseQuery;
  return f.groups.length > 0 ? { rest, group: f.groups.join(',') } : { rest };
}

/** Settlement id → settlement; null = the reader may not see them, or they could not be read. */
export type Settlements = ReadonlyMap<string, Settlement> | null;
export const settlementOf = (c: ExitCase, all: Settlements) => (c.settlement_id ? all?.get(c.settlement_id) : undefined);
/** Whether the dues are settled; undefined = not known. */
export const paidOf = (c: ExitCase, all: Settlements) => paymentOf(c, settlementOf(c, all));
