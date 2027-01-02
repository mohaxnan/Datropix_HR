import type { ApiClient } from '@datropix/api-client';
import type { TicketInput, TicketStatus } from './ticketTypes';

export const TICKETS_PAGE_SIZE = 50;

export interface TicketQuery {
  employee_id?: string;
  status?: TicketStatus;
  q?: string;
  cursor?: string;
  limit?: number;
}

const compact = <T extends object>(query: T): T => Object.fromEntries(Object.entries(query).filter(([, value]) => value !== undefined && value !== '')) as T;

/** Every call about flight ticket requests (PROTOCOL §4: the generated client only). */
export const ticketsApi = {
  /** The latest first. Without an employee: the whole company, for who may read it; for everybody else his own. */
  list: (client: ApiClient, query: TicketQuery) => client.GET('/v1/payroll/tickets', { params: { query: compact({ limit: TICKETS_PAGE_SIZE, ...query }) } }),
  get: (client: ApiClient, id: string) => client.GET('/v1/payroll/tickets/{ticket_id}', { params: { path: { ticket_id: id } } }),
  /** What a request of this employee can be; without one, of the reader himself. */
  form: (client: ApiClient, employeeId?: string) => client.GET('/v1/payroll/tickets/form', { params: { query: compact({ employee_id: employeeId }) } }),
  submit: (client: ApiClient, body: TicketInput) => client.POST('/v1/payroll/tickets', { body }),
  /** Cancels an approved one. One that waits is cancelled in its approval request. */
  withdraw: (client: ApiClient, id: string, reason: string) => client.POST('/v1/payroll/tickets/{ticket_id}/withdrawal', { params: { path: { ticket_id: id } }, body: { reason } }),
};
