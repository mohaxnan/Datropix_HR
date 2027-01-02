import type { Schemas } from '@datropix/api-client';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { type ApprovalsDb, MOCK_COLLEAGUE, MOCK_HR, MOCK_MANAGER, type MockRequest, mockPersonOf } from './approvalsHandlers';
import type { TaskRulesDb } from './taskRulesMock';
import { FINANCE_ROLE_ID, type TasksDb, addOpenedTask } from './tasksHandlers';

type CompanyTask = Schemas['CompanyTask'];
type Input = Schemas['CompanyTaskInput'];
type Spec = Schemas['TaskAssigneeSpec'];
type Role = Schemas['TaskRoleRef'];
type Detail = { field: string; code: string };

/** A task as the server keeps it: who does it and where it is used are looked up for every answer. */
export interface StoredCompanyTask extends Omit<CompanyTask, 'assignee' | 'used_by'> {
  /** Null = nobody yet. */
  assignee: Spec | null;
}

export interface CompanyTasksDb {
  tasks: StoredCompanyTask[];
  /** The tasks of an approval path, by its id. */
  paths: Map<string, { ids: string[]; version: number }>;
  approvals: ApprovalsDb;
  rules?: TaskRulesDb;
  /** People who have left. */
  gone: Set<string>;
  /** False: every call needs a right the reader does not have. */
  manages: boolean;
  /** Requests whose list is not whole for the reader, with the company tasks left out. */
  withheld: Map<string, readonly string[]>;
  /** Tasks of a removed path that requests still wait on. */
  awaited: Set<string>;
}

const HR_ADMIN: Role = { id: '6a000000-0000-4000-8000-000000000009', code: 'hr_admin', name_ar: 'مدير الموارد البشرية', name_en: 'HR administrator' };
const ROLES: Role[] = [{ id: FINANCE_ROLE_ID, code: 'finance_officer', name_ar: 'مسؤول المالية', name_en: 'Finance officer' }, HR_ADMIN];
const ORDER: Schemas['CompanyTaskModule'][] = ['GENERAL', 'LEAVE', 'ATTENDANCE', 'PAYROLL', 'LOANS', 'EXPENSES', 'TRIPS', 'TICKETS', 'VISAS', 'LETTERS', 'CUSTODY', 'DISCIPLINE', 'INSURANCE', 'OFFBOARDING'];

export const companyTaskId = (n: number) => `7f000000-0000-4000-8000-${String(n).padStart(12, '0')}`;

export function mockCompanyTask(n: number, patch: Partial<StoredCompanyTask> = {}): StoredCompanyTask {
  return {
    id: companyTaskId(n),
    module: 'GENERAL',
    name_ar: `مهمة تجريبية ${n}`,
    name_en: `Sample task ${n}`,
    details: null,
    due_days: 3,
    assignee: { kind: 'ROLE', role_id: FINANCE_ROLE_ID },
    active: true,
    ready_made: false,
    updated_at: '2027-01-02T08:00:00Z',
    version: 1,
    ...patch,
  };
}

/** Invented tasks: some ready examples, and three of the company; the one of somebody who has left stands on a path. */
export function createCompanyTasksDb(approvals: ApprovalsDb, tasks?: StoredCompanyTask[]): CompanyTasksDb {
  const example = (n: number, module: StoredCompanyTask['module'], name_ar: string, name_en: string, patch: Partial<StoredCompanyTask> = {}) =>
    mockCompanyTask(n, { module, name_ar, name_en, ready_made: true, assignee: { kind: 'ROLE', role_id: HR_ADMIN.id }, ...patch });
  return {
    approvals,
    tasks: tasks ?? [
      example(1, 'CUSTODY', 'تجهيز العهدة وتسليمها', 'Prepare and hand over the item'),
      example(2, 'CUSTODY', 'استلام العهدة وفحصها', 'Take the item back and check it', { assignee: { kind: 'PERSON', membership_id: MOCK_HR } }),
      example(3, 'TICKETS', 'حجز تذكرة {employee}', 'Book the ticket of {employee}', { due_days: 2 }),
      example(4, 'TICKETS', 'سداد قيمة التذكرة', 'Pay for the ticket', { assignee: { kind: 'ROLE', role_id: FINANCE_ROLE_ID } }),
      example(5, 'LOANS', 'تحويل مبلغ السلفة', 'Transfer the loan amount', { assignee: { kind: 'ROLE', role_id: FINANCE_ROLE_ID }, due_days: 1 }),
      example(6, 'INSURANCE', 'تحديث بيانات التأمينات', 'Update the insurance record', { active: false }),
      mockCompanyTask(7, {
        module: 'LEAVE',
        name_ar: 'تسليم الأعمال قبل الإجازة',
        name_en: 'Hand over work before the leave',
        details: 'اكتب قائمة الأعمال المفتوحة، ومن يتابع كل عمل منها أثناء الإجازة.',
        assignee: { kind: 'PERSON', membership_id: MOCK_COLLEAGUE },
      }),
      mockCompanyTask(8, { module: 'LEAVE', name_ar: 'إبلاغ الاستقبال بالغياب', name_en: 'Tell the front desk', assignee: { kind: 'PERSON', membership_id: MOCK_MANAGER }, due_days: 0 }),
      mockCompanyTask(9, { name_ar: 'طلب بطاقة دخول مؤقتة', name_en: 'Order a temporary entry card', assignee: null }),
    ],
    paths: new Map(tasks ? [] : approvals.chains.slice(0, 2).map((chain, index) => [chain.id, { ids: index === 0 ? [7, 8].map(companyTaskId) : [companyTaskId(8)], version: 1 }])),
    gone: new Set(tasks ? [] : [MOCK_MANAGER]),
    manages: true,
    withheld: new Map(),
    awaited: new Set(),
  };
}

function problem(status: number, code: string, details: Detail[] = []) {
  return HttpResponse.json({ error: { code, message: code, request_id: null, details } }, { status });
}
const stale = () => problem(409, 'CONFLICT', [{ field: 'version', code: 'STATE_CHANGED' }]);

function doerOf(db: CompanyTasksDb, spec: Spec | null): Schemas['TaskDoer'] {
  if (!spec) return { kind: 'PERSON', person: null, role: null, missing: true, stand_in: HR_ADMIN };
  const { kind, membership_id, role_id } = spec;
  const person = membership_id ? { membership_id, employee: mockPersonOf(membership_id) } : null;
  const missing = kind === 'PERSON' && db.gone.has(membership_id ?? '');
  return { kind, person, role: ROLES.find((role) => role.id === role_id) ?? null, missing, stand_in: missing ? HR_ADMIN : null };
}

function usesOf(db: CompanyTasksDb, taskId: string): Schemas['CompanyTaskUse'][] {
  return db.approvals.chains
    .filter((chain) => db.paths.get(chain.id)?.ids.includes(taskId))
    .map((chain) => {
      const type = db.approvals.types.find((one) => one.id === chain.request_type_id);
      return {
        chain_id: chain.id,
        chain_name: chain.name,
        chain_active: chain.active,
        request_type_id: chain.request_type_id,
        request_type_name_ar: type?.name_ar ?? '',
        request_type_name_en: type?.name_en ?? '',
      };
    });
}

const viewOf = (db: CompanyTasksDb, task: StoredCompanyTask): CompanyTask => ({ ...task, assignee: doerOf(db, task.assignee), used_by: usesOf(db, task.id) });

function pathOf(db: CompanyTasksDb, chainId: string): Schemas['ChainTasks'] {
  const chain = db.approvals.chains.find((one) => one.id === chainId)!;
  const path = db.paths.get(chainId) ?? { ids: [], version: 0 };
  return {
    chain_id: chain.id,
    chain_name: chain.name,
    chain_active: chain.active,
    version: path.version,
    tasks: path.ids.flatMap((id) => db.tasks.filter((task) => task.id === id)).map((task) => viewOf(db, task)),
  };
}

function problemsOf(db: CompanyTasksDb, { name_ar, name_en, due_days, assignee }: Input, kept?: Spec | null): Detail[] {
  const found: Detail[] = [];
  for (const [field, text] of Object.entries({ name_ar, name_en })) {
    if (!text.trim()) found.push({ field, code: 'REQUIRED' });
    else if (text.trim().length < 3) found.push({ field, code: 'TOO_SHORT' });
    else if ([...text.matchAll(/\{([^}]*)\}/g)].some((match) => !['employee', 'record_number', 'date'].includes(match[1]!))) found.push({ field, code: 'UNKNOWN_PLACEHOLDER' });
  }
  if (due_days != null && (due_days < 0 || due_days > 365)) found.push({ field: 'due_days', code: 'OUT_OF_RANGE' });
  if (assignee === undefined) found.push({ field: 'assignee', code: 'REQUIRED' });
  const person = assignee?.membership_id;
  if (assignee?.kind === 'PERSON' && person && db.gone.has(person) && kept?.membership_id !== person) found.push({ field: 'assignee.membership_id', code: 'HAS_LEFT' });
  return found;
}

const stored = (input: Input) => ({
  module: input.module,
  name_ar: input.name_ar.trim(),
  name_en: input.name_en.trim(),
  details: input.details ?? null,
  due_days: input.due_days ?? 3,
  assignee: input.assignee,
});

/** The path a waiting request stands on: the mock keeps its steps only, so the first one of its type that is in use. */
function chainOf(db: CompanyTasksDb, request: MockRequest) {
  const own = db.approvals.chains.filter((chain) => chain.request_type_id === request.request_type_id && chain.active);
  return own.find((chain) => chain.condition === null) ?? own[0];
}

function opensFor(db: CompanyTasksDb, request: MockRequest): StoredCompanyTask[] {
  const chain = chainOf(db, request);
  return (chain ? (db.paths.get(chain.id)?.ids ?? []) : []).flatMap((id) => db.tasks.filter((task) => task.id === id && task.active));
}

/** An approved request opens the tasks of its path (after those of its type). */
export function linkCompanyTasks(db: CompanyTasksDb, tasks: TasksDb): void {
  const before = db.approvals.onClosed;
  db.approvals.onClosed = (request) => {
    before?.(request);
    if (request.status !== 'APPROVED') return;
    for (const task of opensFor(db, request)) {
      const title = task.name_ar.replaceAll('{employee}', request.subject?.full_name_ar ?? '').trim();
      addOpenedTask(tasks, { title, requestId: request.id, subject: request.subject, byRole: task.assignee?.kind !== 'PERSON', dueDays: task.due_days, rule: { id: task.id, name_ar: task.name_ar, name_en: task.name_en } });
    }
  };
}

export function createCompanyTasksHandlers(db: CompanyTasksDb): RequestHandler[] {
  const find = (id: unknown) => db.tasks.find((task) => task.id === id);
  const guarded = <T extends unknown[]>(run: (...args: T) => Response | Promise<Response>) => (...args: T) => (db.manages ? run(...args) : problem(403, 'PERMISSION_DENIED'));
  return [
    http.get(
      '*/v1/company-tasks',
      guarded(() => {
        const items = [...db.tasks].sort((a, b) => ORDER.indexOf(a.module) - ORDER.indexOf(b.module) || a.name_ar.localeCompare(b.name_ar, 'ar')).map((task) => viewOf(db, task));
        return HttpResponse.json({ items } satisfies Schemas['CompanyTaskList']);
      }),
    ),
    http.post(
      '*/v1/company-tasks',
      guarded(async ({ request }: { request: Request }) => {
        const input = (await request.json()) as Input;
        const problems = problemsOf(db, input);
        if (problems.length > 0) return problem(400, 'VALIDATION_FAILED', problems);
        const task = mockCompanyTask(100 + db.tasks.length, stored(input));
        db.tasks.push(task);
        return HttpResponse.json(viewOf(db, task), { status: 201 });
      }),
    ),
    http.put(
      '*/v1/company-tasks/:id',
      guarded(async ({ params, request }: { params: Record<string, unknown>; request: Request }) => {
        const input = (await request.json()) as Input;
        const task = find(params.id);
        if (!task) return problem(404, 'NOT_FOUND');
        if (input.version !== task.version) return stale();
        const problems = problemsOf(db, input, task.assignee);
        if (problems.length > 0) return problem(400, 'VALIDATION_FAILED', problems);
        Object.assign(task, stored(input), { version: task.version + 1 });
        return HttpResponse.json(viewOf(db, task));
      }),
    ),
    http.delete(
      '*/v1/company-tasks/:id',
      guarded(({ params, request }: { params: Record<string, unknown>; request: Request }) => {
        const task = find(params.id);
        if (!task) return problem(404, 'NOT_FOUND');
        if (usesOf(db, task.id).length > 0) return problem(409, 'CONFLICT', [{ field: 'task', code: 'IN_USE' }]);
        if (db.awaited.has(task.id)) return problem(409, 'CONFLICT', [{ field: 'task', code: 'WAITING_REQUESTS' }]);
        if (Number(new URL(request.url).searchParams.get('version')) !== task.version) return stale();
        db.tasks = db.tasks.filter((one) => one !== task);
        return new HttpResponse(null, { status: 204 });
      }),
    ),
    http.post(
      '*/v1/company-tasks/:id/active',
      guarded(async ({ params, request }: { params: Record<string, unknown>; request: Request }) => {
        const input = (await request.json()) as Schemas['CompanyTaskActiveInput'];
        const task = find(params.id);
        if (!task) return problem(404, 'NOT_FOUND');
        if (input.version !== task.version) return stale();
        Object.assign(task, { active: input.active, version: task.version + 1 });
        return HttpResponse.json(viewOf(db, task));
      }),
    ),
    http.get(
      '*/v1/approvals/request-types/:id/chain-tasks',
      guarded(({ params }: { params: Record<string, unknown> }) => {
        const chains = db.approvals.chains.filter((chain) => chain.request_type_id === params.id).sort((a, b) => b.priority - a.priority);
        return HttpResponse.json({ items: chains.map((chain) => pathOf(db, chain.id)) } satisfies Schemas['ChainTasksList']);
      }),
    ),
    http.put(
      '*/v1/approvals/chains/:id/tasks',
      guarded(async ({ params, request }: { params: Record<string, unknown>; request: Request }) => {
        const input = (await request.json()) as Schemas['ChainTasksInput'];
        const id = String(params.id);
        if (!db.approvals.chains.some((chain) => chain.id === id)) return problem(404, 'NOT_FOUND');
        const problems = input.task_ids.flatMap((taskId, index) => (find(taskId) ? [] : [{ field: `task_ids[${index}]`, code: 'NOT_FOUND' }]));
        if (problems.length > 0) return problem(400, 'VALIDATION_FAILED', problems);
        if (input.version !== (db.paths.get(id)?.version ?? 0)) return stale();
        db.paths.set(id, { ids: input.task_ids, version: input.version + 1 });
        return HttpResponse.json(pathOf(db, id));
      }),
    ),
    // For whoever may open the request: no right of the tasks is needed.
    http.get('*/v1/approvals/requests/:id/tasks-after-approval', ({ params }) => {
      const request = db.approvals.requests.find((one) => one.id === params.id);
      if (!request) return problem(404, 'NOT_FOUND');
      if (request.status !== 'IN_APPROVAL') return HttpResponse.json({ waiting: false, withheld: false, items: [] } satisfies Schemas['UpcomingTasks']);
      const fill = (text: string, name?: string) => text.replaceAll('{employee}', name ?? '').trim();
      const ofType = (db.rules?.rules ?? [])
        .filter((rule) => rule.enabled && rule.event_code === 'REQUEST_APPROVED')
        .filter(({ condition }) => !condition?.request_type_codes?.length || condition.request_type_codes.includes(request.request_type_code))
        .flatMap((rule) => rule.lines)
        .map((line): Schemas['UpcomingTask'] => {
          const title = fill(line.title ?? '', request.subject?.full_name_ar);
          return { title_ar: title, title_en: title, title_key: null, origin: 'TYPE', doer: doerOf(db, line.assignee), due_days: line.due?.days ?? 3, after_another: line.after != null, conditional: line.after != null && line.condition != null };
        });
      const leftOut = db.withheld.get(request.id);
      const ofPath = opensFor(db, request).filter((task) => !leftOut?.includes(task.id)).map(
        (task): Schemas['UpcomingTask'] => ({
          title_ar: fill(task.name_ar, request.subject?.full_name_ar),
          title_en: fill(task.name_en, request.subject?.full_name_en),
          title_key: null,
          origin: 'CHAIN',
          doer: doerOf(db, task.assignee),
          due_days: task.due_days,
          after_another: false,
          conditional: false,
        }),
      );
      // Without the right on tasks: which role gets it, not who is missing.
      const items = [...ofType, ...ofPath].map((item) => (item.doer.missing && !db.manages ? { ...item, doer: { ...item.doer, person: null } } : item));
      return HttpResponse.json({ waiting: true, withheld: leftOut !== undefined, items } satisfies Schemas['UpcomingTasks']);
    }),
  ];
}
