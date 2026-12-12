import type { ApiClient } from '@datropix/api-client';
import type { ClientResult } from '@/lib/apiResult';
import type { EarlySettlement, Loan, LoanInput, LoanPage, LoanStatus } from './loanTypes';

type Init = { params?: { path?: Record<string, string>; query?: Record<string, unknown> }; body?: unknown };

/** The generated client seen through the T-0122 loans paths (decision L1): same client instance. */
interface DraftClient {
  GET<T>(path: string, init?: Init): Promise<ClientResult<T>>;
  POST<T>(path: string, init?: Init): Promise<ClientResult<T>>;
}

const draft = (client: ApiClient) => client as unknown as DraftClient;
const one = (id: string) => ({ path: { loan_id: id } });

export const LOANS_PAGE_SIZE = 50;

function compact<T extends object>(query: T): T {
  return Object.fromEntries(Object.entries(query).filter(([, value]) => value !== undefined && value !== '')) as T;
}

/** Every loans call (PROTOCOL §4: the generated client only). */
export const loansApi = {
  /** With `employee_id`: one employee's loans (my loans); without: the whole company (HR). */
  list: (client: ApiClient, query: { status?: LoanStatus; employee_id?: string; cursor?: string } = {}) =>
    draft(client).GET<LoanPage>('/v1/loans', { params: { query: compact({ limit: LOANS_PAGE_SIZE, ...query }) } }),
  /** PENDING at once; the approvals request is opened in the same step. */
  request: (client: ApiClient, body: LoanInput) => draft(client).POST<Loan>('/v1/loans', { body }),
  get: (client: ApiClient, id: string) => draft(client).GET<Loan>('/v1/loans/{loan_id}', { params: one(id) }),
  /** Early settlement: every installment no payroll run holds is settled. */
  settle: (client: ApiClient, id: string) => draft(client).POST<EarlySettlement>('/v1/loans/{loan_id}/settle', { params: one(id) }),
};
