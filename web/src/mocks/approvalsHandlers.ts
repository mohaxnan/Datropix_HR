import { http, HttpResponse, type RequestHandler } from 'msw';
import type {
  AfterAction,
  ApprovalRequest,
  Chain,
  ChainInput,
  DecisionInput,
  Delegation,
  DelegationInput,
  EmployeeRef,
  FormField,
  HistoryEntry,
  HistoryEvent,
  Member,
  RequestType,
  RequestTypeInput,
  RequestOverviewItem,
  RequestTypeUpdate,
  RoleView,
  StepSpec,
  SubmitInput,
} from '@/modules/approvals/approvalsTypes';
import { FREE_STEPS, type NamedHeadActor, actorChoices, asApiObject, isAutomaticActor, noPersonAfter, silenceRefused, stepRules } from '@/modules/approvals/approvalsTypes';
import { MAX_ACTIONS, actionValues, tellsSomebody } from '@/modules/approvals/afterActions';
import { conditionFacts, conditionProblems } from './conditionFactsMock';
import type { MockHead } from './departmentHeads';
import { type FilesDb, takeFiles } from './filesHandlers';
import {
  FieldIssue,
  type TypeForms,
  answerErrors,
  assignKeys,
  audienceCount,
  eligible,
  emptyForms,
  factsFromAnswers,
  latestPublished,
  publishCheck,
  templateOf,
} from './requestDesignerMock';

/**
 * MSW handlers for the T-0113 approvals API (same paths and shapes as `contracts/openapi.yaml`),
 * backed by a small in-memory engine: chain choice by priority + one-level conditions on
 * `request.*` facts, steps, decisions with the `activation` guard, return / resubmit, cancel,
 * delegations. Synthetic data only (CONSTRAINTS: no real personal data).
 */

export const MOCK_ME = '44444444-4444-4444-8444-444444444444';
export const MOCK_COLLEAGUE = '55555555-5555-4555-8555-555555555555';
export const MOCK_MANAGER = '66666666-6666-4666-8666-666666666666';
export const MOCK_HR = '77777777-7777-4777-8777-777777777777';

const T0 = '2026-12-01T07:00:00Z';
const hex = (n: number) => n.toString(16).padStart(12, '0');
const uuid = (prefix: string, n: number) => `${prefix}-0000-4000-8000-${hex(n)}`;

/** Synthetic employee records of the mock users (T-0140: names instead of short ids). */
const MOCK_PEOPLE: Record<string, EmployeeRef> = {
  [MOCK_ME]: { id: uuid('e0000000', 1), employee_code: 'EMP-0001', full_name_ar: 'سارة أحمد', full_name_en: 'Sara Ahmed' },
  [MOCK_COLLEAGUE]: { id: uuid('e0000000', 2), employee_code: 'EMP-0002', full_name_ar: 'خالد علي', full_name_en: 'Khalid Ali' },
  [MOCK_MANAGER]: { id: uuid('e0000000', 3), employee_code: 'EMP-0003', full_name_ar: 'منى سالم', full_name_en: 'Mona Salem' },
  [MOCK_HR]: { id: uuid('e0000000', 4), employee_code: 'EMP-0004', full_name_ar: 'فهد ناصر', full_name_en: 'Fahd Nasser' },
};

/** The request-designer fields (T-0147) of a mock type that never used the designer (contract defaults). */
export const MOCK_TYPE_DEFAULTS: Pick<
  RequestType,
  | 'category'
  | 'description_ar'
  | 'description_en'
  | 'lifecycle'
  | 'published_form_version'
  | 'has_draft_form'
  | 'takes_fields'
  | 'audience'
  | 'submit_limit'
  | 'requester_can_cancel'
  | 'reference_prefix'
  | 'after_approval'
  | 'fields_count'
  | 'chains_count'
  | 'publishable'
> = {
  category: 'PEOPLE',
  description_ar: null,
  description_en: null,
  lifecycle: 'PUBLISHED',
  published_form_version: null,
  has_draft_form: false,
  takes_fields: true,
  audience: {},
  submit_limit: { kind: 'NONE', days: null },
  requester_can_cancel: true,
  reference_prefix: null,
  after_approval: { notify_subject_on_approve: true, notify_subject_on_reject: true },
  fields_count: 0,
  chains_count: 1,
  publishable: true,
};

/** The employee record of a mock user; null for anyone else (the reference is then the fallback). */
export function mockPersonOf(membershipId: string | null | undefined): EmployeeRef | null {
  return (membershipId && MOCK_PEOPLE[membershipId]) || null;
}

/** Sets the assigned person of a request and his name together (the backend fills both). */
export function assignMock(request: ApprovalRequest, membershipId: string | null, person = mockPersonOf(membershipId)) {
  request.assignee_membership_id = membershipId;
  request.assignee = person;
}

/** A stored request: the summary plus its steps snapshot and (T-0147) answers with the fields of its form version. */
export type MockRequest = ApprovalRequest & { steps: StepSpec[]; answers?: Record<string, unknown> | null; form_fields?: FormField[] };

export type StoredChain = Omit<Chain, 'people' | 'after_actions'> & Partial<Pick<Chain, 'after_actions'>>;

export interface ApprovalsDb {
  me: string;
  types: RequestType[];
  /** As they are stored; `chainView` adds whom the steps name. */
  chains: StoredChain[];
  /** Form versions + draft per request type id (T-0147). */
  forms: Record<string, TypeForms>;
  requests: MockRequest[];
  history: HistoryEntry[];
  delegations: Delegation[];
  members: Member[];
  roles: RoleView[];
  seq: number;
  now: () => Date;
  /** Who answers a «department head» step (the people mock knows). Unset = nobody, like a company without heads. */
  departmentHead?: (subjectRef: string, requester: string) => MockHead | null;
  /** Who answers a «main department head» / «branch manager» step (T-0236). Unset = nobody. */
  headOf?: (actor: NamedHeadActor, subjectRef: string, requester: string) => MockHead | null;
  /** Whether `approvals.request.read` of the reader covers this request (T-0206). Unset = all of them. */
  reach?: (request: MockRequest) => boolean;
  /** The reader holds `approvals.request.act_for` (T-0206, slice 3). */
  actsFor?: boolean;
  /** The reader holds `approvals.request.cancel_any`. */
  cancelsAny?: boolean;
  /** Who prepared the payroll run of a request (membership ids): they never approve it in a place. */
  prepared?: readonly string[];
  /** When a request was last reminded about, by its id. */
  reminded?: Record<string, string>;
  /** The file store, for requests with file fields (T-0208). */
  files?: FilesDb;
  /** What stands in the way of the last approval of a request (the modules' guards); unset = nothing. */
  lastApproval?: (request: MockRequest) => { field: string; code: string } | null;
  /** What a trip or a ticket request pays now: the last approval sends the amount it saw. Undefined: no such request. */
  amountOf?: (request: MockRequest) => number | null | undefined;
  /** Requests the reader may not approve although they wait for him, by id (q1092-3). */
  refused?: Record<string, NonNullable<ApprovalRequest['approve_refusal']>>;
  /** The employee groups of the company (T-0172, the people mock knows them). Unset = any id is taken. */
  groupIds?: () => readonly string[];
  /** Runs after a request is approved, rejected, returned or cancelled: the module moves its own record (like the server's events). */
  onClosed?: (request: MockRequest) => void;
}

function member(id: string, roles: string[]): Member {
  return {
    membership_id: id,
    user_id: id.replace(/^./, '9'),
    status: 'ACTIVE',
    created_at: T0,
    employee: mockPersonOf(id),
    roles: roles.map((role_code, i) => ({
      id: uuid('aaaaaaaa', Number.parseInt(id.slice(0, 2), 16) * 10 + i),
      membership_id: id,
      role_code,
      scope: 'ALL',
      legal_entity_id: null,
      org_unit_id: null,
      created_at: T0,
    })),
  };
}

function role(code: string, name_ar: string, name_en: string): RoleView {
  return {
    id: uuid('bbbbbbbb', code.length),
    code,
    name_ar,
    name_en,
    description_ar: null,
    description_en: null,
    is_system: true,
    customized: false,
    version: 1,
    user_count: 0,
    permissions: [],
    grants: [],
    new_codes: [],
    created_at: T0,
    created_by_membership_id: null,
    created_by: null,
  };
}

export function createApprovalsDb({ withRequests = true }: { withRequests?: boolean } = {}): ApprovalsDb {
  const leave: RequestType = {
    id: uuid('10000000', 1),
    code: 'leave.annual',
    name_ar: 'طلب إجازة سنوية',
    name_en: 'Annual leave request',
    module: 'leave',
    enabled: true,
    submit_mode: 'BOTH',
    created_at: T0,
    updated_at: T0,
    ...MOCK_TYPE_DEFAULTS,
  };
  const letter: RequestType = {
    id: uuid('10000000', 2),
    code: 'letters.salary',
    name_ar: 'طلب خطاب تعريف بالراتب',
    name_en: 'Salary letter request',
    module: null,
    enabled: true,
    submit_mode: 'SELF',
    created_at: T0,
    updated_at: T0,
    ...MOCK_TYPE_DEFAULTS,
  };
  const chains: StoredChain[] = [
    {
      id: uuid('20000000', 1),
      request_type_id: leave.id,
      name: 'إجازة طويلة',
      priority: 200,
      condition: asApiObject({ all: [{ field: 'request.days', op: 'gt', value: 5 }] }),
      steps: [
        { actor: 'DIRECT_MANAGER', manager_level: 1, sla_days: 2, on_timeout: 'ESCALATE' },
        { actor: 'ROLE', role_code: 'hr_admin', sla_days: 3, on_timeout: 'AUTO_SKIP' },
      ],
      active: true,
      version: 1,
      created_at: T0,
      updated_at: T0,
    },
    {
      id: uuid('20000000', 2),
      request_type_id: leave.id,
      name: 'المسار العام',
      priority: 100,
      condition: null,
      steps: [{ actor: 'DIRECT_MANAGER', manager_level: 1, sla_days: 2, on_timeout: 'ESCALATE' }],
      active: true,
      version: 1,
      created_at: T0,
      updated_at: T0,
    },
    {
      id: uuid('20000000', 3),
      request_type_id: letter.id,
      name: 'Letters',
      priority: 100,
      condition: null,
      steps: [{ actor: 'ROLE', role_code: 'hr_officer', sla_days: 1, on_timeout: 'ESCALATE' }],
      active: true,
      version: 1,
      created_at: T0,
      updated_at: T0,
    },
  ];
  const db: ApprovalsDb = {
    me: MOCK_ME,
    types: [leave, letter],
    chains,
    forms: {},
    requests: [],
    history: [],
    delegations: [],
    members: [
      member(MOCK_ME, ['manager']),
      member(MOCK_COLLEAGUE, ['employee']),
      member(MOCK_MANAGER, ['manager']),
      member(MOCK_HR, ['hr_admin']),
    ],
    roles: [
      role('owner', 'المالك', 'Owner'),
      role('hr_admin', 'مدير الموارد البشرية', 'HR admin'),
      role('hr_officer', 'أخصائي الموارد البشرية', 'HR officer'),
      role('manager', 'مدير', 'Manager'),
      role('employee', 'موظف', 'Employee'),
    ],
    seq: 0,
    now: () => new Date('2026-12-11T09:00:00Z'),
  };
  seedDesignerTypes(db);
  if (withRequests) {
    // Mine: one waiting at step 1, one returned. Colleague's: one waiting for me (overdue), one on time.
    submit(db, MOCK_ME, { request_type_code: 'leave.annual', facts: asApiObject({ days: 3 }) }, '2026-12-05T07:20:00Z');
    const returned = submit(db, MOCK_ME, { request_type_code: 'letters.salary', facts: asApiObject({ purpose: 'bank' }) }, '2026-12-03T06:00:00Z');
    decide(db, returned, MOCK_HR, { decision: 'RETURN', activation: returned.activation, comment: 'أرفق اسم البنك' }, '2026-12-04T13:05:00Z');
    const late = submit(db, MOCK_COLLEAGUE, { request_type_code: 'leave.annual', facts: asApiObject({ days: 2 }) }, '2026-12-06T08:00:00Z');
    assignMock(late, MOCK_ME);
    late.step_due_at = '2026-12-08T08:00:00Z';
    const onTime = submit(db, MOCK_COLLEAGUE, { request_type_code: 'leave.annual', facts: asApiObject({ days: 10 }) }, '2026-12-10T08:00:00Z');
    assignMock(onTime, MOCK_ME);
    onTime.step_due_at = '2026-12-12T08:00:00Z';
  }
  return db;
}

function next(db: ApprovalsDb, prefix: string): string {
  db.seq += 1;
  return uuid(prefix, db.seq);
}

/** `ActedAs::of` of the server. */
function actedAsMock({ actor_membership_id, on_behalf_of_membership_id, reason }: Pick<HistoryEntry, 'actor_membership_id' | 'on_behalf_of_membership_id' | 'reason'>): HistoryEntry['acted_as'] {
  if (!actor_membership_id) return 'SYSTEM';
  if (reason === 'in_place' || reason === 'handed_over') return 'IN_PLACE';
  return on_behalf_of_membership_id ? 'DELEGATE' : 'SELF';
}

function addHistory(
  db: ApprovalsDb,
  request: ApprovalRequest,
  event: HistoryEvent,
  actor: string | null,
  occurred_at: string,
  extra: Partial<HistoryEntry> = {},
) {
  const entry: Omit<HistoryEntry, 'actor' | 'on_behalf_of' | 'to'> = {
    id: next(db, '30000000'),
    request_id: request.id,
    round: request.round,
    step: request.current_step,
    event,
    actor_membership_id: actor,
    on_behalf_of_membership_id: null,
    to_membership_id: null,
    to_role_code: null,
    reason: null,
    comment: null,
    occurred_at,
    ...extra,
  };
  db.history.push({
    ...entry,
    acted_as: actedAsMock(entry),
    actor: mockPersonOf(entry.actor_membership_id),
    on_behalf_of: mockPersonOf(entry.on_behalf_of_membership_id),
    to: mockPersonOf(entry.to_membership_id),
  });
}

type Leaf = { field: string; op: string; value?: unknown };

function matches(condition: Chain['condition'], facts: Record<string, unknown>): boolean {
  if (!condition) return true;
  const node = condition as Record<string, unknown>;
  if (Array.isArray(node.all)) return (node.all as Chain['condition'][]).every((c) => matches(c, facts));
  if (Array.isArray(node.any)) return (node.any as Chain['condition'][]).some((c) => matches(c, facts));
  const leaf = node as Leaf;
  const [source, key] = leaf.field.split('.');
  const fact = source === 'request' ? facts[key!] : undefined;
  switch (leaf.op) {
    case 'is_set':
      return fact !== undefined;
    case 'is_not_set':
      return fact === undefined;
    case 'in':
      return Array.isArray(leaf.value) && leaf.value.includes(fact);
    case 'not_in':
      return Array.isArray(leaf.value) && fact !== undefined && !leaf.value.includes(fact);
    case 'eq':
      return fact === leaf.value;
    case 'ne':
      return fact !== undefined && fact !== leaf.value;
    default: {
      if (typeof fact !== typeof leaf.value || fact === undefined) return false;
      const a = fact as number | string;
      const b = leaf.value as number | string;
      return leaf.op === 'gt' ? a > b : leaf.op === 'gte' ? a >= b : leaf.op === 'lt' ? a < b : a <= b;
    }
  }
}

/** Nobody with this id, or he is no active user any more. */
const isActiveMember = (db: ApprovalsDb, id: string) => db.members.find((member) => member.membership_id === id)?.status === 'ACTIVE';

/** A path as the server sends it: with everybody its steps name, each once. */
function chainView(db: ApprovalsDb, chain: StoredChain): Chain {
  const after_actions = chain.after_actions ?? [];
  const inSteps = chain.steps.flatMap((step) => [step.membership_id, step.reassign_to_membership_id]);
  const ids = new Set([...inSteps, ...after_actions.flatMap((action) => action.to.membership_ids ?? [])].filter((id) => typeof id === 'string'));
  return { ...chain, after_actions, people: [...ids].map((id) => ({ membership_id: id, active: isActiveMember(db, id), person: mockPersonOf(id) })) };
}

/** Who gets a step. With a `reason` nobody was found for it, and it goes to the HR admin role. */
interface Resolution {
  membershipId: string | null;
  person: EmployeeRef | null;
  roleCode: string | null;
  reason: 'no_department_head' | 'no_actor' | 'chosen_person_left' | null;
}

function resolveStep(db: ApprovalsDb, spec: StepSpec, subjectRef: string, requester: string): Resolution {
  const person = (id: string | null): Resolution => ({ membershipId: id, person: mockPersonOf(id), roleCode: null, reason: null });
  switch (spec.actor) {
    case 'PERSON':
      return spec.membership_id && !isActiveMember(db, spec.membership_id)
        ? { ...person(null), roleCode: 'hr_admin', reason: 'chosen_person_left' }
        : person(spec.membership_id ?? null);
    case 'ROLE':
      return { ...person(null), roleCode: spec.role_code ?? null };
    case 'DEPARTMENT_HEAD': {
      const head = db.departmentHead?.(subjectRef, requester);
      return head
        ? { membershipId: head.membershipId, person: head.employee, roleCode: null, reason: null }
        : { ...person(null), roleCode: 'hr_admin', reason: 'no_department_head' };
    }
    case 'MAIN_DEPARTMENT_HEAD':
    case 'BRANCH_MANAGER':
    case 'AREA_MANAGER':
    case 'BUSINESS_UNIT_MANAGER':
    case 'GROUP_MANAGER': {
      // T-0236: only that one head; nobody (or a party to the request) → `no_actor`.
      const head = db.headOf?.(spec.actor, subjectRef, requester);
      return head
        ? { membershipId: head.membershipId, person: head.employee, roleCode: null, reason: null }
        : { ...person(null), roleCode: 'hr_admin', reason: 'no_actor' };
    }
    default:
      return person(MOCK_MANAGER);
  }
}

/** A step nobody was found for is passed over when it says so, but never the last one. */
function isPassedOver(steps: readonly StepSpec[], index: number, resolution: Resolution): boolean {
  return resolution.reason !== null && index < steps.length - 1 && steps[index]!.if_no_actor === 'SKIP';
}

/** Opens the first step from `from` that gets an approver, with the history lines the server writes. */
function activate(db: ApprovalsDb, request: MockRequest, from: number, at: string) {
  const resolve = (step: number) => resolveStep(db, request.steps[step - 1]!, request.subject_ref, request.requester_membership_id);
  let step = from;
  let resolution = resolve(step);
  while (isPassedOver(request.steps, step - 1, resolution)) {
    addHistory(db, request, 'SKIP', null, at, { step, reason: resolution.reason });
    step += 1;
    resolution = resolve(step);
  }
  if (resolution.reason) {
    addHistory(db, request, 'ESCALATE', null, at, { step, reason: resolution.reason, to_role_code: resolution.roleCode });
  }
  const spec = request.steps[step - 1]!;
  request.current_step = step;
  request.activation += 1;
  assignMock(request, resolution.membershipId, resolution.person);
  request.assignee_role_code = resolution.roleCode;
  request.step_due_at = spec.sla_days > 0 ? new Date(Date.parse(at) + spec.sla_days * 86_400_000).toISOString() : null;
}

class MockError extends Error {
  readonly status: number;
  readonly code: string;
  readonly details: Array<{ field: string; code: string }>;
  constructor(status: number, code: string, details: Array<{ field: string; code: string }> = []) {
    super(code);
    this.status = status;
    this.code = code;
    this.details = details;
  }
}

/** Built-in types the server never resubmits (T-0185). */
const SENT_AGAIN_AS_NEW: readonly string[] = ['payroll_run'];

/** The owning module ends a request that waits (T-0262 S3: the roster removed the shift it stood on). No `onClosed`: the module writes its own record. */
export function cancelByModuleMock(db: ApprovalsDb, id: string) {
  const request = db.requests.find((candidate) => candidate.id === id);
  if (!request || (request.status !== 'IN_APPROVAL' && request.status !== 'RETURNED')) return;
  const at = db.now().toISOString();
  addHistory(db, request, 'CANCEL', db.me, at, { reason: 'shift_removed' });
  Object.assign(request, {
    status: 'CANCELLED',
    decided_at: at,
    current_step: null,
    assignee_membership_id: null,
    assignee_role_code: null,
    step_due_at: null,
    activation: request.activation + 1,
  });
}

/** Submits a request into the mock engine (also used by the leave mock, like the real leave → approvals call). */
export function submitMockRequest(db: ApprovalsDb, requester: string, input: SubmitInput, at: string) {
  return submit(db, requester, input, at);
}

interface SeedLoan {
  id: string;
  kind: string;
  principal: number;
  installment_count: number;
  first_month: string;
}

/** A request type of a module, with a copy of the plain chain. */
function addMockType(db: ApprovalsDb, n: number, code: string, module: RequestType['module'], name_ar: string, name_en: string) {
  const type: RequestType = { ...db.types[0]!, id: uuid('1d000000', n), code, module, name_ar, name_en };
  db.types.push(type);
  db.chains.push({ ...db.chains.find((chain) => chain.condition === null)!, id: uuid('2d000000', n), request_type_id: type.id });
}

/** The request type of a reported violation (T-0299). */
export function addReportType(db: ApprovalsDb): void {
  addMockType(db, 4, 'violation_report', 'discipline', 'بلاغ مخالفة', 'Violation report');
}

/** A settlement I sent and the manager rejected (T-0290 W4); the settlement keeps the id of the request. */
export function seedRejectedSettlement(db: ApprovalsDb, settlementId: string, comment: string): string {
  addMockType(db, 3, 'eos_settlement', 'eos', 'تسوية نهاية خدمة', 'End-of-service settlement');
  const request = submit(db, MOCK_ME, { request_type_code: 'eos_settlement', entity_ref: settlementId, facts: asApiObject({}) }, '2026-12-09T09:00:00Z');
  addHistory(db, request, 'REJECT', MOCK_MANAGER, '2026-12-10T08:30:00Z', { comment });
  Object.assign(request, { status: 'REJECTED', decided_at: '2026-12-10T08:30:00Z', current_step: null, assignee_membership_id: null, assignee_role_code: null, step_due_at: null, activation: request.activation + 1 });
  return request.id;
}

/**
 * Requests HR sent for the colleague, waiting for me (T-0194): a loan, the same loan as requests before T-0194
 * stored it (no `first_month` in its facts), and a letter.
 */
export function seedOnBehalf(db: ApprovalsDb, { loan, letter }: { loan: SeedLoan; letter: { id: string; letter_type: string; language: string } }) {
  addMockType(db, 1, 'loan', 'loans', 'طلب سلفة', 'Loan request');
  addMockType(db, 2, 'letter', 'letters', 'طلب خطاب', 'Letter request');
  const send = (code: string, entity_ref: string, facts: Record<string, unknown>, at: string) => {
    const request = submit(db, MOCK_HR, { request_type_code: code, subject_ref: mockPersonOf(MOCK_COLLEAGUE)!.id, entity_ref, facts: asApiObject(facts) }, at);
    assignMock(request, MOCK_ME);
    return request;
  };
  const { id, first_month, ...terms } = loan;
  const facts = { kind: terms.kind, principal: terms.principal, installment_count: terms.installment_count };
  return {
    loan: send('loan', id, { ...facts, first_month }, '2026-12-10T09:00:00Z'),
    oldLoan: send('loan', id, facts, '2026-12-09T09:00:00Z'),
    letter: send('letter', letter.id, { letter_type: letter.letter_type, language: letter.language }, '2026-12-10T10:00:00Z'),
  };
}

/** The request behind a loan that is repaid already (T-0279 S2): who asked and who approved it. After {@link seedOnBehalf}. */
export function seedApprovedLoanRequest(db: ApprovalsDb, { id, employee_id, kind, principal, installment_count, first_month }: SeedLoan & { employee_id: string }) {
  const request = submit(db, MOCK_HR, { request_type_code: 'loan', subject_ref: employee_id, entity_ref: id, facts: asApiObject({ kind, principal, installment_count, first_month }) }, '2026-12-01T07:00:00Z');
  Object.assign(request, { status: 'APPROVED', decided_at: '2026-12-01T09:00:00Z', current_step: null, assignee: null, assignee_membership_id: null });
  addHistory(db, request, 'APPROVE', MOCK_ME, '2026-12-01T09:00:00Z');
  return request;
}

/** Connects the file store; the files of a sent request change only with its answers. */
export function linkRequestFiles(db: ApprovalsDb, files: FilesDb) {
  db.files = files;
  files.modules.approval_request = (_id, action) => (action === 'open' || action === 'check' ? null : { status: 403 });
}

/** Puts a file field on a published company type (demo, tests). */
export function seedFileField(db: ApprovalsDb, code: string, field: Partial<FormField> = {}): FormField {
  const type = db.types.find((candidate) => candidate.code === code)!;
  const form = latestPublished(db.forms[type.id])!;
  const added: FormField = { key: 'f90', field_type: 'ATTACHMENT', label_ar: 'المستند المؤيد', label_en: 'Supporting paper', required: true, max_files: 2, ...field };
  form.fields = [...form.fields, added];
  return added;
}

/** The files named in the answers go with the request; 400 on the field of one that cannot. */
function takeAnswerFiles(db: ApprovalsDb, requestId: string, fields: readonly FormField[], answers: Record<string, unknown> | null) {
  if (!db.files) return;
  const named = fields
    .filter((field) => field.field_type === 'ATTACHMENT')
    .flatMap((field) => ((answers?.[field.key!] ?? []) as string[]).map((id) => ({ key: field.key!, id })));
  const refused = takeFiles(db.files, 'approval_request', requestId, named.map(({ id }) => id));
  if (refused.length > 0) {
    throw new MockError(400, 'VALIDATION_FAILED', refused.map(({ id, code }) => ({ field: `answers.${named.find((one) => one.id === id)!.key}`, code })));
  }
}

function submit(db: ApprovalsDb, requester: string, input: SubmitInput, at: string) {
  const type = db.types.find((candidate) => candidate.code === input.request_type_code);
  if (!type || !type.enabled || type.lifecycle !== 'PUBLISHED') {
    throw new MockError(422, 'VALIDATION_FAILED', [{ field: 'request_type_code', code: 'NOT_FOUND' }]);
  }
  const form = latestPublished(db.forms[type.id]);
  const answers = (input.answers ?? null) as Record<string, unknown> | null;
  const subjectEmployee = input.subject_ref ?? mockPersonOf(requester)?.id ?? null;
  if (form || answers) {
    if (!eligible(type.audience, subjectEmployee)) throw new MockError(403, 'FORBIDDEN', [{ field: 'subject_ref', code: 'NOT_ELIGIBLE' }]);
    if (limitOf(db, type, subjectEmployee).reached) throw new MockError(409, 'CONFLICT', [{ field: 'request_type_code', code: 'LIMIT_REACHED' }]);
    const errors = answerErrors(form?.fields ?? [], answers ?? {}, at.slice(0, 10));
    if (errors.length > 0) throw new MockError(422, 'VALIDATION_FAILED', errors);
  }
  const facts = form ? factsFromAnswers(form.fields, answers ?? {}, at.slice(0, 10)) : ((input.facts ?? {}) as Record<string, unknown>);
  const chain = db.chains
    .filter((candidate) => candidate.request_type_id === type.id && candidate.active)
    .sort((a, b) => b.priority - a.priority)
    .find((candidate) => matches(candidate.condition, facts));
  if (!chain) throw new MockError(422, 'VALIDATION_FAILED', [{ field: 'request_type_code', code: 'NO_MATCHING_CHAIN' }]);
  const request: MockRequest = {
    id: next(db, '40000000'),
    request_type_id: type.id,
    request_type_code: type.code,
    requester_membership_id: requester,
    subject_ref: input.subject_ref ?? requester,
    entity_ref: input.entity_ref ?? null,
    facts: asApiObject(facts),
    status: 'IN_APPROVAL',
    round: 1,
    chain_id: chain.id,
    chain_version: chain.version,
    current_step: 1,
    assignee_membership_id: null,
    assignee_role_code: null,
    requester: mockPersonOf(requester),
    subject: mockPersonOf(input.subject_ref ?? requester) ?? personByEmployeeId(input.subject_ref),
    assignee: null,
    form_version: form?.version ?? null,
    answers: form ? (answers ?? {}) : null,
    form_fields: form?.fields ?? [],
    activation: 0,
    step_due_at: null,
    submitted_at: at,
    decided_at: null,
    steps: chain.steps.map((step) => ({ ...step })),
  };
  takeAnswerFiles(db, request.id, request.form_fields ?? [], answers);
  addHistory(db, request, 'SUBMIT', requester, at);
  activate(db, request, 1, at);
  db.requests.push(request);
  return request;
}

function decide(db: ApprovalsDb, request: ApprovalsDb['requests'][number], actor: string, input: DecisionInput, at: string, place: Partial<HistoryEntry> = {}) {
  if (request.requester_membership_id === actor) throw new MockError(403, 'FORBIDDEN');
  if (request.status !== 'IN_APPROVAL' || input.activation !== request.activation) throw new MockError(409, 'CONFLICT');
  const problem = input.decision === 'APPROVE' ? refusalFor(db, request) : null;
  if (problem) throw new MockError(409, 'CONFLICT', [{ field: problem.field, code: problem.code }]);
  const amount = input.decision === 'APPROVE' && request.current_step === request.steps.length ? db.amountOf?.(request) : undefined;
  if (amount !== undefined && amount !== (input.seen_amount ?? null)) throw new MockError(409, 'CONFLICT', [{ field: 'seen_amount', code: 'AMOUNT_CHANGED' }]);
  addHistory(db, request, input.decision, actor, at, { comment: input.comment ?? null, ...place });
  if (input.decision === 'APPROVE' && request.current_step! < request.steps.length) {
    activate(db, request, request.current_step! + 1, at);
    return request;
  }
  request.status = input.decision === 'APPROVE' ? 'APPROVED' : input.decision === 'REJECT' ? 'REJECTED' : 'RETURNED';
  request.decided_at = input.decision === 'RETURN' ? null : at;
  request.activation += 1;
  if (request.status !== 'RETURNED') request.current_step = null;
  assignMock(request, null);
  request.assignee_role_code = null;
  request.step_due_at = null;
  db.onClosed?.(request);
  return request;
}

function errorBody(status: number, code: string, details: Array<{ field: string; code: string }> = []) {
  return HttpResponse.json(
    { error: { code, message: code, request_id: '0b8e6f5c-1d2a-4c3b-9e8f-7a6b5c4d3e2f', details } },
    { status },
  );
}

function page<T>(items: T[], url: URL) {
  const limit = Math.min(Number(url.searchParams.get('limit') ?? 50) || 50, 200);
  const offset = Number(url.searchParams.get('cursor') ?? 0) || 0;
  const has_more = offset + limit < items.length;
  return { items: items.slice(offset, offset + limit), page: { has_more, next_cursor: has_more ? String(offset + limit) : null } };
}

/** Why the one it waits for may not approve it (`stand_in::approve_refusal`); a list asks the rules about people only. */
function refusalFor(db: ApprovalsDb, request: MockRequest, listed = false): ApprovalRequest['approve_refusal'] {
  const person = db.refused?.[request.id];
  if (person || listed) return person ?? null;
  const problem = request.status === 'IN_APPROVAL' && request.current_step === request.steps.length ? db.lastApproval?.(request) : null;
  return problem ? { ...problem, message: 'mock', next: 'REASON_FIRST' } : null;
}

function summary(request: ApprovalsDb['requests'][number]): ApprovalRequest {
  const copy: Partial<ApprovalsDb['requests'][number]> = { ...request };
  delete copy.steps;
  delete copy.answers;
  delete copy.form_fields;
  return copy as ApprovalRequest;
}

/** Saudi days (UTC+3), like the server's. */
const saudiDay = (instant: string) => new Date(Date.parse(instant) + 3 * 3_600_000).toISOString().slice(0, 10);

/** When it was last reminded about, and whether the reader may press «remind» now. */
function reminderOf(db: ApprovalsDb, request: MockRequest) {
  const last = db.reminded?.[request.id] ?? null;
  const today = saudiDay(db.now().toISOString());
  const can_remind =
    request.status === 'IN_APPROVAL' &&
    (db.reach?.(request) ?? true) &&
    request.assignee_membership_id !== db.me &&
    (!last || saudiDay(last) !== today);
  return { last_reminded_at: last, can_remind };
}

/** Did he send the request, or is it about him? */
const isParty = (request: MockRequest, membershipId: string) =>
  request.requester_membership_id === membershipId ||
  request.subject_ref === membershipId ||
  (!!request.subject && request.subject.id === mockPersonOf(membershipId)?.id);

/** The waiting request and its approver, for somebody who acts in his place; the server's refusals in its order. */
function standIn(db: ApprovalsDb, request: MockRequest, input: { activation: number; reason: string }) {
  const length = [...input.reason.trim()].length;
  if (length < 10 || length > 500) throw new MockError(400, 'VALIDATION_FAILED', [{ field: 'reason', code: 'LENGTH' }]);
  if (!db.actsFor) throw new MockError(403, 'FORBIDDEN');
  if (isParty(request, db.me)) throw new MockError(403, 'FORBIDDEN', [{ field: 'member', code: 'OWN_REQUEST' }]);
  if (request.status !== 'IN_APPROVAL' || request.activation !== input.activation) throw new MockError(409, 'CONFLICT');
  const role = request.assignee_role_code;
  const holders = role ? db.members.filter((one) => one.roles.some((held) => held.role_code === role) && !isParty(request, one.membership_id)) : [];
  if (holders.length > 1) throw new MockError(409, 'CONFLICT', [{ field: 'assignee', code: 'SEVERAL_APPROVERS' }]);
  const approver = request.assignee_membership_id ?? holders[0]?.membership_id ?? null;
  if (approver === db.me) throw new MockError(409, 'CONFLICT', [{ field: 'assignee', code: 'WAITS_FOR_YOU' }]);
  return approver;
}

/** Nobody decides his own request, two steps of a round, or a payroll run he prepared. */
function mayTakeStep(db: ApprovalsDb, request: MockRequest, membershipId: string) {
  const refuse = (code: string) => new MockError(409, 'CONFLICT', [{ field: 'member', code }]);
  if (isParty(request, membershipId)) throw refuse('OWN_REQUEST');
  const round = db.history.filter((entry) => entry.request_id === request.id && entry.round === request.round);
  if (round.some((entry) => entry.event === 'APPROVE' && entry.actor_membership_id === membershipId)) throw refuse('DECIDES_TWICE');
  const later = request.steps.slice(request.current_step ?? 0).map((step) => resolveStep(db, step, request.subject_ref, request.requester_membership_id));
  if (later.some((step) => step.membershipId === membershipId)) throw refuse('LATER_STEP');
  if (request.request_type_code === 'payroll_run' && db.prepared?.includes(membershipId)) throw refuse('PREPARED_THE_RUN');
}

/** Is the waiting step the reader's: assigned to him, delegated to him today, or to a role he holds? Never the requester's or the subject's. */
/** The requester, unless the type forbids it, or whoever may cancel any request. */
function canCancel(db: ApprovalsDb, request: MockRequest): boolean {
  if (request.status !== 'IN_APPROVAL' && request.status !== 'RETURNED') return false;
  const type = db.types.find((one) => one.id === request.request_type_id);
  return !!db.cancelsAny || (request.requester_membership_id === db.me && type?.requester_can_cancel !== false);
}

function canResubmit(db: ApprovalsDb, request: MockRequest): boolean {
  const type = db.types.find((one) => one.id === request.request_type_id);
  return request.status === 'RETURNED' && request.requester_membership_id === db.me && !SENT_AGAIN_AS_NEW.includes(request.request_type_code) && !!type?.enabled;
}

function canDecide(db: ApprovalsDb, request: MockRequest): boolean {
  const me = mockPersonOf(db.me);
  if (request.status !== 'IN_APPROVAL' || request.requester_membership_id === db.me) return false;
  if (request.subject_ref === db.me || (me && request.subject?.id === me.id)) return false;
  const assigned = request.assignee_membership_id;
  if (assigned === db.me) return true;
  const today = saudiDay(db.now().toISOString());
  if (assigned) {
    return db.delegations.some(
      (one) =>
        one.from_membership_id === assigned &&
        one.to_membership_id === db.me &&
        !one.revoked_at &&
        (!one.request_type_id || one.request_type_id === request.request_type_id) &&
        one.starts_on <= today &&
        today <= one.ends_on,
    );
  }
  const roles = db.members.find((one) => one.membership_id === db.me)?.roles ?? [];
  return roles.some((one) => one.role_code === request.assignee_role_code);
}

/** The requests in reach that fit the query, newest first: the rows of the list and of the Excel file. */
export function overviewRows(db: ApprovalsDb, url: URL): RequestOverviewItem[] {
  const ask = (name: string) => url.searchParams.get(name);
  const q = ask('q')?.trim().toLowerCase();
  const now = db.now().toISOString();
  const from = ask('from');
  const to = ask('to');
  if (from && to && from > to) throw new MockError(400, 'VALIDATION_FAILED', [{ field: 'from', code: 'AFTER_TO' }]);
  const late = (request: MockRequest) => request.status === 'IN_APPROVAL' && !!request.step_due_at && request.step_due_at < now;
  return db.requests
    .filter((request) => db.reach?.(request) ?? true)
    .filter((request) => {
      const person = request.subject;
      const named = [person?.full_name_ar, person?.full_name_en, person?.employee_code].some((text) => text?.toLowerCase().includes(q ?? ''));
      return (
        (!q || named) &&
        (!ask('request_type_code') || request.request_type_code === ask('request_type_code')) &&
        (!ask('status') || request.status === ask('status')) &&
        (ask('overdue') !== 'true' || late(request)) &&
        (!from || saudiDay(request.submitted_at) >= from) &&
        (!to || saudiDay(request.submitted_at) <= to)
      );
    })
    .sort((a, b) => b.submitted_at.localeCompare(a.submitted_at))
    .map((request) => {
      const type = db.types.find((candidate) => candidate.id === request.request_type_id);
      const role = db.roles.find((candidate) => candidate.code === request.assignee_role_code);
      const waits = request.status === 'IN_APPROVAL';
      return {
        id: request.id,
        request_type_code: request.request_type_code,
        request_type_name_ar: type?.name_ar ?? request.request_type_code,
        request_type_name_en: type?.name_en ?? request.request_type_code,
        subject: request.request_type_code === 'payroll_run' ? null : request.subject,
        requester: request.requester,
        status: request.status,
        submitted_at: request.submitted_at,
        decided_at: request.decided_at,
        current_step: request.current_step,
        step_count: request.steps.length,
        assignee: request.assignee,
        assignee_membership_id: request.assignee_membership_id,
        assignee_role_code: request.assignee_role_code,
        assignee_role_name_ar: role?.name_ar ?? null,
        assignee_role_name_en: role?.name_en ?? null,
        waiting_since: waits ? (db.history.findLast((entry) => entry.request_id === request.id && entry.event !== 'REMIND')?.occurred_at ?? request.submitted_at) : null,
        step_due_at: request.step_due_at,
        overdue: late(request),
        ...(request.taken_back_at ? { taken_back_at: request.taken_back_at } : {}),
        ...reminderOf(db, request),
      };
    });
}

/** Runs a handler body, turning a thrown `MockError` into the contract error response. */
async function guard(run: () => Response | Promise<Response>): Promise<Response> {
  try {
    return await run();
  } catch (error) {
    if (error instanceof MockError) return errorBody(error.status, error.code, error.details);
    throw error;
  }
}

const CODE_PATTERN = /^[a-z][a-z0-9_.]{0,62}$/;

// ---------------------------------------------------------------------------------------------
// Request designer (T-0147): seed types, counts, limits, and the designer / picker / dry-run handlers.

const HR_STEP: StepSpec = { actor: 'ROLE', role_code: 'hr_admin', sla_days: 3, on_timeout: 'ESCALATE' };

function personByEmployeeId(id: string | null | undefined): EmployeeRef | null {
  return (id && Object.values(MOCK_PEOPLE).find((person) => person.id === id)) || null;
}

/** The list fields the server computes: published version, draft flag, field and path counts. */
function withCounts(db: ApprovalsDb, type: RequestType): RequestType {
  const forms = db.forms[type.id];
  const published = latestPublished(forms);
  return {
    ...type,
    published_form_version: published?.version ?? null,
    // Fields stored on a built-in type are not in use (T-0236).
    takes_fields: !type.module,
    has_draft_form: !type.module && !!forms?.draft,
    fields_count: type.module ? 0 : (published?.fields.length ?? 0),
    chains_count: db.chains.filter((chain) => chain.request_type_id === type.id && chain.active).length,
  };
}

/** The submit limit for one employee now: reached, and the first allowed day for "every N days". */
function limitOf(db: ApprovalsDb, type: RequestType, employeeId: string | null): { reached: boolean; next: string | null } {
  const limit = type.submit_limit;
  if (!limit || limit.kind === 'NONE') return { reached: false, next: null };
  const theirs = db.requests.filter((request) => request.request_type_id === type.id && (request.subject?.id ?? null) === employeeId);
  if (limit.kind === 'ONE_OPEN') {
    return { reached: theirs.some((request) => request.status === 'IN_APPROVAL' || request.status === 'RETURNED'), next: null };
  }
  const last = theirs.map((request) => request.submitted_at).sort().at(-1);
  if (!last) return { reached: false, next: null };
  const nextDay = new Date(Date.parse(`${last.slice(0, 10)}T00:00:00Z`) + (limit.days ?? 30) * 86_400_000).toISOString().slice(0, 10);
  const today = db.now().toISOString().slice(0, 10);
  return today < nextDay ? { reached: true, next: nextDay } : { reached: false, next: null };
}

function seedType(
  db: ApprovalsDb,
  n: number,
  names: [string, string],
  template: Parameters<typeof templateOf>[0],
  { published = true, extra = {} }: { published?: boolean; extra?: Partial<RequestType> } = {},
) {
  const T = templateOf(template);
  const type: RequestType = {
    ...MOCK_TYPE_DEFAULTS,
    id: uuid('1a000000', n),
    code: `c_seed000${n}`,
    name_ar: names[0],
    name_en: names[1],
    module: null,
    enabled: true,
    submit_mode: 'BOTH',
    category: T.category,
    lifecycle: published ? 'PUBLISHED' : 'DRAFT',
    created_at: T0,
    updated_at: T0,
    ...extra,
  };
  db.types.push(type);
  const forms = emptyForms();
  db.forms[type.id] = forms;
  const fields = assignKeys(forms, T.fields);
  if (published) forms.published.push({ version: 1, fields, published_at: T0 });
  else forms.draft = fields;
  T.chains.forEach((chain, index) =>
    db.chains.push({
      id: uuid('2a000000', n * 10 + index),
      request_type_id: type.id,
      name: chain.name,
      priority: chain.priority,
      condition: chain.condition ? asApiObject(chain.condition) : null,
      steps: chain.steps.map((step) => ({ ...step })),
      active: true,
      version: 1,
      created_at: T0,
      updated_at: T0,
    }),
  );
}

/** Company-defined types for the designer and the picker: two published, one draft (synthetic). */
function seedDesignerTypes(db: ApprovalsDb) {
  seedType(db, 1, ['طلب عام للموارد البشرية', 'General HR request'], 'GENERAL_HR', {
    extra: { description_ar: 'لأي طلب غير مدرج في القائمة.', description_en: 'For any request not in the list.' },
  });
  seedType(db, 2, ['طلب تعويض مصروف', 'Expense claim'], 'EXPENSE_CLAIM', {
    extra: { submit_limit: { kind: 'EVERY_N_DAYS', days: 30 }, reference_prefix: 'EXP' },
  });
  seedType(db, 3, ['طلب تغيير دوام', 'Shift change request'], 'SHIFT_CHANGE', { published: false });
}

function dryRunSteps(db: ApprovalsDb, steps: readonly StepSpec[], subjectRef: string, money = false) {
  // After a rejection by the system no further step is listed (like the server, T-0236).
  const rejectedAt = steps.findIndex((step) => step.actor === 'AUTO_REJECT');
  const listed = rejectedAt < 0 ? steps : steps.slice(0, rejectedAt + 1);
  return listed.map((step, index) => {
    const base = { actor: step.actor, role_code: step.role_code ?? null, manager_level: step.manager_level ?? null };
    if (isAutomaticActor(step.actor)) {
      // The system never approves money: that step goes to the HR admin instead.
      const held = step.actor === 'AUTO_APPROVE' && money;
      const reason = held ? 'auto_held' : step.actor === 'AUTO_APPROVE' ? 'auto_approved' : 'auto_rejected';
      return { ...base, assignee_membership_id: null, assignee_role_code: held ? 'hr_admin' : null, fallback_reason: reason, assignee: null };
    }
    const resolution = resolveStep(db, step, subjectRef, db.me);
    const skipped = isPassedOver(steps, index, resolution);
    return {
      ...base,
      assignee_membership_id: resolution.membershipId,
      assignee_role_code: skipped ? null : resolution.roleCode,
      fallback_reason: skipped ? 'skipped' : resolution.reason,
      assignee: resolution.person,
    };
  });
}

/** A new or changed path condition is held against the facts of its type (T-0236 A2). */
function checkCondition(db: ApprovalsDb, typeId: string, condition: unknown) {
  const type = db.types.find((candidate) => candidate.id === typeId);
  const problems = type ? conditionProblems(type, condition) : [];
  if (problems.length > 0) throw new MockError(400, 'VALIDATION_FAILED', problems);
}

/** `approvals::money::problems_of`, and a named person who can take no step: what the server refuses in the steps of a path. */
function stepProblems(db: ApprovalsDb, typeId: string, steps: readonly StepSpec[]) {
  const type = db.types.find((candidate) => candidate.id === typeId);
  const forms = type && db.forms[type.id];
  const rules = type ? stepRules(type, [...(forms?.draft ?? []), ...(forms?.published.at(-1)?.fields ?? [])]) : FREE_STEPS;
  const problems = steps.flatMap((step, index) => {
    const at = (field: string, code: string) => ({ field: `steps[${index}].${field}`, code });
    const refused = isAutomaticActor(step.actor) ? null : silenceRefused(step.on_timeout, noPersonAfter(steps, index), rules);
    const gone = (id: string | null | undefined) => !!id && !isActiveMember(db, id);
    return [
      ...(actorChoices(rules).includes(step.actor) ? [] : [at('actor', 'NOT_ALLOWED_FOR_MONEY')]),
      ...(refused ? [at('on_timeout', refused === 'last' ? 'NOT_ON_LAST_STEP' : 'NOT_ALLOWED_FOR_MONEY')] : []),
      ...(gone(step.membership_id) ? [at('membership_id', 'NOT_FOUND')] : []),
      ...(gone(step.reassign_to_membership_id) ? [at('reassign_to_membership_id', 'NOT_FOUND')] : []),
    ];
  });
  if (problems.length > 0) throw new MockError(400, 'VALIDATION_FAILED', problems);
}

/** `after_actions::problems_of`, and somebody named who is no active user. Texts are kept trimmed. */
function checkedActions(db: ApprovalsDb, actions: readonly AfterAction[]): AfterAction[] {
  if (actions.length > MAX_ACTIONS) throw new MockError(400, 'VALIDATION_FAILED', [{ field: 'after_actions', code: 'TOO_MANY' }]);
  const problems = actions.flatMap((action, index) => [
    ...(tellsSomebody(actionValues(action)) ? [] : [{ field: `after_actions[${index}].to`, code: 'REQUIRED' }]),
    ...(action.to.membership_ids ?? []).flatMap((id, at) => (isActiveMember(db, id) ? [] : [{ field: `after_actions[${index}].to.membership_ids[${at}]`, code: 'NOT_FOUND' }])),
  ]);
  if (problems.length > 0) throw new MockError(400, 'VALIDATION_FAILED', problems);
  return actions.map((action) => ({ ...action, text_ar: action.text_ar?.trim() || null, text_en: action.text_en?.trim() || null }));
}

function createDesignerHandlers(db: ApprovalsDb): RequestHandler[] {
  const at = () => db.now().toISOString();
  const today = () => at().slice(0, 10);
  const typeOf = (id: unknown) => {
    const type = db.types.find((candidate) => candidate.id === id);
    if (!type) throw new MockError(404, 'NOT_FOUND');
    return type;
  };
  const formsOf = (type: RequestType) => (db.forms[type.id] ??= emptyForms());
  const myEmployee = () => mockPersonOf(db.me)?.id ?? null;
  const draftForm = (type: RequestType) => {
    const forms = formsOf(type);
    const published = latestPublished(forms);
    return {
      request_type_id: type.id,
      version: (published?.version ?? 0) + 1,
      status: 'DRAFT' as const,
      fields: forms.draft ?? published?.fields ?? [],
      published_at: null,
      updated_at: forms.draftUpdatedAt,
    };
  };
  return [
    http.get('*/v1/approvals/request-types/available', ({ request }) =>
      guard(() => {
        const subject = new URL(request.url).searchParams.get('subject_employee_id') || myEmployee();
        const items = db.types
          .filter((type) => type.enabled && type.lifecycle === 'PUBLISHED' && eligible(type.audience, subject))
          .map((type) => {
            const form = latestPublished(db.forms[type.id]);
            const limit = limitOf(db, type, subject);
            return {
              id: type.id,
              code: type.code,
              name_ar: type.name_ar,
              name_en: type.name_en,
              module: type.module ?? null,
              category: type.category,
              description_ar: type.description_ar,
              description_en: type.description_en,
              submit_mode: type.submit_mode,
              form_version: form?.version ?? null,
              fields: type.module ? [] : (form?.fields ?? []),
              limit_reached: limit.reached,
              next_allowed_on: limit.next,
            };
          });
        return HttpResponse.json({ items, page: { has_more: false, next_cursor: null } });
      }),
    ),
    http.get('*/v1/approvals/request-types/:id/form', ({ request, params }) =>
      guard(() => {
        const type = typeOf(params.id);
        const version = new URL(request.url).searchParams.get('version') ?? 'draft';
        if (version === 'draft') return HttpResponse.json(draftForm(type));
        const forms = formsOf(type);
        const row = version === 'published' ? latestPublished(forms) : forms.published.find((candidate) => candidate.version === Number(version));
        if (!row) throw new MockError(404, 'NOT_FOUND');
        return HttpResponse.json({
          request_type_id: type.id,
          version: row.version,
          status: 'PUBLISHED',
          fields: row.fields,
          published_at: row.published_at,
          updated_at: row.published_at,
        });
      }),
    ),
    http.put('*/v1/approvals/request-types/:id/form', async ({ request, params }) =>
      guard(async () => {
        const type = typeOf(params.id);
        if (type.module) throw new MockError(400, 'VALIDATION_FAILED', [{ field: 'fields', code: 'NOT_ALLOWED' }]);
        const forms = formsOf(type);
        const input = (await request.json()) as { fields: FormField[] };
        const current = forms.draft ?? latestPublished(forms)?.fields ?? [];
        const removed = current.filter((field) => !input.fields.some((candidate) => candidate.key === field.key));
        const used = db.chains.filter(
          (chain) => chain.request_type_id === type.id && removed.some((field) => JSON.stringify(chain.condition ?? {}).includes(`request.${field.key}"`)),
        );
        if (used.length > 0) throw new MockError(409, 'CONFLICT', [{ field: 'fields', code: 'USED_IN_CONDITION' }]);
        let fields: FormField[];
        try {
          fields = assignKeys(forms, input.fields);
        } catch (error) {
          if (error instanceof FieldIssue) throw new MockError(422, 'VALIDATION_FAILED', [{ field: error.field, code: error.code }]);
          throw error;
        }
        forms.draft = fields;
        forms.draftUpdatedAt = at();
        return HttpResponse.json(draftForm(type));
      }),
    ),
    http.delete('*/v1/approvals/request-types/:id/form', ({ params }) =>
      guard(() => {
        const forms = formsOf(typeOf(params.id));
        forms.draft = null;
        forms.draftUpdatedAt = null;
        return new HttpResponse(null, { status: 204 });
      }),
    ),
    http.delete('*/v1/approvals/request-types/:id', ({ params }) =>
      guard(() => {
        const type = typeOf(params.id);
        if (type.module || type.lifecycle !== 'DRAFT' || latestPublished(db.forms[type.id])) throw new MockError(409, 'CONFLICT');
        db.types = db.types.filter((candidate) => candidate.id !== type.id);
        db.chains = db.chains.filter((chain) => chain.request_type_id !== type.id);
        delete db.forms[type.id];
        return new HttpResponse(null, { status: 204 });
      }),
    ),
    http.put('*/v1/approvals/request-types/:id/audience', async ({ request, params }) =>
      guard(async () => {
        const type = typeOf(params.id);
        const audience = (await request.json()) as RequestType['audience'];
        const groups = audience.group_ids ?? [];
        if (groups.length > 20) throw new MockError(400, 'VALIDATION_FAILED', [{ field: 'group_ids', code: 'TOO_MANY' }]);
        const known = db.groupIds?.();
        const missing = known ? groups.flatMap((id, i) => (known.includes(id) ? [] : [{ field: `group_ids[${i}]`, code: 'NOT_FOUND' }])) : [];
        if (missing.length > 0) throw new MockError(400, 'VALIDATION_FAILED', missing);
        // An audience without groups is stored without the key (like the server).
        if (groups.length === 0) delete audience.group_ids;
        type.audience = audience;
        type.updated_at = at();
        return HttpResponse.json(withCounts(db, type));
      }),
    ),
    http.post('*/v1/approvals/request-types/:id/audience/preview', async ({ request, params }) =>
      guard(async () => {
        typeOf(params.id);
        const audience = (await request.json()) as RequestType['audience'];
        const sample = [...(audience.include ?? []), ...Object.values(MOCK_PEOPLE).map((person) => person.id)]
          .filter((id, index, all) => all.indexOf(id) === index && !(audience.exclude ?? []).includes(id))
          .slice(0, 20);
        return HttpResponse.json({ count: audienceCount(audience), sample });
      }),
    ),
    http.put('*/v1/approvals/request-types/:id/after-approval', async ({ request, params }) =>
      guard(async () => {
        const type = typeOf(params.id);
        type.after_approval = (await request.json()) as RequestType['after_approval'];
        type.updated_at = at();
        return HttpResponse.json(withCounts(db, type));
      }),
    ),
    http.post('*/v1/approvals/request-types/:id/publish/check', ({ params }) =>
      guard(() => {
        const type = typeOf(params.id);
        const chains = db.chains.filter((chain) => chain.request_type_id === type.id);
        return HttpResponse.json(publishCheck(type, formsOf(type), chains, audienceCount(type.audience)));
      }),
    ),
    http.post('*/v1/approvals/request-types/:id/publish', async ({ request, params }) =>
      guard(async () => {
        const type = typeOf(params.id);
        const forms = formsOf(type);
        const chains = db.chains.filter((chain) => chain.request_type_id === type.id);
        const check = publishCheck(type, forms, chains, audienceCount(type.audience));
        const input = (await request.json()) as { expected_draft_version: number };
        if (input.expected_draft_version !== check.next_version) throw new MockError(409, 'CONFLICT', [{ field: 'expected_draft_version', code: 'STALE' }]);
        if (check.errors.length > 0) throw new MockError(422, 'VALIDATION_FAILED', check.errors.map((issue) => ({ field: issue.path, code: issue.code })));
        forms.published.push({ version: check.next_version, fields: forms.draft ?? latestPublished(forms)?.fields ?? [], published_at: at() });
        forms.draft = null;
        forms.draftUpdatedAt = null;
        type.lifecycle = 'PUBLISHED';
        type.updated_at = at();
        return HttpResponse.json(withCounts(db, type));
      }),
    ),
    http.post('*/v1/approvals/requests/dry-run', async ({ request }) =>
      guard(async () => {
        const input = (await request.json()) as { request_type_id: string; subject_employee_id?: string | null; answers?: Record<string, unknown> | null; use_draft?: boolean };
        const type = typeOf(input.request_type_id);
        const forms = formsOf(type);
        const stored = input.use_draft ? (forms.draft ?? latestPublished(forms)?.fields ?? []) : (latestPublished(forms)?.fields ?? []);
        const fields = type.module ? [] : stored;
        const answers = input.answers ?? {};
        const subject = input.subject_employee_id ?? myEmployee();
        const facts = factsFromAnswers(fields, answers, today());
        const chain = db.chains
          .filter((candidate) => candidate.request_type_id === type.id && candidate.active)
          .sort((a, b) => b.priority - a.priority)
          .find((candidate) => matches(candidate.condition, facts));
        const limit = limitOf(db, type, subject);
        return HttpResponse.json({
          eligible: eligible(type.audience, subject),
          limit_reached: limit.reached,
          next_allowed_on: limit.next,
          chain_id: chain?.id ?? null,
          chain_name: chain?.name ?? null,
          steps: dryRunSteps(db, chain?.steps ?? [HR_STEP], input.subject_employee_id ?? db.me, stepRules(type).person),
          answer_errors: answerErrors(fields, answers, today()),
        });
      }),
    ),
  ];
}


export function createApprovalsHandlers(db: ApprovalsDb = createApprovalsDb()): RequestHandler[] {
  const at = () => db.now().toISOString();
  const find = (id: string | readonly string[] | undefined) => {
    const request = db.requests.find((candidate) => candidate.id === id);
    if (!request) throw new MockError(404, 'NOT_FOUND');
    return request;
  };
  return [
    http.get('*/v1/access/users', ({ request }) => HttpResponse.json(page(db.members, new URL(request.url)))),
    http.get('*/v1/access/roles', () => HttpResponse.json({ roles: db.roles })),

    ...createDesignerHandlers(db),
    http.get('*/v1/approvals/request-types', () =>
      HttpResponse.json({ items: db.types.map((type) => withCounts(db, type)), page: { has_more: false, next_cursor: null } }),
    ),
    http.post('*/v1/approvals/request-types', async ({ request }) =>
      guard(async () => {
        const input = (await request.json()) as RequestTypeInput;
        const designer = !input.code;
        const code = input.code ?? `c_${next(db, '10000000').slice(-8)}`;
        if (!CODE_PATTERN.test(code)) throw new MockError(422, 'VALIDATION_FAILED', [{ field: 'code', code: 'INVALID_VALUE' }]);
        if (db.types.some((type) => type.code === code)) throw new MockError(409, 'CONFLICT', [{ field: 'code', code: 'DUPLICATE' }]);
        if (db.types.some((type) => type.name_ar === input.name_ar)) {
          throw new MockError(409, 'CONFLICT', [{ field: 'name_ar', code: 'DUPLICATE' }]);
        }
        const source = input.copy_from_id ? db.types.find((type) => type.id === input.copy_from_id) : undefined;
        if (input.copy_from_id && !source) throw new MockError(422, 'VALIDATION_FAILED', [{ field: 'copy_from_id', code: 'NOT_FOUND' }]);
        const template = input.template ? templateOf(input.template) : null;
        const type: RequestType = {
          ...MOCK_TYPE_DEFAULTS,
          ...(source
            ? {
                audience: structuredClone(source.audience),
                submit_limit: { ...source.submit_limit },
                requester_can_cancel: source.requester_can_cancel,
                after_approval: structuredClone(source.after_approval),
              }
            : {}),
          id: next(db, '10000000'),
          code,
          name_ar: input.name_ar,
          name_en: input.name_en,
          module: input.module ?? null,
          enabled: input.enabled ?? true,
          submit_mode: input.submit_mode ?? source?.submit_mode ?? 'BOTH',
          category: input.category ?? template?.category ?? source?.category ?? 'PEOPLE',
          description_ar: input.description_ar ?? null,
          description_en: input.description_en ?? null,
          lifecycle: designer ? 'DRAFT' : 'PUBLISHED',
          created_at: at(),
          updated_at: at(),
        };
        db.types.push(type);
        if (designer) {
          const forms = emptyForms();
          db.forms[type.id] = forms;
          const sourceForms = source ? db.forms[source.id] : undefined;
          const fields = template?.fields ?? (sourceForms ? (sourceForms.draft ?? latestPublished(sourceForms)?.fields ?? []) : []);
          if (fields.length > 0) {
            forms.draft = assignKeys(
              forms,
              fields.map((field) => ({ ...field, key: null, options: field.options?.map((option) => ({ ...option, code: null })) })),
            );
            forms.draftUpdatedAt = at();
          }
          const chains = template
            ? template.chains
            : source
              ? db.chains
                  .filter((chain) => chain.request_type_id === source.id)
                  .map((chain) => ({ ...chain, condition: chain.condition as Record<string, unknown> | null }))
              : [];
          const list = chains.length > 0 ? chains : [{ name: 'المسار الافتراضي', priority: 1, condition: null, steps: [HR_STEP] }];
          for (const chain of list) {
            db.chains.push({
              id: next(db, '20000000'),
              request_type_id: type.id,
              name: chain.name,
              priority: chain.priority,
              condition: chain.condition ? asApiObject(chain.condition) : null,
              steps: chain.steps.map((step) => ({ ...step })),
              active: true,
              version: 1,
              created_at: at(),
              updated_at: at(),
            });
          }
        }
        return HttpResponse.json(withCounts(db, type), { status: 201 });
      }),
    ),
    http.get('*/v1/approvals/request-types/:id', ({ params }) =>
      guard(() => {
        const type = db.types.find((candidate) => candidate.id === params.id);
        if (!type) throw new MockError(404, 'NOT_FOUND');
        return HttpResponse.json(withCounts(db, type));
      }),
    ),
    http.put('*/v1/approvals/request-types/:id', async ({ request, params }) =>
      guard(async () => {
        const type = db.types.find((candidate) => candidate.id === params.id);
        if (!type) throw new MockError(404, 'NOT_FOUND');
        const input = (await request.json()) as RequestTypeUpdate;
        const patch: Record<string, unknown> = Object.fromEntries(Object.entries(input).filter(([, value]) => value !== undefined));
        for (const key of ['description_ar', 'description_en', 'reference_prefix']) if (patch[key] === '') patch[key] = null;
        Object.assign(type, patch, { updated_at: at() });
        return HttpResponse.json(withCounts(db, type));
      }),
    ),
    http.get('*/v1/approvals/request-types/:id/chains', ({ params }) =>
      guard(() => {
        if (!db.types.some((type) => type.id === params.id)) throw new MockError(404, 'NOT_FOUND');
        const items = db.chains.filter((chain) => chain.request_type_id === params.id).sort((a, b) => b.priority - a.priority);
        return HttpResponse.json({ items: items.map((chain) => chainView(db, chain)), page: { has_more: false, next_cursor: null } });
      }),
    ),
    http.get('*/v1/approvals/request-types/:id/condition-facts', ({ params }) =>
      guard(() => {
        const type = db.types.find((candidate) => candidate.id === params.id);
        if (!type) throw new MockError(404, 'NOT_FOUND');
        const forms = db.forms[type.id];
        // A built-in type takes no fields, so the list has none of those stored before.
        return HttpResponse.json(conditionFacts(type, type.module ? [] : (forms?.draft ?? forms?.published.at(-1)?.fields ?? [])));
      }),
    ),
    http.post('*/v1/approvals/request-types/:id/chains', async ({ request, params }) =>
      guard(async () => {
        const input = (await request.json()) as ChainInput;
        const typeId = params.id as string;
        stepProblems(db, typeId, input.steps);
        checkCondition(db, typeId, input.condition);
        if (input.active && db.chains.some((c) => c.request_type_id === typeId && c.active && c.priority === input.priority)) {
          throw new MockError(409, 'CONFLICT', [{ field: 'priority', code: 'DUPLICATE' }]);
        }
        const chain: StoredChain = {
          id: next(db, '20000000'),
          request_type_id: typeId,
          condition: null,
          ...input,
          after_actions: checkedActions(db, input.after_actions ?? []),
          version: 1,
          created_at: at(),
          updated_at: at(),
        };
        db.chains.push(chain);
        return HttpResponse.json(chainView(db, chain), { status: 201 });
      }),
    ),
    http.put('*/v1/approvals/chains/:id', async ({ request, params }) =>
      guard(async () => {
        const chain = db.chains.find((candidate) => candidate.id === params.id);
        if (!chain) throw new MockError(404, 'NOT_FOUND');
        const input = (await request.json()) as ChainInput;
        // q569-1: optional; another version now = nothing changes.
        const expected = new URL(request.url).searchParams.get('expected_version');
        if (expected !== null && Number(expected) !== chain.version) {
          throw new MockError(409, 'CONFLICT', [{ field: 'expected_version', code: 'STALE_VERSION' }]);
        }
        stepProblems(db, chain.request_type_id, input.steps);
        // A stored condition sent back as it was is not judged again.
        if (JSON.stringify(input.condition ?? null) !== JSON.stringify(chain.condition ?? null)) checkCondition(db, chain.request_type_id, input.condition);
        if (
          input.active &&
          db.chains.some((c) => c.id !== chain.id && c.request_type_id === chain.request_type_id && c.active && c.priority === input.priority)
        ) {
          throw new MockError(409, 'CONFLICT', [{ field: 'priority', code: 'DUPLICATE' }]);
        }
        // Left out: it keeps those it has.
        const after_actions = input.after_actions ? checkedActions(db, input.after_actions) : chain.after_actions;
        Object.assign(chain, { condition: null, ...input, after_actions, version: chain.version + 1, updated_at: at() });
        return HttpResponse.json(chainView(db, chain));
      }),
    ),
    http.post('*/v1/approvals/chains/:id/copy', async ({ request, params }) =>
      guard(async () => {
        const from = db.chains.find((candidate) => candidate.id === params.id);
        if (!from) throw new MockError(404, 'NOT_FOUND');
        const { name } = (await request.json()) as { name: string };
        if (!name.trim()) throw new MockError(400, 'VALIDATION_FAILED', [{ field: 'name', code: 'INVALID_VALUE' }]);
        // Checked like a new path.
        stepProblems(db, from.request_type_id, from.steps);
        const after_actions = checkedActions(db, from.after_actions ?? []);
        const copy: StoredChain = { ...structuredClone(from), id: next(db, '20000000'), name: name.trim(), after_actions, active: false, version: 1, created_at: at(), updated_at: at() };
        db.chains.push(copy);
        return HttpResponse.json(chainView(db, copy), { status: 201 });
      }),
    ),
    http.delete('*/v1/approvals/chains/:id', ({ request, params }) =>
      guard(() => {
        const chain = db.chains.find((candidate) => candidate.id === params.id);
        if (!chain) throw new MockError(404, 'NOT_FOUND');
        const expected = new URL(request.url).searchParams.get('expected_version');
        if (expected !== null && Number(expected) !== chain.version) {
          throw new MockError(409, 'CONFLICT', [{ field: 'expected_version', code: 'STALE_VERSION' }]);
        }
        const another = db.chains.some((one) => one !== chain && one.request_type_id === chain.request_type_id && one.active && !one.condition);
        if (chain.active && !chain.condition && !another) throw new MockError(409, 'CONFLICT', [{ field: 'chain', code: 'LAST_FALLBACK' }]);
        db.chains = db.chains.filter((one) => one !== chain);
        return new HttpResponse(null, { status: 204 });
      }),
    ),

    http.get('*/v1/approvals/requests', ({ request }) => {
      const mine = db.requests
        .filter((candidate) => candidate.requester_membership_id === db.me)
        .sort((a, b) => b.submitted_at.localeCompare(a.submitted_at))
        .map(summary);
      return HttpResponse.json(page(mine, new URL(request.url)));
    }),
    http.post('*/v1/approvals/requests', async ({ request }) =>
      guard(async () => {
        const input = (await request.json()) as SubmitInput;
        // T-0188: a built-in type starts from its module (`submitMockRequest`), never from here.
        const type = db.types.find((candidate) => candidate.code === input.request_type_code);
        if (type?.module && type.enabled && type.lifecycle === 'PUBLISHED') {
          throw new MockError(400, 'VALIDATION_FAILED', [{ field: 'request_type_code', code: 'STARTS_IN_MODULE' }]);
        }
        const created = submit(db, db.me, input, at());
        return HttpResponse.json(summary(created), { status: 201 });
      }),
    ),
    // --- all requests, reminder, print (T-0206) ---
    http.get('*/v1/approvals/all-requests', ({ request }) =>
      guard(() => {
        const url = new URL(request.url);
        const rows = overviewRows(db, url);
        return HttpResponse.json({ ...page(rows, url), total: rows.length });
      }),
    ),
    http.get('*/v1/approvals/all-requests/xlsx', ({ request }) =>
      guard(() => {
        overviewRows(db, new URL(request.url));
        return new HttpResponse(new Blob(['PK'], { type: 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet' }));
      }),
    ),
    http.post('*/v1/approvals/requests/:id/remind', ({ params }) =>
      guard(() => {
        const target = find(params.id);
        if (!(db.reach?.(target) ?? true)) throw new MockError(404, 'NOT_FOUND');
        if (target.status !== 'IN_APPROVAL') throw new MockError(409, 'CONFLICT', [{ field: 'status', code: 'NOT_WAITING' }]);
        const last = db.reminded?.[target.id];
        if (last && saudiDay(last) === saudiDay(at())) throw new MockError(409, 'CONFLICT', [{ field: 'reminder', code: 'ALREADY_SENT_TODAY' }]);
        const role = target.assignee_role_code;
        const told = role
          ? db.members.filter((m) => m.membership_id !== db.me && m.roles.some((one) => one.role_code === role)).length
          : target.assignee_membership_id === db.me
            ? 0
            : 1;
        if (told === 0) throw new MockError(409, 'CONFLICT', [{ field: 'assignee', code: 'NOBODY_TO_REMIND' }]);
        db.reminded = { ...db.reminded, [target.id]: at() };
        addHistory(db, target, 'REMIND', db.me, at());
        return HttpResponse.json({ request_id: target.id, sent_at: at(), recipient_count: told });
      }),
    ),
    http.post('*/v1/approvals/requests/:id/hand-over', async ({ request, params }) =>
      guard(async () => {
        const input = (await request.json()) as { to_membership_id: string; activation: number; reason: string };
        const target = find(params.id);
        const approver = standIn(db, target, input);
        const to = input.to_membership_id;
        const invalid = (code: string) => new MockError(400, 'VALIDATION_FAILED', [{ field: 'to_membership_id', code }]);
        if (to === db.me) throw invalid('YOURSELF');
        if (to === approver) throw invalid('SAME_PERSON');
        const chosen = db.members.find((one) => one.membership_id === to && one.status === 'ACTIVE');
        if (!chosen) throw invalid('NOT_FOUND');
        if (chosen.roles.length === 0) throw invalid('CANNOT_DECIDE');
        mayTakeStep(db, target, to);
        addHistory(db, target, 'DELEGATE', db.me, at(), {
          reason: 'handed_over',
          on_behalf_of_membership_id: approver,
          to_membership_id: to,
          comment: input.reason.trim(),
        });
        target.activation += 1;
        assignMock(target, to);
        target.assignee_role_code = null;
        const days = target.steps[(target.current_step ?? 1) - 1]?.sla_days ?? 0;
        target.step_due_at = days > 0 ? new Date(db.now().getTime() + days * 86_400_000).toISOString() : null;
        return HttpResponse.json(summary(target));
      }),
    ),
    http.post('*/v1/approvals/requests/:id/decide-for', async ({ request, params }) =>
      guard(async () => {
        const input = (await request.json()) as DecisionInput & { reason: string };
        const target = find(params.id);
        const approver = standIn(db, target, input);
        mayTakeStep(db, target, db.me);
        decide(db, target, db.me, { ...input, comment: input.reason.trim() }, at(), { reason: 'in_place', on_behalf_of_membership_id: approver });
        return HttpResponse.json(summary(target));
      }),
    ),
    http.get('*/v1/approvals/requests/:id/pdf', ({ params }) =>
      guard(() => {
        find(params.id);
        return new HttpResponse(new Blob(['%PDF-1.7'], { type: 'application/pdf' }));
      }),
    ),
    http.get('*/v1/approvals/requests/:id', ({ params }) =>
      guard(() => {
        const request = find(params.id);
        return HttpResponse.json({
          request: { ...summary(request), approve_refusal: canDecide(db, request) ? refusalFor(db, request) : null },
          steps: request.steps,
          history: db.history.filter((entry) => entry.request_id === request.id),
          form_version: request.form_version,
          answers: request.answers ? asApiObject(request.answers) : null,
          form_fields: request.form_fields ?? [],
          facts_withheld: false,
          can_decide: canDecide(db, request),
          can_approve: canDecide(db, request) && !refusalFor(db, request),
          can_return: canDecide(db, request),
          can_cancel: canCancel(db, request),
          can_resubmit: canResubmit(db, request),
          can_act_for: !!db.actsFor && request.status === 'IN_APPROVAL' && request.assignee_membership_id !== db.me && !isParty(request, db.me),
          ...reminderOf(db, request),
        });
      }),
    ),
    http.post('*/v1/approvals/requests/:id/decision', async ({ request, params }) =>
      guard(async () => HttpResponse.json(summary(decide(db, find(params.id), db.me, (await request.json()) as DecisionInput, at())))),
    ),
    http.post('*/v1/approvals/requests/:id/cancel', async ({ request, params }) =>
      guard(async () => {
        const target = find(params.id);
        if (target.status !== 'IN_APPROVAL' && target.status !== 'RETURNED') throw new MockError(409, 'CONFLICT');
        const body = (await request.json()) as { comment?: string | null };
        addHistory(db, target, 'CANCEL', db.me, at(), { comment: body.comment ?? null });
        Object.assign(target, {
          status: 'CANCELLED',
          decided_at: at(),
          current_step: null,
          assignee_membership_id: null,
          assignee_role_code: null,
          step_due_at: null,
          activation: target.activation + 1,
        });
        db.onClosed?.(target);
        return HttpResponse.json(summary(target));
      }),
    ),
    http.post('*/v1/approvals/requests/:id/resubmit', async ({ request, params }) =>
      guard(async () => {
        const target = find(params.id);
        if (target.status !== 'RETURNED') throw new MockError(409, 'CONFLICT');
        if (SENT_AGAIN_AS_NEW.includes(target.request_type_code)) {
          throw new MockError(409, 'CONFLICT', [{ field: 'request_type_code', code: 'SENT_FROM_RECORD' }]);
        }
        const body = (await request.json()) as {
          comment?: string | null;
          facts?: Record<string, unknown> | null;
          answers?: Record<string, unknown> | null;
        };
        // T-0186: the facts of a built-in type (one with a module) are its record's; `facts` is ignored.
        const fromRecord = !!db.types.find((type) => type.id === target.request_type_id)?.module;
        const hasForm = (target.form_fields?.length ?? 0) > 0;
        const newFacts = body.facts && Object.keys(body.facts).length > 0 ? body.facts : null;
        if (hasForm && !fromRecord && newFacts) {
          throw new MockError(422, 'VALIDATION_FAILED', [{ field: 'facts', code: 'NOT_ALLOWED' }]);
        }
        if (body.answers && target.form_fields) {
          const day = at().slice(0, 10);
          const errors = answerErrors(target.form_fields, body.answers, day);
          if (errors.length > 0) throw new MockError(422, 'VALIDATION_FAILED', errors);
          takeAnswerFiles(db, target.id, target.form_fields, body.answers);
          target.answers = body.answers;
          const kept = fromRecord ? Object.entries(target.facts as Record<string, unknown>).filter(([key]) => !/^f\d+$/.test(key)) : [];
          target.facts = asApiObject({ ...Object.fromEntries(kept), ...factsFromAnswers(target.form_fields, body.answers, day) });
        }
        target.round += 1;
        target.status = 'IN_APPROVAL';
        if (body.facts && !fromRecord && !hasForm) target.facts = asApiObject(body.facts);
        target.current_step = null;
        addHistory(db, target, 'RESUBMIT', db.me, at(), { comment: body.comment ?? null });
        activate(db, target, 1, at());
        return HttpResponse.json(summary(target));
      }),
    ),

    http.get('*/v1/approvals/inbox', ({ request }) => {
      const waiting = db.requests
        .filter((candidate) => candidate.status === 'IN_APPROVAL' && candidate.requester_membership_id !== db.me)
        .sort((a, b) => a.submitted_at.localeCompare(b.submitted_at))
        .map((candidate) => ({ ...summary(candidate), approve_refusal: refusalFor(db, candidate, true) }));
      return HttpResponse.json(page(waiting, new URL(request.url)));
    }),
    http.get('*/v1/approvals/history', ({ request }) => {
      const mine = db.history
        .filter((entry) => entry.actor_membership_id === db.me && ['APPROVE', 'REJECT', 'RETURN'].includes(entry.event))
        .reverse();
      return HttpResponse.json(page(mine, new URL(request.url)));
    }),

    http.get('*/v1/approvals/delegations', ({ request }) => {
      const mine = db.delegations.filter((d) => d.from_membership_id === db.me || d.to_membership_id === db.me).reverse();
      return HttpResponse.json(page(mine, new URL(request.url)));
    }),
    http.post('*/v1/approvals/delegations', async ({ request }) =>
      guard(async () => {
        const input = (await request.json()) as DelegationInput;
        const from = input.from_membership_id ?? db.me;
        if (input.to_membership_id === from) throw new MockError(422, 'VALIDATION_FAILED', [{ field: 'to_membership_id', code: 'SAME_AS_FROM' }]);
        if (!db.members.some((m) => m.membership_id === input.to_membership_id)) {
          throw new MockError(422, 'VALIDATION_FAILED', [{ field: 'to_membership_id', code: 'NOT_FOUND' }]);
        }
        const delegation: Delegation = {
          id: next(db, '50000000'),
          from_membership_id: from,
          to_membership_id: input.to_membership_id,
          request_type_id: input.request_type_id ?? null,
          starts_on: input.starts_on,
          ends_on: input.ends_on,
          revoked_at: null,
          created_by_membership_id: db.me,
          created_at: at(),
          from_employee: mockPersonOf(from),
          to_employee: mockPersonOf(input.to_membership_id),
        };
        db.delegations.push(delegation);
        return HttpResponse.json(delegation, { status: 201 });
      }),
    ),
    http.post('*/v1/approvals/delegations/:id/revoke', ({ params }) =>
      guard(() => {
        const delegation = db.delegations.find((d) => d.id === params.id);
        if (!delegation) throw new MockError(404, 'NOT_FOUND');
        delegation.revoked_at = at();
        return HttpResponse.json(delegation);
      }),
    ),
  ];
}
