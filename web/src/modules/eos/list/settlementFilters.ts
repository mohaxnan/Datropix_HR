import type { operations } from '@datropix/api-client';
import type { SheetState } from '../attendance/attendanceModel';
import type { SettlementStatus } from '../eosTypes';

export type ListQuery = NonNullable<operations['listEosSettlements']['parameters']['query']>;
export type SettlementSort = NonNullable<ListQuery['sort']>;
export interface SettlementOrder {
  sort: SettlementSort;
  descending: boolean;
}
/** The newest first, as the server answers by itself. */
export const DEFAULT_ORDER: SettlementOrder = { sort: 'CREATED', descending: true };

/** The same column again turns it round. Another one starts with the newest day or the largest amount; employees start at the first number. */
export const nextOrder = (now: SettlementOrder, sort: SettlementSort): SettlementOrder =>
  now.sort === sort ? { sort, descending: !now.descending } : { sort, descending: sort !== 'EMPLOYEE' };

export const PAYMENTS = ['PAID', 'NOT_PAID', 'OVERDUE'] as const;
export interface SettlementFilters {
  q: string;
  status: SettlementStatus | '';
  payment: '' | (typeof PAYMENTS)[number];
  attendance: '' | SheetState;
  from: string;
  to: string;
  entity: string;
  unit: string;
  position: string;
  location: string;
  nationality: string;
}
export const NO_FILTERS: SettlementFilters = { q: '', status: '', payment: '', attendance: '', from: '', to: '', entity: '', unit: '', position: '', location: '', nationality: '' };
const PANEL = ['payment', 'attendance', 'from', 'to', 'entity', 'unit', 'position', 'location', 'nationality'] as const;
/** How many of the filters behind the button are set. */
export const panelCount = (f: SettlementFilters) => PANEL.filter((key) => f[key]).length;
/** Those taken off; the search and the state stay. */
export const withoutPanel = (f: SettlementFilters): SettlementFilters => ({ ...NO_FILTERS, q: f.q, status: f.status });

/** What the list and the file ask the server for. */
export function queryOf(f: SettlementFilters, order: SettlementOrder): ListQuery {
  const query: ListQuery = {
    q: f.q.trim(),
    status: f.status,
    attendance_sheet: f.attendance,
    last_day_from: f.from,
    last_day_to: f.to,
    legal_entity_id: f.entity,
    org_unit_id: f.unit,
    position_id: f.position,
    work_location_id: f.location,
    nationality: f.nationality,
    ...(f.payment === 'OVERDUE' ? { overdue: true } : f.payment ? { paid: f.payment === 'PAID' } : {}),
    ...(order.sort === DEFAULT_ORDER.sort && order.descending === DEFAULT_ORDER.descending ? {} : { sort: order.sort, order: order.descending ? 'DESC' : 'ASC' }),
  };
  return Object.fromEntries(Object.entries(query).filter(([, value]) => value !== '')) as ListQuery;
}
