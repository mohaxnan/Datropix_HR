import type { ApiClient } from '@datropix/api-client';
import type { TripAmountInput, TripInput, TripStatus } from './tripTypes';

export const TRIPS_PAGE_SIZE = 50;

export interface TripQuery {
  employee_id?: string;
  status?: TripStatus;
  q?: string;
  /** Only approved ones nobody has an amount for yet. */
  needs_amount?: true;
  cursor?: string;
  limit?: number;
}

const compact = <T extends object>(query: T): T => Object.fromEntries(Object.entries(query).filter(([, value]) => value !== undefined && value !== '')) as T;

/** Every call about business trips (PROTOCOL §4: the generated client only). */
export const tripsApi = {
  /** The newest first day first. Without an employee: the whole company, for who may read it; for everybody else his own. */
  list: (client: ApiClient, query: TripQuery) => client.GET('/v1/payroll/trips', { params: { query: compact({ limit: TRIPS_PAGE_SIZE, ...query }) } }),
  get: (client: ApiClient, id: string) => client.GET('/v1/payroll/trips/{trip_id}', { params: { path: { trip_id: id } } }),
  /** What a trip of this employee can be; without one, of the reader himself. */
  form: (client: ApiClient, employeeId?: string) => client.GET('/v1/payroll/trips/form', { params: { query: compact({ employee_id: employeeId }) } }),
  submit: (client: ApiClient, body: TripInput) => client.POST('/v1/payroll/trips', { body }),
  /** What HR says about the amount; it replaces what was said before. The same again changes nothing. */
  setAmount: (client: ApiClient, id: string, body: TripAmountInput) => client.PUT('/v1/payroll/trips/{trip_id}/amount', { params: { path: { trip_id: id } }, body }),
  /** Cancels an approved one. One that waits is cancelled in its approval request. */
  withdraw: (client: ApiClient, id: string, reason: string) => client.POST('/v1/payroll/trips/{trip_id}/withdrawal', { params: { path: { trip_id: id } }, body: { reason } }),
};
