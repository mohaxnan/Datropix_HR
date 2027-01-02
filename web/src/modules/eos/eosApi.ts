import type { ApiClient } from '@datropix/api-client';
import type { RecalculateInput, SettlementCustodyInput, SettlementExitLinesInput, SettlementInput, SettlementPaymentInput, SettlementPaymentReversalInput, SettlementStatus } from './eosTypes';

const one = (id: string) => ({ path: { settlement_id: id } });

export const EOS_PAGE_SIZE = 50;

function compact<T extends object>(query: T): T {
  return Object.fromEntries(Object.entries(query).filter(([, value]) => value !== undefined && value !== '')) as T;
}

/** Every end-of-service call (PROTOCOL §4: the generated client only). */
export const eosApi = {
  list: (client: ApiClient, query: { status?: SettlementStatus; employee_id?: string; cursor?: string; limit?: number } = {}) =>
    client.GET('/v1/eos/settlements', { params: { query: compact({ limit: EOS_PAGE_SIZE, ...query }) } }),
  /** Calculates and saves a DRAFT (the calculator's "Calculate"). 409 OPEN_SETTLEMENT: one open per employee. */
  create: (client: ApiClient, body: SettlementInput) => client.POST('/v1/eos/settlements', { body }),
  get: (client: ApiClient, id: string) => client.GET('/v1/eos/settlements/{settlement_id}', { params: one(id) }),
  /** Recalculates a DRAFT with today's data, optionally with new terms. */
  recalculate: (client: ApiClient, id: string, body: RecalculateInput = {}) =>
    client.POST('/v1/eos/settlements/{settlement_id}/recalculate', { params: one(id), body }),
  /**
   * How HR resolves the un-returned custody of a DRAFT (T-0125): a charge per item (deducted from the
   * settlement) and one waiver reason for the rest. Replaces the previous resolution; recalculates.
   */
  resolveCustody: (client: ApiClient, id: string, body: SettlementCustodyInput) =>
    client.PUT('/v1/eos/settlements/{settlement_id}/custody', { params: one(id), body }),
  /**
   * What HR says about the exit lines of a DRAFT (T-0152 S2): deduct the worker's notice debt, both amounts are due,
   * the compensation the contract fixes. Replaces what was said before; recalculates.
   */
  resolveExitLines: (client: ApiClient, id: string, body: SettlementExitLinesInput) =>
    client.PUT('/v1/eos/settlements/{settlement_id}/exit-lines', { params: one(id), body }),
  /**
   * DRAFT → PENDING_APPROVAL (recalculated in the same step; a person confirms it in the approvals
   * inbox). 409 `custody: CUSTODY_OUTSTANDING` while an item is neither charged nor waived.
   */
  submit: (client: ApiClient, id: string) => client.POST('/v1/eos/settlements/{settlement_id}/submit', { params: one(id) }),
  /** DRAFT → CANCELLED. */
  cancel: (client: ApiClient, id: string) => client.POST('/v1/eos/settlements/{settlement_id}/cancel', { params: one(id) }),
  /** Records that the net amount was paid outside the system. The same key with the same content is stored once. */
  recordPayment: (client: ApiClient, id: string, body: SettlementPaymentInput) =>
    client.POST('/v1/eos/settlements/{settlement_id}/payment', { params: one(id), body }),
  /** Takes back a payment record that was wrong; no money moves. */
  reversePayment: (client: ApiClient, id: string, body: SettlementPaymentReversalInput) =>
    client.POST('/v1/eos/settlements/{settlement_id}/payment/reversal', { params: one(id), body }),
  /** The data of the printable settlement (employee, employer, draft flag). */
  document: (client: ApiClient, id: string) =>
    client.GET('/v1/eos/settlements/{settlement_id}/document', { params: one(id) }),
};
