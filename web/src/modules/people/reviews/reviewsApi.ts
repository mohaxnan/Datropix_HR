import type { ApiClient, Schemas } from '@datropix/api-client';

export type ReviewRow = Schemas['ContractReviewRow'];
export type ReviewList = Schemas['ContractReviewList'];
export type ReviewDecision = Schemas['ReviewDecision'];
export type ReviewSubject = Schemas['ReviewSubject'];
export type ReviewOpinionInput = Schemas['ReviewOpinionInput'];
export type ContractDecision = Schemas['ContractDecision'];
export type ContractDecisionInput = Schemas['ContractDecisionInput'];
export type ContractEndTerms = Schemas['ContractEndTerms'];
export type RenewalInput = Schemas['RenewalInput'];
export type LegalEffect = Schemas['LegalEffect'];
export type ProbationPause = Schemas['ProbationPause'];

/** The decisions due on contracts and probations (T-0211 S1). The generated client only (PROTOCOL §4). */
export const reviewsApi = {
  /** `within_days` 1–365 sets both windows; absent = 30 days for a probation end, 90 for a contract end. */
  list: (client: ApiClient, withinDays: number | null) =>
    client.GET('/v1/people/contract-reviews', { params: { query: withinDays ? { within_days: withinDays } : {} } }),
  recordOpinion: (client: ApiClient, body: ReviewOpinionInput) => client.POST('/v1/people/contract-reviews/opinion', { body }),
  decide: (client: ApiClient, body: ContractDecisionInput) => client.POST('/v1/people/contract-reviews/decision', { body }),
  endTerms: (client: ApiClient, employeeId: string, contractId: string) =>
    client.GET('/v1/people/employees/{employee_id}/contracts/{contract_id}/end-terms', {
      params: { path: { employee_id: employeeId, contract_id: contractId } },
    }),
  /** What is paid to him on a day (T-0278): a renewal goes on with the pay of the contract's last day. */
  payOn: (client: ApiClient, employeeId: string, day: string) =>
    client.GET('/v1/payroll/employees/{employee_id}/salary', { params: { path: { employee_id: employeeId }, query: { on: day } } }),
  setEndTerms: (client: ApiClient, employeeId: string, contractId: string, body: ContractEndTerms) =>
    client.PUT('/v1/people/employees/{employee_id}/contracts/{contract_id}/end-terms', {
      params: { path: { employee_id: employeeId, contract_id: contractId } },
      body,
    }),
};
