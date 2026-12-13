import type { Schemas } from '@datropix/api-client';

/** Approvals shapes — the T-0113 contract (`contracts/openapi.yaml`, generated client). */
export type ApprovalRequest = Schemas['ApprovalRequest'];
export type RequestDetail = Schemas['RequestDetail'];
export type RequestStatus = Schemas['RequestStatus'];
export type RequestType = Schemas['RequestType'];
export type RequestTypeInput = Schemas['RequestTypeInput'];
export type RequestTypeUpdate = Schemas['RequestTypeUpdate'];
export type SubmitMode = Schemas['SubmitMode'];
export type Chain = Schemas['Chain'];
export type ChainInput = Schemas['ChainInput'];
export type StepSpec = Schemas['StepSpec'];
export type StepActor = Schemas['StepActor'];
export type OnTimeout = Schemas['OnTimeout'];
export type Decision = Schemas['Decision'];
export type DecisionInput = Schemas['DecisionInput'];
export type HistoryEntry = Schemas['HistoryEntry'];
export type HistoryEvent = Schemas['HistoryEvent'];
export type Delegation = Schemas['Delegation'];
export type DelegationInput = Schemas['DelegationInput'];
export type SubmitInput = Schemas['SubmitInput'];
export type ResubmitInput = Schemas['ResubmitInput'];
export type Member = Schemas['Member'];
export type RoleView = Schemas['RoleView'];
/** A person as a screen names him: display names + employee code (T-0140). */
export type EmployeeRef = Schemas['EmployeeRef'];

/** Flat condition facts: text, integers (money in halalas), booleans. */
export type Facts = Record<string, string | number | boolean>;

/**
 * The contract types free-form JSON objects (`facts`, `condition`) as `Record<string, never>`.
 * This is the one place that hands our checked objects to those fields.
 */
export type ApiObject = Record<string, never>;
export function asApiObject(value: Record<string, unknown>): ApiObject {
  return value as unknown as ApiObject;
}

export const SUBMIT_MODES: readonly SubmitMode[] = ['SELF', 'ON_BEHALF', 'BOTH'];
export const STEP_ACTORS: readonly StepActor[] = ['DIRECT_MANAGER', 'DEPARTMENT_HEAD', 'ROLE', 'PERSON'];
export const ON_TIMEOUTS: readonly OnTimeout[] = ['ESCALATE', 'AUTO_SKIP', 'DELEGATE'];
export const OPEN_STATUSES: readonly RequestStatus[] = ['IN_APPROVAL', 'RETURNED'];
