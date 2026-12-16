import type { ApiClient } from '@datropix/api-client';
import type { CancelLoanInput, DisburseInput, LoanInput, LoanStage, PlanInput, PostponeInput, RescheduleInput } from './loanTypes';

const one = (id: string) => ({ path: { loan_id: id } });

export const LOANS_PAGE_SIZE = 50;

function compact<T extends object>(query: T): T {
  return Object.fromEntries(Object.entries(query).filter(([, value]) => value !== undefined && value !== '')) as T;
}

interface LoanFilter {
  stage?: LoanStage;
  employee_id?: string;
}

/** Every loans call (PROTOCOL §4: the generated client only). */
export const loansApi = {
  /** With `employee_id`: one employee's loans (my loans); without: the whole company (HR). */
  list: (client: ApiClient, query: LoanFilter & { cursor?: string } = {}) =>
    client.GET('/v1/loans', { params: { query: compact({ limit: LOANS_PAGE_SIZE, ...query }) } }),
  /** Totals over every loan that matches, not over one page. */
  summary: (client: ApiClient, query: LoanFilter = {}) => client.GET('/v1/loans/summary', { params: { query: compact({ ...query }) } }),
  /** PENDING at once; the approvals request is opened in the same step. */
  request: (client: ApiClient, body: LoanInput) => client.POST('/v1/loans', { body }),
  get: (client: ApiClient, id: string) => client.GET('/v1/loans/{loan_id}', { params: one(id) }),
  /** Records a payment made outside the system. Once only. */
  disburse: (client: ApiClient, id: string, body: DisburseInput) => client.POST('/v1/loans/{loan_id}/disburse', { params: one(id), body }),
  /** Only an approved loan whose payment is not recorded. */
  cancel: (client: ApiClient, id: string, body: CancelLoanInput) => client.POST('/v1/loans/{loan_id}/cancel', { params: one(id), body }),
  /** Moves installments after the last month; the answer carries their new months. */
  postpone: (client: ApiClient, id: string, body: PostponeInput) => client.POST('/v1/loans/{loan_id}/postpone', { params: one(id), body }),
  /** What a new plan would be. Writes nothing. */
  previewReschedule: (client: ApiClient, id: string, body: PlanInput) =>
    client.POST('/v1/loans/{loan_id}/reschedule/preview', { params: one(id), body }),
  reschedule: (client: ApiClient, id: string, body: RescheduleInput) =>
    client.POST('/v1/loans/{loan_id}/reschedule', { params: one(id), body }),
  /** Early settlement: every installment no payroll run holds is settled. */
  settle: (client: ApiClient, id: string) => client.POST('/v1/loans/{loan_id}/settle', { params: one(id) }),
};
