import { isCivilDate } from '@datropix/date-utils';
import type { Ticket, TicketForm, TicketInput, TicketStatus } from './ticketTypes';

/**
 * Pure rules of a ticket request (T-0297): the refusals of the server and where each belongs, and what the request itself says. The
 * amount is never worked out here: it is the server's answer alone.
 */

export const TICKET_STATUSES: readonly TicketStatus[] = ['PENDING', 'APPROVED', 'REJECTED', 'CANCELLED', 'WITHDRAWN'];
/** Contract: the reason of a cancellation. */
export const TEXT = { min: 3, max: 300 } as const;

/** Counted like the server: trimmed, in characters. */
export const fits = (text: string) => {
  const length = [...text.trim()].length;
  return length >= TEXT.min && length <= TEXT.max;
};

/** Why nothing can be asked for now: keys under `form`. A missing cost is none of them, such a request is sent and waits. */
export type Blocked = 'stopped' | 'already' | 'NO_TICKET_POLICY' | 'TICKET_BY_CONTRACT_OPEN';
export function blockedBy(form: TicketForm): Blocked | null {
  if (form.stopped) return 'stopped';
  if (form.already_requested) return 'already';
  return form.problem === 'NO_TICKET_POLICY' || form.problem === 'TICKET_BY_CONTRACT_OPEN' ? form.problem : null;
}

export type TicketField = 'employee_id' | 'year' | 'family_members';
/** Keys of the tickets strings. */
export type TicketErrors = Partial<Record<TicketField, string>>;

/** Every refusal of a new request with a sentence under `refused`. */
const REFUSED = ['NOT_LINKED', 'NOT_THIS_YEAR', 'OUT_OF_RANGE', 'TICKETS_STOPPED', 'NOT_EMPLOYED', 'NO_TICKET_POLICY', 'TICKET_BY_CONTRACT_OPEN', 'TOO_MANY_FAMILY_MEMBERS', 'ONE_A_YEAR'] as const;
const FIELDS: readonly string[] = ['employee_id', 'year', 'family_members'] satisfies TicketField[];

/** A refused request: the errors on its fields; empty when the server said something this page has no words for. */
export function readRefusal(details: ReadonlyArray<{ field: string; code: string }>): TicketErrors {
  const known = details.filter(({ field, code }) => FIELDS.includes(field) && REFUSED.some((one) => one === code));
  return Object.fromEntries(known.map(({ field, code }) => [field, `refused.${code}`]));
}

/**
 * The request that was sent, when its answer was lost. One that stood there before would have closed the form, and another for the year
 * is not accepted, so one with the same number of people, sent by the same user, is this one. It may be approved at once.
 */
export const isSame = (ticket: Ticket, sent: TicketInput, me: string | null) =>
  (ticket.status === 'PENDING' || ticket.status === 'APPROVED') && ticket.year === sent.year && ticket.family_members === sent.family_members && (me === null || ticket.requested_by_membership_id === me);

/** What the request itself says: who decides reads it also where he may not read the record. */
export interface TicketFacts {
  year: number | null;
  tickets: number | null;
  family_members: number | null;
  hire_date: string | null;
  /** Null: the request does not say. */
  paid: boolean | null;
}
const whole = (value: unknown): number | null => (typeof value === 'number' && Number.isSafeInteger(value) && value >= 0 ? value : null);
export function readTicketFacts(facts: unknown): TicketFacts {
  const all = facts && typeof facts === 'object' ? (facts as Record<string, unknown>) : {};
  return {
    year: whole(all.ticket_year),
    tickets: whole(all.ticket_count),
    family_members: whole(all.family_members),
    hire_date: typeof all.hire_date === 'string' && isCivilDate(all.hire_date) ? all.hire_date : null,
    paid: readYes(all.ticket_paid_this_year),
  };
}
/** A yes or no in the facts of a request: as itself or as a code. */
export const readYes = (value: unknown): boolean | null => (value === true || value === 'YES' ? true : value === false || value === 'NO' ? false : null);

/** Why an approved one is not cancelled now: keys under `withdraw.refused`. */
export const WITHDRAW_REFUSED = ['OWN_RECORD', 'NOT_APPROVED', 'IN_PAYROLL', 'BANK_FILE_EXPORTED', 'IN_SETTLEMENT'] as const;
export type WithdrawRefusal = (typeof WITHDRAW_REFUSED)[number];
