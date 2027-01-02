import type { ApiClient } from '@datropix/api-client';
import type { CancelLoanInput, ChangeLoanMonthAmountInput, CorrectDisbursementInput, DisburseInput, ForgiveInput, LoanAdditionInput, LoanChangeInput, LoanConsentInput, LoanEntityPolicyInput, LoanInput, LoanPayoutWayInput, LoanStage, LoanTypeEntityInput, LoanTypeInput, LoanTypePatch, PlanInput, PostponeInput, RescheduleInput, SettleInput, SkipLoanMonthInput, UndoLoanSkipInput } from './loanTypes';

const one = (id: string) => ({ path: { loan_id: id } });
const oneRequest = (id: string, requestId: string) => ({ path: { loan_id: id, request_id: requestId } });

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
  /** The types of loan, those that are off too: a request is for one that is `offered`. As one legal entity has them, or that of an employee; never both. */
  types: (client: ApiClient, of: { legal_entity_id?: string } | { employee_id?: string } = {}) => client.GET('/v1/loan-types', { params: { query: compact({ ...of }) } }),
  /** What a legal entity states of a type, all of it: what is null follows the company's type. */
  setTypeOfEntity: (client: ApiClient, id: string, entityId: string, body: LoanTypeEntityInput) =>
    client.PUT('/v1/loan-types/{loan_type_id}/legal-entities/{legal_entity_id}', { params: { path: { loan_type_id: id, legal_entity_id: entityId } }, body }),
  /** The legal entities whose loan settings this reader may read. */
  policyEntities: (client: ApiClient) => client.GET('/v1/loan-policy/legal-entities'),
  policyOfEntity: (client: ApiClient, entityId: string) => client.GET('/v1/loan-policy', { params: { query: { legal_entity_id: entityId } } }),
  /** What the legal entity states, all of it: what is null follows the company. */
  setPolicyOfEntity: (client: ApiClient, entityId: string, body: LoanEntityPolicyInput) =>
    client.PUT('/v1/loan-policy/legal-entities/{legal_entity_id}', { params: { path: { legal_entity_id: entityId } }, body }),
  addType: (client: ApiClient, body: LoanTypeInput) => client.POST('/v1/loan-types', { body }),
  changeType: (client: ApiClient, id: string, body: LoanTypePatch) => client.PATCH('/v1/loan-types/{loan_type_id}', { params: { path: { loan_type_id: id } }, body }),
  removeType: (client: ApiClient, id: string, version: number) =>
    client.DELETE('/v1/loan-types/{loan_type_id}', { params: { path: { loan_type_id: id }, query: { expected_version: version } } }),
  /** PENDING at once; the approvals request is opened in the same step. */
  request: (client: ApiClient, body: LoanInput) => client.POST('/v1/loans', { body }),
  /** What the request would take from the wage, and whether the employee's consent is needed. Writes nothing. */
  preview: (client: ApiClient, body: LoanInput) => client.POST('/v1/loans/preview', { body }),
  /** Approved loans above the limit without the employee's consent (T-0228). */
  missingConsent: (client: ApiClient) => client.GET('/v1/loans/missing-consent'),
  /** What the employee is asked to agree to, and his answers so far. */
  consent: (client: ApiClient, id: string) => client.GET('/v1/loans/{loan_id}/consent', { params: one(id) }),
  /** His own yes or no, with the figures he saw. Nobody can send it for him. */
  answerConsent: (client: ApiClient, id: string, body: LoanConsentInput) => client.POST('/v1/loans/{loan_id}/consent', { params: one(id), body }),
  /** HR asks him: at most one notice a day for a loan. */
  askConsent: (client: ApiClient, id: string) => client.POST('/v1/loans/{loan_id}/consent/ask', { params: one(id) }),
  get: (client: ApiClient, id: string) => client.GET('/v1/loans/{loan_id}', { params: one(id) }),
  /** Records a payment made outside the system. Once only. */
  disburse: (client: ApiClient, id: string, body: DisburseInput) => client.POST('/v1/loans/{loan_id}/disburse', { params: one(id), body }),
  /** The record as it should have been; the first entry stays. Neither the amount nor the schedule changes. */
  correctDisbursement: (client: ApiClient, id: string, body: CorrectDisbursementInput) =>
    client.POST('/v1/loans/{loan_id}/disbursement/corrections', { params: one(id), body }),
  /** With the payroll run or by hand, until it is paid out. An open run that had it lets it go. */
  setPayoutWay: (client: ApiClient, id: string, body: LoanPayoutWayInput) => client.POST('/v1/loans/{loan_id}/payout-way', { params: one(id), body }),
  /** Only an approved loan whose payment is not recorded. */
  cancel: (client: ApiClient, id: string, body: CancelLoanInput) => client.POST('/v1/loans/{loan_id}/cancel', { params: one(id), body }),
  /** Moves installments after the last month; the answer carries their new months. */
  postpone: (client: ApiClient, id: string, body: PostponeInput) => client.POST('/v1/loans/{loan_id}/postpone', { params: one(id), body }),
  /** What a new plan would be. Writes nothing. */
  previewReschedule: (client: ApiClient, id: string, body: PlanInput) =>
    client.POST('/v1/loans/{loan_id}/reschedule/preview', { params: one(id), body }),
  reschedule: (client: ApiClient, id: string, body: RescheduleInput) =>
    client.POST('/v1/loans/{loan_id}/reschedule', { params: one(id), body }),
  /** Records an early payment: all that no payroll run holds, or a part of it. */
  settle: (client: ApiClient, id: string, body: SettleInput) => client.POST('/v1/loans/{loan_id}/settle', { params: one(id), body }),
  /** Everything that is open and that no sent run holds. Nothing takes it back. */
  forgive: (client: ApiClient, id: string, body: ForgiveInput) => client.POST('/v1/loans/{loan_id}/forgive', { params: one(id), body }),
  /** The employee's requests to change this loan, newest first. */
  changeRequests: (client: ApiClient, id: string) => client.GET('/v1/loans/{loan_id}/change-requests', { params: one(id) }),
  /** One's own loan only; it goes to approval at once. */
  requestChange: (client: ApiClient, id: string, body: LoanChangeInput) =>
    client.POST('/v1/loans/{loan_id}/change-requests', { params: one(id), body }),
  /** HR ends an approved early payment nobody paid. */
  closeChange: (client: ApiClient, id: string, requestId: string, reason: string) =>
    client.POST('/v1/loans/{loan_id}/change-requests/{request_id}/close', { params: oneRequest(id, requestId), body: { reason } }),
  /** The employee takes back his own approved early payment; the reason is optional. */
  withdrawChange: (client: ApiClient, id: string, requestId: string, reason: string | null) =>
    client.POST('/v1/loans/{loan_id}/change-requests/{request_id}/withdraw', { params: oneRequest(id, requestId), body: { reason } }),
  /** One month of the plan (T-0279): it takes 0, and its amount comes after the last month. Each answers the changed loan. */
  skipMonth: (client: ApiClient, id: string, body: SkipLoanMonthInput) => client.POST('/v1/loans/{loan_id}/skipped-months', { params: one(id), body }),
  undoSkip: (client: ApiClient, id: string, skipId: string, body: UndoLoanSkipInput) =>
    client.POST('/v1/loans/{loan_id}/skipped-months/{skip_id}/undo', { params: { path: { loan_id: id, skip_id: skipId } }, body }),
  /** Another amount for one month; the last one takes the difference. */
  changeAmount: (client: ApiClient, id: string, body: ChangeLoanMonthAmountInput) => client.POST('/v1/loans/{loan_id}/change-amount', { params: one(id), body }),
  /** More guarantors or more description: what the request said stays as it is (T-0279 S3). Answers the loan. */
  add: (client: ApiClient, id: string, body: LoanAdditionInput) => client.POST('/v1/loans/{loan_id}/additions', { params: one(id), body }),
  /** His early payments, oldest first. */
  settlements: (client: ApiClient, id: string) => client.GET('/v1/loans/{loan_id}/settlements', { params: one(id) }),
  timeline: (client: ApiClient, id: string) => client.GET('/v1/loans/{loan_id}/timeline', { params: one(id) }),
};
