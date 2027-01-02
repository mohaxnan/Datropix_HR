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
/** What is done once a request on the path is approved (T-0236). */
export type AfterAction = Schemas['AfterAction'];
export type AfterActionKind = Schemas['AfterActionKind'];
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
  'AREA_MANAGER',
  'BUSINESS_UNIT_MANAGER',
  'GROUP_MANAGER',
  'ROLE',
  'PERSON',
  'AUTO_APPROVE',
  'AUTO_REJECT',
];

/**
 * Step kinds that name the head of something the employee belongs to (T-0171, T-0236). Each may find nobody
 * (no head, or the head is the requester / the person the request is about); then the step's "if nobody" rule applies.
 */
export const HEAD_ACTORS = ['DEPARTMENT_HEAD', 'MAIN_DEPARTMENT_HEAD', 'BRANCH_MANAGER', 'AREA_MANAGER', 'BUSINESS_UNIT_MANAGER', 'GROUP_MANAGER'] as const;
export type HeadActor = (typeof HEAD_ACTORS)[number];
export function isHeadActor(actor: StepActor): actor is HeadActor {
  return (HEAD_ACTORS as readonly StepActor[]).includes(actor);
}
/** Those that look for one person and nobody above him: each explains whom it means. */
export type NamedHeadActor = Exclude<HeadActor, 'DEPARTMENT_HEAD'>;
export function namedHead(actor: StepActor): NamedHeadActor | null {
  return actor !== 'DEPARTMENT_HEAD' && isHeadActor(actor) ? actor : null;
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
 * Money request types (T-0160): payroll, loans, end of service / final settlement and overtime are confirmed by a
 * person, never by the clock. Mirrors `approvals::money` on the server (which enforces it); the
 * screen only hides the choices the server would refuse.
 */
const MONEY_TYPE_CODES: readonly string[] = ['payroll_run', 'business_trip', 'loan', 'loan_change', 'eos_settlement', 'overtime_request'];
const MONEY_MODULES: readonly string[] = ['payroll', 'loans', 'eos'];
export function isMoneyType(type: { code: string; module?: string | null }): boolean {
  return MONEY_TYPE_CODES.includes(type.code) || (!!type.module && MONEY_MODULES.includes(type.module));
}

/** Not money, but a person approves it (`RequestKindDescriptor.needs_person`), and a resignation he rejects too. */
const PERSON_APPROVES: readonly string[] = ['attendance_review', 'resignation', 'discipline_penalty', 'violation_report'];
const PERSON_REJECTS: readonly string[] = ['resignation'];

/** Built-in types the employee concerned must not know of: the server never tells him, whatever is set (`RequestKindDescriptor.subject_told`). */
const SUBJECT_NOT_TOLD: readonly string[] = ['violation_report'];
export const subjectTold = (type: { code: string }): boolean => !SUBJECT_NOT_TOLD.includes(type.code);

/** Why no step of a type passes when its time is over. */
export type NoSilence = 'money' | 'person' | 'amount';

/** What the steps of a type may not say; mirrors `approvals::money` on the server, which enforces it. */
export interface StepRules {
  /** The system approves no step. */
  person: boolean;
  /** The system rejects none either. */
  rejects: boolean;
  /** No step is skipped or approved because its time is over; null: only the last one of a person is not. */
  silence: NoSilence | null;
}
export const FREE_STEPS: StepRules = { person: false, rejects: false, silence: null };

/** `fields`: the saved form of the type; one that asks for an amount adds itself. */
export function stepRules(type: { code: string; module?: string | null }, fields: readonly Pick<FormField, 'field_type'>[] = []): StepRules {
  const money = isMoneyType(type);
  const person = PERSON_APPROVES.includes(type.code);
  const amount = fields.some((field) => field.field_type === 'AMOUNT');
  return { person: money || person, rejects: PERSON_REJECTS.includes(type.code), silence: money ? 'money' : person ? 'person' : amount ? 'amount' : null };
}

/** No person decides after this step: the last one, also when automatic steps follow it. */
export function noPersonAfter(steps: readonly { actor: StepActor }[], index: number): boolean {
  return steps.slice(index + 1).every((step) => isAutomaticActor(step.actor));
}

const PASSES_BY_SILENCE: readonly OnTimeout[] = ['AUTO_SKIP', 'AUTO_APPROVE'];

/** Why this choice does nothing on this step (a stored one escalates instead); null: it stands. `last`: `noPersonAfter`. */
export function silenceRefused(onTimeout: OnTimeout, last: boolean, rules: StepRules): NoSilence | 'last' | null {
  if (!PASSES_BY_SILENCE.includes(onTimeout)) return null;
  return rules.silence ?? (last ? 'last' : null);
}

/** What happens when the time of a step is over, as the server does it. */
export function timeoutInForce(onTimeout: OnTimeout, last: boolean, rules: StepRules): OnTimeout {
  return silenceRefused(onTimeout, last, rules) ? 'ESCALATE' : onTimeout;
}

/** The timeout choices a step may offer: silence never approves a request (T-0236). */
export function timeoutChoices(rules: StepRules, last: boolean): readonly OnTimeout[] {
  return ON_TIMEOUTS.filter((choice) => !silenceRefused(choice, last, rules));
}

/** The step kinds a step may offer. */
export function actorChoices(rules: StepRules): readonly StepActor[] {
  return STEP_ACTORS.filter((actor) => !(rules.person && actor === 'AUTO_APPROVE') && !(rules.rejects && actor === 'AUTO_REJECT'));
}
/**
 * The built-in request type that asks for a new phone (T-0242 S3). A path that lets the system approve it makes
 * the binding mean nothing: anyone who signs in on another phone gets it bound (hardening S3-10).
 */
export const DEVICE_BINDING_TYPE_CODE = 'time.device_binding';

/**
 * True when the path holds a step the system approves. A time limit never approves a request: on the last step of a
 * person a stored skip or approval escalates (`timeoutInForce`).
 */
export function approvesWithoutPerson(steps: readonly { actor: StepActor }[]): boolean {
  return steps.some((step) => step.actor === 'AUTO_APPROVE');
}

export const OPEN_STATUSES: readonly RequestStatus[] = ['IN_APPROVAL', 'RETURNED'];
