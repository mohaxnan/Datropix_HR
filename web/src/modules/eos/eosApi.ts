import type { ApiClient } from '@datropix/api-client';
import type { ClientResult } from '@/lib/apiResult';
import type { RecalculateInput, Settlement, SettlementDocument, SettlementInput, SettlementPage, SettlementStatus } from './eosTypes';

type Init = { params?: { path?: Record<string, string>; query?: Record<string, unknown> }; body?: unknown };

/**
 * The generated client seen through the T-0122 EOS paths (decision E1): the same client instance
 * (base URL, session cookie, CSRF header) — only the path typing waits for the EOS block in
 * `contracts/openapi.yaml`.
 */
interface DraftClient {
  GET<T>(path: string, init?: Init): Promise<ClientResult<T>>;
  POST<T>(path: string, init?: Init): Promise<ClientResult<T>>;
}

const draft = (client: ApiClient) => client as unknown as DraftClient;
const one = (id: string) => ({ path: { settlement_id: id } });

export const EOS_PAGE_SIZE = 50;

function compact<T extends object>(query: T): T {
  return Object.fromEntries(Object.entries(query).filter(([, value]) => value !== undefined && value !== '')) as T;
}

/** Every end-of-service call (PROTOCOL §4: the generated client only). */
export const eosApi = {
  list: (client: ApiClient, query: { status?: SettlementStatus; employee_id?: string; cursor?: string } = {}) =>
    draft(client).GET<SettlementPage>('/v1/eos/settlements', { params: { query: compact({ limit: EOS_PAGE_SIZE, ...query }) } }),
  /** Calculates and saves a DRAFT (the calculator's "Calculate"). 409 OPEN_SETTLEMENT: one open per employee. */
  create: (client: ApiClient, body: SettlementInput) => draft(client).POST<Settlement>('/v1/eos/settlements', { body }),
  get: (client: ApiClient, id: string) => draft(client).GET<Settlement>('/v1/eos/settlements/{settlement_id}', { params: one(id) }),
  /** Recalculates a DRAFT with today's data, optionally with new terms. */
  recalculate: (client: ApiClient, id: string, body: RecalculateInput = {}) =>
    draft(client).POST<Settlement>('/v1/eos/settlements/{settlement_id}/recalculate', { params: one(id), body }),
  /** DRAFT → PENDING_APPROVAL (recalculated in the same step; a person confirms it in the approvals inbox). */
  submit: (client: ApiClient, id: string) =>
    draft(client).POST<Settlement>('/v1/eos/settlements/{settlement_id}/submit', { params: one(id) }),
  /** DRAFT → CANCELLED. */
  cancel: (client: ApiClient, id: string) =>
    draft(client).POST<Settlement>('/v1/eos/settlements/{settlement_id}/cancel', { params: one(id) }),
  /** The data of the printable settlement (employee, employer, draft flag). */
  document: (client: ApiClient, id: string) =>
    draft(client).GET<SettlementDocument>('/v1/eos/settlements/{settlement_id}/document', { params: one(id) }),
};
