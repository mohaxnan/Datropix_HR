import type { Schemas } from '@datropix/api-client';

/** The flight tickets of a year (T-0297), from the contract. */
export type Ticket = Schemas['PayrollTicket'];
export type TicketPage = Schemas['PayrollTicketPage'];
export type TicketForm = Schemas['PayrollTicketForm'];
export type TicketInput = Schemas['PayrollTicketInput'];
export type TicketStatus = Ticket['status'];
export type TicketProblem = Schemas['PayrollTicketProblem'];
export type TicketTerms = Schemas['PayrollTicketTerms'];

/** The built-in request type of the tickets of a year. */
export const TICKET_TYPE_CODE = 'flight_ticket';
