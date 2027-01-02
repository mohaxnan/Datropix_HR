import { addDays, todayCivilDate } from '@datropix/date-utils';
import type { Schemas } from '@datropix/api-client';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type { LoansDb } from './loansHandlers';
import { leaves } from './loansRules';
import type { PeopleDb } from './peopleData';
import type { TaskRulesDb } from './taskRulesMock';
import { FINANCE_ROLE_ID, type TasksDb, addOpenedTask } from './tasksHandlers';

type ExitPlan = Schemas['ExitPlan'];
type ExitPlanInput = Schemas['ExitPlanInput'];
type ExitPlanMatchedBy = Schemas['ExitPlanMatchedBy'];
type ExitCase = Schemas['ExitCase'];
type Line = Schemas['TaskRuleLine'];
type Audience = Schemas['Audience'];

/** A stored plan: the server keeps a task rule behind it, whose id the plan itself never shows. */
export interface MockExitPlan extends ExitPlan {
  rule_id: string;
  created: number;
}

export interface ExitPlansDb {
  plans: MockExitPlan[];
  cases: ExitCase[];
  people: PeopleDb;
  /** Members per employee group, for the match (the server reads them itself). */
  groupMembers: Map<string, Set<string>>;
  /** False: every plan call answers 403, as without `tasks.rule.manage`. */
  mayManage: boolean;
  /** False: the exit cases answer 403, as without `eos.exit.read`. */
  mayReadExit: boolean;
  /** True: the match answers 403, as when a published plan names a group the caller may not read. */
  groupsHidden: boolean;
  seq: number;
}

const planId = (n: number) => `7e100000-0000-4000-8000-${String(n).padStart(12, '0')}`;
const ruleId = (n: number) => `7e200000-0000-4000-8000-${String(n).padStart(12, '0')}`;
const caseId = (n: number) => `7e300000-0000-4000-8000-${String(n).padStart(12, '0')}`;

export function mockPlanLine(title: string, patch: Partial<Line> = {}): Line {
  return {
    template_id: null,
    title,
    details: null,
    checklist: [],
    priority: null,
    assignee: { kind: 'ROLE', membership_id: null, role_id: FINANCE_ROLE_ID },
    due: { kind: 'AFTER_EVENT', days: 3 },
    blocks_settlement: false,
    termination_reasons: [],
    contract_types: [],
    ...patch,
  };
}

export function mockExitPlan(n: number, patch: Partial<MockExitPlan> = {}): MockExitPlan {
  return {
    id: planId(n),
    rule_id: ruleId(n),
    created: n,
    name_ar: `خطة ${n}`,
    name_en: `Plan ${n}`,
    audience: {},
    lines: [mockPlanLine('استلام عهد {employee}')],
    escalation_role_id: null,
    escalation_days: null,
    reassign_allowed: true,
    status: 'DRAFT',
    is_default: false,
    published_at: null,
    updated_at: '2026-12-20T08:00:00Z',
    version: 1,
    ...patch,
  };
}

/** One published default plan for everyone and one draft, as a company that has started to write its plans. */
export function createExitPlansDb({ people, plans }: { people: PeopleDb; plans?: MockExitPlan[] }): ExitPlansDb {
  return {
    people,
    plans: plans ?? [
      mockExitPlan(1, {
        name_ar: 'الخطة العامة لإنهاء الخدمة',
        name_en: 'General exit plan',
        status: 'PUBLISHED',
        is_default: true,
        published_at: '2026-12-21T08:00:00Z',
        lines: [
          mockPlanLine('استلام عهد {employee}'),
          mockPlanLine('إغلاق حسابات {employee}', { assignee: { kind: 'SUBJECT_MANAGER', membership_id: null, role_id: null }, due: { kind: 'AFTER_EVENT', days: 1 } }),
        ],
      }),
      mockExitPlan(2, { name_ar: 'خطة موظفي المبيعات', name_en: 'Sales staff plan' }),
    ],
    cases: [],
    groupMembers: new Map(),
    mayManage: true,
    mayReadExit: true,
    groupsHidden: false,
    seq: 100,
  };
}

function error(status: number, code: string, details: Array<{ field: string; code: string }> = []) {
  return HttpResponse.json({ error: { code, message: 'mock', request_id: 'mock-request', details } }, { status });
}
/** As the server: 409 CONFLICT, with the field and the code in the details. */
const conflict = (field: string, code: string) => error(409, 'CONFLICT', [{ field, code }]);
const stale = () => conflict('version', 'STATE_CHANGED');

/** The plan as the contract shows it: without the rule behind it. */
function view(plan: MockExitPlan): ExitPlan {
  const shown: Partial<MockExitPlan> = { ...plan };
  delete shown.rule_id;
  delete shown.created;
  return shown as ExitPlan;
}

const RANK: Record<ExitPlanMatchedBy, number> = { NAMED: 3, AUDIENCE: 2, EVERYONE: 1, DEFAULT: 0 };

function noRules(audience: Audience): boolean {
  return (
    !audience.legal_entity_ids?.length && !audience.org_unit_ids?.length && !audience.role_codes?.length && !audience.group_ids?.length && typeof audience.min_service_months !== 'number'
  );
}

/** `tasks::exit_plans::fit`: roles and months of service are not modelled here (they admit nobody / everybody). */
function fit(db: ExitPlansDb, plan: MockExitPlan, employeeId: string): ExitPlanMatchedBy | null {
  const audience = plan.audience;
  const employee = db.people.employees.find((item) => item.id === employeeId);
  const named = (audience.include ?? []).includes(employeeId);
  const excluded = (audience.exclude ?? []).includes(employeeId);
  const plain = noRules(audience);
  const onlyNamed = plain && (audience.include ?? []).length > 0;
  const byRules =
    !!employee &&
    (!audience.legal_entity_ids?.length || audience.legal_entity_ids.includes(employee.legal_entity_id ?? '')) &&
    (!audience.org_unit_ids?.length || audience.org_unit_ids.includes(employee.org_unit_id ?? '')) &&
    !audience.role_codes?.length &&
    (!audience.group_ids?.length || audience.group_ids.some((group) => db.groupMembers.get(group)?.has(employeeId)));
  const admitted = !excluded && (named || (!onlyNamed && (plain || byRules)));
  if (admitted) return named ? 'NAMED' : plain ? 'EVERYONE' : 'AUDIENCE';
  return plan.is_default && !excluded ? 'DEFAULT' : null;
}

/** `tasks::exit_plans::choose`: the most specific published plan; among equals the default, then the oldest. */
export function chooseExitPlan(db: ExitPlansDb, employeeId: string): { plan: MockExitPlan; by: ExitPlanMatchedBy; others: number } | null {
  const fits = db.plans
    .filter((plan) => plan.status === 'PUBLISHED')
    .sort((a, b) => a.created - b.created)
    .flatMap((plan) => {
      const by = fit(db, plan, employeeId);
      return by ? [{ plan, by }] : [];
    });
  let best: (typeof fits)[number] | null = null;
  for (const one of fits) {
    if (!best || RANK[one.by] > RANK[best.by] || (RANK[one.by] === RANK[best.by] && one.plan.is_default && !best.plan.is_default)) best = one;
  }
  return best ? { ...best, others: fits.length - 1 } : null;
}

/** What the server refuses on a plan line today (400 NOT_ALLOWED), plus the two checks the screens meet first. */
function problems(input: ExitPlanInput): Array<{ field: string; code: string }> {
  const found: Array<{ field: string; code: string }> = [];
  if (!input.name_ar?.trim()) found.push({ field: 'name_ar', code: 'REQUIRED' });
  if (!input.name_en?.trim()) found.push({ field: 'name_en', code: 'REQUIRED' });
  if (input.lines.length === 0) found.push({ field: 'lines', code: 'REQUIRED' });
  input.lines.forEach((line, index) => {
    const at = `lines[${index}]`;
    if (line.after) found.push({ field: `${at}.after.line`, code: 'NOT_ALLOWED' });
    if (line.condition) found.push({ field: `${at}.condition`, code: 'NOT_ALLOWED' });
    if (line.result_to?.length) found.push({ field: `${at}.result_to`, code: 'NOT_ALLOWED' });
    if (line.assignee.kind === 'REQUESTER' || line.assignee.kind === 'LAST_APPROVER') found.push({ field: `${at}.assignee.kind`, code: 'NOT_ALLOWED' });
  });
  return found;
}

const content = (input: ExitPlanInput) => ({
  name_ar: input.name_ar.trim(),
  name_en: input.name_en.trim(),
  audience: input.audience ?? {},
  lines: input.lines,
  escalation_role_id: input.escalation_role_id ?? null,
  escalation_days: input.escalation_days ?? null,
});

const ORDER = { PUBLISHED: 0, DRAFT: 1, ARCHIVED: 2 } as const;

/**
 * Demo and tests: an exit case of `employeeId` is confirmed. The one plan that fits him runs: a run with the
 * case as its source, and one task per line on the settlement. Returns the case.
 */
export function confirmMockExit(db: ExitPlansDb, rules: TaskRulesDb, tasks: TasksDb, employeeId: string, settlementId: string, loans?: LoansDb): ExitCase {
  // No run pays him a loan from now on (T-0279 S5).
  if (loans) leaves(loans, employeeId);
  db.seq += 1;
  const exitCase = {
    id: caseId(db.seq),
    employee_id: employeeId,
    status: 'IN_PROGRESS',
    settlement_id: settlementId,
    settlement_status: 'DRAFT',
    version: 2,
    confirmed_at: '2026-12-22T09:00:00Z',
    cancelled_at: null,
    created_at: '2026-12-21T09:00:00Z',
    // He told them on the day before the case was confirmed; the days and figures follow in the case's own mock.
    initiated_by: 'EMPLOYEE',
    legal_reason: 'RESIGNATION',
    settlement_type: 'RESIGNATION',
    articles: '74(3 bis), 79 bis, 85',
    notice_date: '2026-12-21',
    last_working_day: '2026-12-31',
    resignation_submitted_on: '2026-12-21',
    notice_days: null,
    rehire_eligible: null,
    deferred_until: null,
    deferral_reason: null,
    objection_heard_on: null,
    consent_on: null,
    art87_case: null,
    art87_date: null,
    takeover_employee_id: null,
    access_ends: 'END_OF_LAST_DAY',
    cancel_reason: null,
    cancel_note: null,
    internal_reason: null,
    warnings: [],
    events: [],
    updated_at: '2026-12-22T09:00:00Z',
  } as unknown as ExitCase;
  db.cases.unshift(exitCase);
  runMockExitPlan(db, rules, tasks, exitCase.id, employeeId, settlementId);
  return exitCase;
}

/** The week of a day, from Sunday, as in a new company. */
export function weekOf(today: string): { from: string; to: string } {
  const from = addDays(today, -new Date(`${today}T00:00:00Z`).getUTCDay());
  return { from, to: addDays(from, 6) };
}

/** How many cases are in each group of the list. */
export function countExitCases(cases: readonly ExitCase[], today: string): Schemas['ExitCaseCounts'] {
  const week = weekOf(today);
  const of = (status: ExitCase['status']) => cases.filter((one) => one.status === status).length;
  return {
    last_day_this_week: cases.filter((one) => one.status !== 'CANCELLED' && one.last_working_day >= week.from && one.last_working_day <= week.to).length,
    waiting_to_start: of('DRAFT'),
    under_way: of('IN_PROGRESS'),
    completed: of('COMPLETED'),
    cancelled: of('CANCELLED'),
  };
}

/** The one plan that fits runs for the case: a run with the case as its source, and one task for each line. */
export function runMockExitPlan(db: ExitPlansDb, rules: TaskRulesDb, tasks: TasksDb, exitCaseId: string, employeeId: string, settlementId: string): void {
  const employee = db.people.employees.find((item) => item.id === employeeId);
  const chosen = chooseExitPlan(db, employeeId);
  if (!chosen) return;
  const rule = { id: chosen.plan.rule_id, name_ar: chosen.plan.name_ar, name_en: chosen.plan.name_en };
  const subject = employee ? { id: employee.id, employee_code: employee.employee_code, full_name_ar: employee.full_name_ar, full_name_en: employee.full_name_en } : null;
  const lines = structuredClone(chosen.plan.lines);
  rules.runs.unshift({
    id: `7e500000-0000-4000-8000-${String(db.seq).padStart(12, '0')}`,
    rule,
    event_code: 'EOS_CASE_OPENED',
    source_ref: exitCaseId,
    created_at: '2026-12-22T09:00:05Z',
    request: null,
    lines,
    decided: new Map(
      lines.map((line, index) => [
        index,
        {
          outcome: 'OPENED' as const,
          at: '2026-12-22T09:00:05Z',
          task: addOpenedTask(tasks, {
            title: (line.title ?? '').replaceAll('{employee}', employee?.full_name_ar ?? '').trim(),
            requestId: exitCaseId,
            settlementId,
            subject,
            byRole: line.assignee.kind === 'ROLE',
            dueDays: line.due.days,
            rule,
          }),
        },
      ]),
    ),
  });
}

export function createExitPlansHandlers(db: ExitPlansDb): RequestHandler[] {
  const denied = () => (db.mayManage ? null : error(403, 'FORBIDDEN'));
  const find = (id: unknown) => db.plans.find((plan) => plan.id === id);
  const touch = (plan: MockExitPlan, patch: Partial<MockExitPlan>) => Object.assign(plan, patch, { version: plan.version + 1, updated_at: new Date().toISOString() });
  return [
    http.get('*/v1/exit-plans', () => {
      const items = [...db.plans].sort(
        (a, b) => Number(b.is_default) - Number(a.is_default) || ORDER[a.status] - ORDER[b.status] || a.name_ar.localeCompare(b.name_ar, 'ar') || a.id.localeCompare(b.id),
      );
      return denied() ?? HttpResponse.json({ items: items.map(view) } satisfies Schemas['ExitPlanList']);
    }),
    http.post('*/v1/exit-plans', async ({ request }) => {
      const input = (await request.json()) as ExitPlanInput;
      const found = problems(input);
      if (denied()) return denied()!;
      if (found.length > 0) return error(400, 'VALIDATION_FAILED', found);
      db.seq += 1;
      const plan = mockExitPlan(db.seq, { ...content(input), reassign_allowed: input.reassign_allowed ?? true, updated_at: new Date().toISOString() });
      db.plans.push(plan);
      return HttpResponse.json(view(plan), { status: 201 });
    }),
    http.get('*/v1/exit-plans/:id', ({ params }) => {
      const plan = find(params.id);
      return denied() ?? (plan ? HttpResponse.json(view(plan)) : error(404, 'NOT_FOUND'));
    }),
    http.put('*/v1/exit-plans/:id', async ({ params, request }) => {
      const input = (await request.json()) as ExitPlanInput;
      const plan = find(params.id);
      if (denied()) return denied()!;
      if (!plan) return error(404, 'NOT_FOUND');
      if (typeof input.version !== 'number') return error(400, 'VALIDATION_FAILED', [{ field: 'version', code: 'REQUIRED' }]);
      if (input.version !== plan.version) return stale();
      if (plan.status === 'ARCHIVED') return conflict('status', 'ARCHIVED');
      const found = problems(input);
      if (found.length > 0) return error(400, 'VALIDATION_FAILED', found);
      touch(plan, { ...content(input), reassign_allowed: input.reassign_allowed ?? plan.reassign_allowed });
      return HttpResponse.json(view(plan));
    }),
    http.post('*/v1/exit-plans/:id/status', async ({ params, request }) => {
      const input = (await request.json()) as Schemas['ExitPlanStatusInput'];
      const plan = find(params.id);
      if (denied()) return denied()!;
      if (!plan) return error(404, 'NOT_FOUND');
      if (input.version !== plan.version) return stale();
      if (input.status === plan.status) return conflict('status', 'NO_CHANGE');
      if (plan.status === 'ARCHIVED' && input.status === 'PUBLISHED') return conflict('status', 'ARCHIVED');
      const publish = input.status === 'PUBLISHED';
      touch(plan, { status: input.status, is_default: plan.is_default && publish, published_at: publish ? new Date().toISOString() : plan.published_at });
      return HttpResponse.json(view(plan));
    }),
    http.post('*/v1/exit-plans/:id/default', async ({ params, request }) => {
      const input = (await request.json()) as Schemas['ExitPlanDefaultInput'];
      const plan = find(params.id);
      if (denied()) return denied()!;
      if (!plan) return error(404, 'NOT_FOUND');
      if (input.version !== plan.version) return stale();
      if (input.is_default === plan.is_default) return conflict('is_default', 'NO_CHANGE');
      if (input.is_default && plan.status !== 'PUBLISHED') return conflict('status', 'NOT_PUBLISHED');
      if (input.is_default) for (const other of db.plans) if (other.is_default && other !== plan) touch(other, { is_default: false });
      touch(plan, { is_default: input.is_default });
      return HttpResponse.json(view(plan));
    }),
    http.post('*/v1/exit-plans/:id/duplicate', ({ params }) => {
      const plan = find(params.id);
      if (denied()) return denied()!;
      if (!plan) return error(404, 'NOT_FOUND');
      db.seq += 1;
      const copy = mockExitPlan(db.seq, {
        ...structuredClone(content(plan)),
        name_ar: `نسخة من ${plan.name_ar}`.slice(0, 200),
        name_en: `Copy of ${plan.name_en}`.slice(0, 200),
        reassign_allowed: plan.reassign_allowed,
        updated_at: new Date().toISOString(),
      });
      db.plans.push(copy);
      return HttpResponse.json(view(copy), { status: 201 });
    }),
    http.get('*/v1/exit-plan-match', ({ request }) => {
      const employeeId = new URL(request.url).searchParams.get('employee_id') ?? '';
      if (denied()) return denied()!;
      if (!db.people.employees.some((employee) => employee.id === employeeId)) return error(404, 'NOT_FOUND');
      if (db.groupsHidden && db.plans.some((plan) => plan.status === 'PUBLISHED' && plan.audience.group_ids?.length)) return error(403, 'FORBIDDEN');
      const chosen = chooseExitPlan(db, employeeId);
      return HttpResponse.json({ plan: chosen ? view(chosen.plan) : null, matched_by: chosen?.by ?? null, other_matches: chosen?.others ?? 0 } satisfies Schemas['ExitPlanMatch']);
    }),
    // The plain list for the plan box; `exitCasesMock` answers before it where it is there, with filters and figures.
    http.get('*/v1/eos/exit-cases', ({ request }) => {
      if (!db.mayReadExit) return error(403, 'FORBIDDEN');
      const employeeId = new URL(request.url).searchParams.get('employee_id');
      const items = db.cases.filter((item) => !employeeId || item.employee_id === employeeId);
      return HttpResponse.json({ items, total: items.length, counts: countExitCases(items, todayCivilDate()), page: { has_more: false, next_cursor: null } } satisfies Schemas['ExitCasePage']);
    }),
  ];
}
