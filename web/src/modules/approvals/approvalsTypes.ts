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
/** A row of the list of all requests (T-0206): no facts, no answers. */
export type RequestOverviewItem = Schemas['RequestOverviewItem'];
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

// Request designer (T-0147, spec 10).
export type FormField = Schemas['FormField'];
export type FieldType = Schemas['FieldType'];
export type FieldOption = Schemas['FieldOption'];
export type ShowIf = Schemas['ShowIf'];
export type RequestForm = Schemas['RequestForm'];
export type RequestFormInput = Schemas['RequestFormInput'];
export type RequestCategory = Schemas['RequestCategory'];
export type RequestTemplate = Schemas['RequestTemplate'];
export type TypeLifecycle = Schemas['TypeLifecycle'];
export type Audience = Schemas['Audience'];
export type AudiencePreview = Schemas['AudiencePreview'];
export type AfterApproval = Schemas['AfterApproval'];
export type SubmitLimit = Schemas['SubmitLimit'];
export type SubmitLimitKind = Schemas['SubmitLimitKind'];
export type PublishCheck = Schemas['PublishCheck'];
export type PublishIssue = Schemas['PublishIssue'];
export type FormChange = Schemas['FormChange'];
export type AvailableType = Schemas['AvailableType'];
export type DryRun = Schemas['DryRun'];
export type DryRunInput = Schemas['DryRunInput'];
export type DryRunStep = Schemas['DryRunStep'];
export type EmployeeScope = Schemas['EmployeeScope'];

export const FIELD_TYPES: readonly FieldType[] = [
  'SHORT_TEXT',
  'LONG_TEXT',
  'NUMBER',
  'AMOUNT',
  'DATE',
  'DATE_RANGE',
  'SINGLE_CHOICE',
  'MULTI_CHOICE',
  'YES_NO',
  'EMPLOYEE',
  'ATTACHMENT',
];
export const CATEGORIES: readonly RequestCategory[] = ['PEOPLE', 'TIME', 'FINANCE', 'SERVICES', 'OTHER'];
export const TEMPLATES: readonly RequestTemplate[] = ['GENERAL_HR', 'EXPENSE_CLAIM', 'SHIFT_CHANGE', 'TRAINING'];
export const LIMIT_KINDS: readonly SubmitLimitKind[] = ['NONE', 'ONE_OPEN', 'EVERY_N_DAYS'];
export const EMPLOYEE_SCOPES: readonly EmployeeScope[] = ['ANYONE', 'TEAM', 'SAME_UNIT'];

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
export const STEP_ACTORS: readonly StepActor[] = [
  'DIRECT_MANAGER',
  'DEPARTMENT_HEAD',
  'MAIN_DEPARTMENT_HEAD',
  'BRANCH_MANAGER',
  'ROLE',
  'PERSON',
  'AUTO_APPROVE',
  'AUTO_REJECT',
];

/**
 * Step kinds that name the head of something the employee belongs to (T-0171, T-0236). Each may find nobody
 * (no head, or the head is the requester / the person the request is about); then the step's "if nobody" rule applies.
 */
export const HEAD_ACTORS = ['DEPARTMENT_HEAD', 'MAIN_DEPARTMENT_HEAD', 'BRANCH_MANAGER'] as const;
export type HeadActor = (typeof HEAD_ACTORS)[number];
export function isHeadActor(actor: StepActor): actor is HeadActor {
  return (HEAD_ACTORS as readonly StepActor[]).includes(actor);
}
export const ON_TIMEOUTS: readonly OnTimeout[] = ['ESCALATE', 'AUTO_SKIP', 'DELEGATE', 'REASSIGN', 'AUTO_APPROVE'];

/** Line manager levels a step may ask for (server `chain::MAX_MANAGER_LEVEL`, T-0236). */
export const MAX_MANAGER_LEVEL = 5;
export const MANAGER_LEVELS: readonly number[] = Array.from({ length: MAX_MANAGER_LEVEL }, (_, index) => index + 1);

/** The system decides the step the moment it becomes active: no person, no time limit, no "if nobody" rule (T-0236). */
export function isAutomaticActor(actor: StepActor): boolean {
  return actor === 'AUTO_APPROVE' || actor === 'AUTO_REJECT';
}

/**
 * Money request types (T-0160): payroll, loans, end of service / final settlement are confirmed by a
 * person, never by the clock. Mirrors `approvals::money` on the server (which enforces it); the
 * screen only hides the choices the server would refuse.
 */
const MONEY_TYPE_CODES: readonly string[] = ['payroll_run', 'loan', 'eos_settlement'];
const MONEY_MODULES: readonly string[] = ['payroll', 'loans', 'eos'];
export function isMoneyType(type: { code: string; module?: string | null }): boolean {
  return MONEY_TYPE_CODES.includes(type.code) || (!!type.module && MONEY_MODULES.includes(type.module));
}

/** The timeout choices a step may offer: a money type never approves by timeout (none on any step, no skip on the last). */
export function timeoutChoices(money: boolean, last: boolean): readonly OnTimeout[] {
  if (!money) return ON_TIMEOUTS;
  return ON_TIMEOUTS.filter((choice) => choice !== 'AUTO_APPROVE' && !(last && choice === 'AUTO_SKIP'));
}

/** The step kinds a step may offer: the system never approves a step of a money type (rejecting stays allowed). */
export function actorChoices(money: boolean): readonly StepActor[] {
  return money ? STEP_ACTORS.filter((actor) => actor !== 'AUTO_APPROVE') : STEP_ACTORS;
}
/**
 * The built-in request type that asks for a new phone (T-0242 S3). A path that lets the system approve it makes
 * the binding mean nothing: anyone who signs in on another phone gets it bound (hardening S3-10).
 */
export const DEVICE_BINDING_TYPE_CODE = 'time.device_binding';

/** A step as the editor holds it (text numbers) or as the server sends it. */
type StepShape = { actor: StepActor; sla_days: number | string; on_timeout: OnTimeout };

/**
 * True when a request can be approved by the system alone on this path: a step the system approves, or a step whose
 * time limit ends in an automatic approval, or a last step skipped when its time is up (the request then closes as
 * approved). Mirrors the money guard above, which hides the same three choices.
 */
export function approvesWithoutPerson(steps: readonly StepShape[]): boolean {
  return steps.some((step, index) => {
    if (step.actor === 'AUTO_APPROVE') return true;
    if (isAutomaticActor(step.actor) || !(Number(step.sla_days) > 0)) return false;
    return step.on_timeout === 'AUTO_APPROVE' || (index === steps.length - 1 && step.on_timeout === 'AUTO_SKIP');
  });
}

export const OPEN_STATUSES: readonly RequestStatus[] = ['IN_APPROVAL', 'RETURNED'];
