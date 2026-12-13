import { http, HttpResponse, type RequestHandler } from 'msw';
import type {
  ApprovalRequest,
  Chain,
  ChainInput,
  DecisionInput,
  Delegation,
  DelegationInput,
  EmployeeRef,
  HistoryEntry,
  HistoryEvent,
  Member,
  RequestType,
  RequestTypeInput,
  RequestTypeUpdate,
  RoleView,
  StepSpec,
  SubmitInput,
} from '@/modules/approvals/approvalsTypes';
import { asApiObject } from '@/modules/approvals/approvalsTypes';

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
  | 'audience'
  | 'submit_limit'
  | 'requester_can_cancel'
  | 'reference_prefix'
  | 'after_approval'
  | 'fields_count'
  | 'chains_count'
> = {
  category: 'PEOPLE',
  description_ar: null,
  description_en: null,
  lifecycle: 'PUBLISHED',
  published_form_version: null,
  has_draft_form: false,
  audience: {},
  submit_limit: { kind: 'NONE', days: null },
  requester_can_cancel: true,
  reference_prefix: null,
  after_approval: {},
  fields_count: 0,
  chains_count: 1,
};

/** The employee record of a mock user; null for anyone else (the reference is then the fallback). */
export function mockPersonOf(membershipId: string | null | undefined): EmployeeRef | null {
  return (membershipId && MOCK_PEOPLE[membershipId]) || null;
}

/** Sets the assigned person of a request and his name together (the backend fills both). */
export function assignMock(request: ApprovalRequest, membershipId: string | null) {
  request.assignee_membership_id = membershipId;
  request.assignee = mockPersonOf(membershipId);
}

export interface ApprovalsDb {
  me: string;
  types: RequestType[];
  chains: Chain[];
  requests: Array<ApprovalRequest & { steps: StepSpec[] }>;
  history: HistoryEntry[];
  delegations: Delegation[];
  members: Member[];
  roles: RoleView[];
  seq: number;
  now: () => Date;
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
  const chains: Chain[] = [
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

function activate(request: ApprovalRequest & { steps: StepSpec[] }, step: number, at: string) {
  const spec = request.steps[step - 1]!;
  request.current_step = step;
  request.activation += 1;
  assignMock(request, spec.actor === 'PERSON' ? (spec.membership_id ?? null) : spec.actor === 'ROLE' ? null : MOCK_MANAGER);
  request.assignee_role_code = spec.actor === 'ROLE' ? (spec.role_code ?? null) : null;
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

/** Submits a request into the mock engine (also used by the leave mock, like the real leave → approvals call). */
export function submitMockRequest(db: ApprovalsDb, requester: string, input: SubmitInput, at: string) {
  return submit(db, requester, input, at);
}

function submit(db: ApprovalsDb, requester: string, input: SubmitInput, at: string) {
  const type = db.types.find((candidate) => candidate.code === input.request_type_code);
  if (!type || !type.enabled) throw new MockError(422, 'VALIDATION_FAILED', [{ field: 'request_type_code', code: 'NOT_FOUND' }]);
  const facts = (input.facts ?? {}) as Record<string, unknown>;
  const chain = db.chains
    .filter((candidate) => candidate.request_type_id === type.id && candidate.active)
    .sort((a, b) => b.priority - a.priority)
    .find((candidate) => matches(candidate.condition, facts));
  if (!chain) throw new MockError(422, 'VALIDATION_FAILED', [{ field: 'request_type_code', code: 'NO_MATCHING_CHAIN' }]);
  const request: ApprovalRequest & { steps: StepSpec[] } = {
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
    subject: mockPersonOf(input.subject_ref ?? requester),
    assignee: null,
    form_version: null,
    activation: 0,
    step_due_at: null,
    submitted_at: at,
    decided_at: null,
    steps: chain.steps.map((step) => ({ ...step })),
  };
  addHistory(db, request, 'SUBMIT', requester, at);
  activate(request, 1, at);
  db.requests.push(request);
  return request;
}

function decide(db: ApprovalsDb, request: ApprovalsDb['requests'][number], actor: string, input: DecisionInput, at: string) {
  if (request.requester_membership_id === actor) throw new MockError(403, 'FORBIDDEN');
  if (request.status !== 'IN_APPROVAL' || input.activation !== request.activation) throw new MockError(409, 'CONFLICT');
  addHistory(db, request, input.decision, actor, at, { comment: input.comment ?? null });
  if (input.decision === 'APPROVE' && request.current_step! < request.steps.length) {
    activate(request, request.current_step! + 1, at);
    return request;
  }
  request.status = input.decision === 'APPROVE' ? 'APPROVED' : input.decision === 'REJECT' ? 'REJECTED' : 'RETURNED';
  request.decided_at = input.decision === 'RETURN' ? null : at;
  request.activation += 1;
  if (request.status !== 'RETURNED') request.current_step = null;
  assignMock(request, null);
  request.assignee_role_code = null;
  request.step_due_at = null;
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

function summary(request: ApprovalsDb['requests'][number]): ApprovalRequest {
  const copy: Partial<ApprovalsDb['requests'][number]> = { ...request };
  delete copy.steps;
  return copy as ApprovalRequest;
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

    http.get('*/v1/approvals/request-types', () =>
      HttpResponse.json({ items: db.types, page: { has_more: false, next_cursor: null } }),
    ),
    http.post('*/v1/approvals/request-types', async ({ request }) =>
      guard(async () => {
        const input = (await request.json()) as RequestTypeInput;
        const code = input.code ?? `c_${next(db, '10000000').slice(-8)}`;
        if (!CODE_PATTERN.test(code)) throw new MockError(422, 'VALIDATION_FAILED', [{ field: 'code', code: 'INVALID_VALUE' }]);
        if (db.types.some((type) => type.code === code)) throw new MockError(409, 'CONFLICT', [{ field: 'code', code: 'DUPLICATE' }]);
        const type: RequestType = {
          ...MOCK_TYPE_DEFAULTS,
          id: next(db, '10000000'),
          code,
          name_ar: input.name_ar,
          name_en: input.name_en,
          module: input.module ?? null,
          enabled: input.enabled ?? true,
          submit_mode: input.submit_mode ?? 'BOTH',
          lifecycle: input.code ? 'PUBLISHED' : 'DRAFT',
          created_at: at(),
          updated_at: at(),
        };
        db.types.push(type);
        return HttpResponse.json(type, { status: 201 });
      }),
    ),
    http.put('*/v1/approvals/request-types/:id', async ({ request, params }) =>
      guard(async () => {
        const type = db.types.find((candidate) => candidate.id === params.id);
        if (!type) throw new MockError(404, 'NOT_FOUND');
        Object.assign(type, (await request.json()) as RequestTypeUpdate, { updated_at: at() });
        return HttpResponse.json(type);
      }),
    ),
    http.get('*/v1/approvals/request-types/:id/chains', ({ params }) =>
      guard(() => {
        if (!db.types.some((type) => type.id === params.id)) throw new MockError(404, 'NOT_FOUND');
        const items = db.chains.filter((chain) => chain.request_type_id === params.id).sort((a, b) => b.priority - a.priority);
        return HttpResponse.json({ items, page: { has_more: false, next_cursor: null } });
      }),
    ),
    http.post('*/v1/approvals/request-types/:id/chains', async ({ request, params }) =>
      guard(async () => {
        const input = (await request.json()) as ChainInput;
        const typeId = params.id as string;
        if (input.active && db.chains.some((c) => c.request_type_id === typeId && c.active && c.priority === input.priority)) {
          throw new MockError(409, 'CONFLICT', [{ field: 'priority', code: 'DUPLICATE' }]);
        }
        const chain: Chain = {
          id: next(db, '20000000'),
          request_type_id: typeId,
          condition: null,
          ...input,
          version: 1,
          created_at: at(),
          updated_at: at(),
        };
        db.chains.push(chain);
        return HttpResponse.json(chain, { status: 201 });
      }),
    ),
    http.put('*/v1/approvals/chains/:id', async ({ request, params }) =>
      guard(async () => {
        const chain = db.chains.find((candidate) => candidate.id === params.id);
        if (!chain) throw new MockError(404, 'NOT_FOUND');
        const input = (await request.json()) as ChainInput;
        if (
          input.active &&
          db.chains.some((c) => c.id !== chain.id && c.request_type_id === chain.request_type_id && c.active && c.priority === input.priority)
        ) {
          throw new MockError(409, 'CONFLICT', [{ field: 'priority', code: 'DUPLICATE' }]);
        }
        Object.assign(chain, { condition: null, ...input, version: chain.version + 1, updated_at: at() });
        return HttpResponse.json(chain);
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
        const created = submit(db, db.me, (await request.json()) as SubmitInput, at());
        return HttpResponse.json(summary(created), { status: 201 });
      }),
    ),
    http.get('*/v1/approvals/requests/:id', ({ params }) =>
      guard(() => {
        const request = find(params.id);
        return HttpResponse.json({
          request: summary(request),
          steps: request.steps,
          history: db.history.filter((entry) => entry.request_id === request.id),
          form_version: null,
          answers: null,
          form_fields: [],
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
        return HttpResponse.json(summary(target));
      }),
    ),
    http.post('*/v1/approvals/requests/:id/resubmit', async ({ request, params }) =>
      guard(async () => {
        const target = find(params.id);
        if (target.status !== 'RETURNED') throw new MockError(409, 'CONFLICT');
        const body = (await request.json()) as { comment?: string | null; facts?: Record<string, unknown> | null };
        target.round += 1;
        target.status = 'IN_APPROVAL';
        if (body.facts) target.facts = asApiObject(body.facts);
        target.current_step = null;
        addHistory(db, target, 'RESUBMIT', db.me, at(), { comment: body.comment ?? null });
        activate(target, 1, at());
        return HttpResponse.json(summary(target));
      }),
    ),

    http.get('*/v1/approvals/inbox', ({ request }) => {
      const waiting = db.requests
        .filter((candidate) => candidate.status === 'IN_APPROVAL' && candidate.requester_membership_id !== db.me)
        .sort((a, b) => a.submitted_at.localeCompare(b.submitted_at))
        .map(summary);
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
