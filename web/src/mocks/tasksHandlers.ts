import type { Schemas } from '@datropix/api-client';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type { PeopleDb } from './peopleData';

type Task = Schemas['Task'];
type TaskMember = Schemas['TaskMember'];
type TaskComment = Schemas['TaskComment'];
type TaskEvent = Schemas['TaskEvent'];
type TaskState = Schemas['TaskState'];

/** The synthetic signed-in user of mock mode and of the tasks tests. */
export const MOCK_ME = '44444444-4444-4444-8444-444444444444';
export const MOCK_OTHER = '55555555-5555-4555-8555-555555555555';
export const FINANCE_ROLE_ID = '6a000000-0000-4000-8000-000000000001';

export interface TasksDb {
  tasks: Task[];
  comments: Map<string, TaskComment[]>;
  events: Map<string, TaskEvent[]>;
  today: string;
  /** What the mock "server" says about record access (D3): ids the caller may NOT read. */
  hiddenRecords: Set<string>;
  /** What a hidden record is about, for whoever does the task (T-0230), by record id. */
  briefs: Map<string, NonNullable<NonNullable<Task['record_summary']>['brief']>>;
  seq: number;
  /** Tasks whose result goes to the mock caller (`view=RECEIVED`, once they are done). */
  toldMe: Set<string>;
  /** The mock caller may read every task; without it he sees a task of `toldMe` cut to its result. */
  readsAll: boolean;
  /** Runs after a task is done: the rules open what comes after it. */
  onDone?: (task: Task) => void;
  /** `GET /v1/tasks/assignees` (D6 list of the mock caller). */
  assignees: Schemas['TaskAssigneeOptions'];
}

function addDays(date: string, days: number): string {
  const at = new Date(`${date}T00:00:00Z`);
  at.setUTCDate(at.getUTCDate() + days);
  return at.toISOString().slice(0, 10);
}

function diffDays(from: string, to: string): number {
  return Math.round((Date.parse(`${to}T00:00:00Z`) - Date.parse(`${from}T00:00:00Z`)) / 86_400_000);
}

export function taskId(n: number): string {
  return `7a000000-0000-4000-8000-${String(n).padStart(12, '0')}`;
}

const ROLE_FINANCE: Schemas['TaskRoleRef'] = { id: FINANCE_ROLE_ID, code: 'finance_officer', name_ar: 'مسؤول المالية', name_en: 'Finance officer' };

function member(membershipId: string, employee: Schemas['EmployeeRef'] | null = null): TaskMember {
  return { membership_id: membershipId, employee };
}

const OPEN: readonly TaskState[] = ['OPEN', 'IN_PROGRESS', 'WAITING'];

/** Recomputes the derived fields (overdue, due soon, actions) the way the server would for the caller. */
function refresh(db: TasksDb, task: Task): Task {
  const open = OPEN.includes(task.state);
  const overdue = open && task.due_on ? diffDays(task.due_on, db.today) : null;
  const assigneeIsMe = task.assignee?.membership_id === MOCK_ME;
  const creatorIsMe = task.creator?.membership_id === MOCK_ME;
  const poolMember = task.in_pool && task.pool_role?.id === FINANCE_ROLE_ID;
  const manual = task.source === 'MANUAL';
  task.overdue_days = overdue !== null && overdue >= 0 ? overdue : null;
  task.due_soon = open && overdue !== null && overdue < 0 && overdue >= -2;
  task.checklist_total = task.checklist.length;
  task.checklist_done = task.checklist.filter((i) => i.done).length;
  task.record_summary = task.record
    ? db.hiddenRecords.has(task.record.id)
      ? { type: task.record.type, id: task.record.id, access: false, state: null, number: null, facts: [], brief: db.briefs.get(task.record.id) ?? null }
      : (task.record_summary ?? { type: task.record.type, id: task.record.id, access: true, state: 'APPROVED', number: 'L-118', facts: [] })
    : null;
  task.actions = {
    take: open && !!poolMember,
    start: open && assigneeIsMe && task.state !== 'IN_PROGRESS',
    done: open && assigneeIsMe && task.proof_mode === 'SELF',
    wait: open && assigneeIsMe && task.state !== 'WAITING',
    reopen: !open && task.closed_as !== 'PROVEN',
    reassign: open && (creatorIsMe || assigneeIsMe || !manual),
    remind: open && creatorIsMe && !assigneeIsMe,
    edit: open && manual && creatorIsMe,
    close_unproven: open && task.proof_mode === 'RECORD',
    cancel: open && (creatorIsMe || !manual),
    stop_repeat: !!task.series_id && creatorIsMe,
    comment: true,
  };
  return task;
}

function blankTask(db: TasksDb, n: number, patch: Partial<Task>): Task {
  const now = `${db.today}T06:00:00Z`;
  return refresh(db, {
    id: taskId(n),
    number: `TSK-2026-${String(n).padStart(6, '0')}`,
    title: 'مهمة',
    title_key: null,
    details: null,
    state: 'OPEN',
    priority: 'NORMAL',
    source: 'MANUAL',
    record: null,
    record_summary: null,
    subject: null,
    requester: null,
    creator: member(MOCK_ME),
    rule: null,
    template_id: null,
    series_id: null,
    assignee: member(MOCK_ME),
    pool_role: null,
    in_pool: false,
    due_on: null,
    due_at: null,
    overdue_days: null,
    due_soon: false,
    proof_mode: 'SELF',
    proof_state: null,
    closed_as: null,
    closed_at: null,
    closed_by: null,
    close_reason: null,
    waiting_reason: null,
    reassign_allowed: true,
    last_reminded_at: null,
    checklist: [],
    checklist_total: 0,
    checklist_done: 0,
    actions: {
      take: false,
      start: false,
      done: false,
      wait: false,
      reopen: false,
      reassign: false,
      remind: false,
      edit: false,
      close_unproven: false,
      cancel: false,
      stop_repeat: false,
      comment: true,
    },
    created_at: now,
    updated_at: now,
    version: 1,
    ...patch,
  } satisfies Task);
}

/**
 * A fresh synthetic tasks set: a record-proven loan task in the finance pool (overdue 1 day), a
 * started manual task with a checklist, a waiting task, a task I gave to someone else, a DONE task.
 */
export function createTasksDb({ people, today }: { people: PeopleDb; today?: string }): TasksDb {
  const day = today ?? people.today;
  const db: TasksDb = {
    tasks: [],
    comments: new Map(),
    events: new Map(),
    today: day,
    toldMe: new Set(),
    readsAll: true,
    hiddenRecords: new Set(),
    briefs: new Map(),
    seq: 100,
    assignees: { people: [], roles: [] },
  };
  const ref = (i: number): Schemas['EmployeeRef'] => {
    const e = people.employees[i]!;
    return { id: e.id, employee_code: e.employee_code, full_name_ar: e.full_name_ar, full_name_en: e.full_name_en };
  };
  db.assignees = {
    people: [
      { membership_id: MOCK_ME, employee: null },
      { membership_id: MOCK_OTHER, employee: ref(2) },
    ],
    roles: [ROLE_FINANCE],
  };
  db.tasks.push(
    blankTask(db, 1, {
      title: 'صرف سلفة',
      title_key: 'tasks.auto.loan_disburse',
      source: 'LOAN',
      priority: 'HIGH',
      record: { type: 'LOAN', id: '7b000000-0000-4000-8000-000000000001' },
      record_summary: {
        type: 'LOAN',
        id: '7b000000-0000-4000-8000-000000000001',
        access: true,
        state: 'APPROVED',
        number: 'L-118',
        facts: [{ code: 'principal', text: null, money: 500_000, date: null }],
      },
      subject: ref(0),
      requester: member(MOCK_OTHER, ref(0)),
      creator: null,
      rule: { id: '7c000000-0000-4000-8000-000000000001', name_ar: 'صرف السلف المعتمدة', name_en: 'Disburse approved loans' },
      assignee: null,
      pool_role: ROLE_FINANCE,
      in_pool: true,
      due_on: addDays(day, -1),
      proof_mode: 'RECORD',
      proof_state: 'DISBURSED',
      reassign_allowed: true,
    }),
    blankTask(db, 2, {
      title: 'تجهيز مكتب الموظف الجديد',
      state: 'IN_PROGRESS',
      subject: ref(1),
      due_on: addDays(day, 5),
      checklist: [
        { id: '7d000000-0000-4000-8000-000000000001', position: 1, text: 'تجهيز الجهاز', done: true, done_at: `${day}T07:00:00Z`, done_by: member(MOCK_ME) },
        { id: '7d000000-0000-4000-8000-000000000002', position: 2, text: 'إنشاء البريد', done: false, done_at: null, done_by: null },
      ],
    }),
    blankTask(db, 3, {
      title: 'متابعة توقيع العقد',
      state: 'WAITING',
      waiting_reason: 'بانتظار توقيع الموظف',
      due_on: day,
    }),
    blankTask(db, 4, {
      title: 'مراجعة ملف التأمينات',
      assignee: member(MOCK_OTHER, ref(2)),
      due_on: addDays(day, 1),
    }),
    blankTask(db, 5, {
      title: 'جمع نماذج التقييم',
      state: 'DONE',
      closed_as: 'SELF',
      closed_at: `${day}T08:00:00Z`,
      closed_by: member(MOCK_ME),
    }),
  );
  for (const task of db.tasks) {
    db.events.set(task.id, [
      { id: `${task.id.slice(0, -4)}e001`, kind: 'CREATED', actor: task.creator, rule: task.rule, from_value: null, to_value: null, reason: null, at: task.created_at },
    ]);
    db.comments.set(task.id, []);
  }
  return db;
}

const asked = (key: string, field_type: Schemas['FormField']['field_type'], label_ar: string, label_en: string, more: Partial<Schemas['FormField']> = {}) =>
  ({ key, field_type, label_ar, label_en, required: true, ...more }) as Schemas['FormField'];

export const COVER_TASK = taskId(51);
export const HANDOVER_TASK = taskId(52);

/** Two steps of one plan: the first is done and named the cover person, the second asks for its own answers. */
export function seedAnswerTasks(db: TasksDb): void {
  const employee = db.assignees.people.find((one) => one.employee)?.employee ?? null;
  const cover = [asked('f1', 'SHORT_TEXT', 'اسم من يغطي العمل', 'Who covers the work', { max_length: 100 })];
  const rule = { id: '7c000000-0000-4000-8000-000000000009', name_ar: 'تسليم العمل قبل الإجازة', name_en: 'Handover before leave' };
  const first = blankTask(db, 51, {
    title: 'تحديد من يغطي العمل', source: 'REQUEST', creator: null, rule, subject: employee, state: 'DONE', closed_as: 'SELF',
    closed_at: `${db.today}T08:30:00Z`, closed_by: member(MOCK_OTHER, employee), assignee: member(MOCK_OTHER, employee),
    result_fields: cover, result: { f1: 'خالد من فريق الدعم' } as unknown as Task['result'],
  });
  const second = blankTask(db, 52, {
    title: 'تسليم الأجهزة والصلاحيات', source: 'REQUEST', creator: null, rule, subject: employee, due_on: addDays(db.today, 2),
    result_fields: [
      asked('f1', 'YES_NO', 'هل سُلّمت الأجهزة؟', 'Were the devices handed over?'),
      asked('f2', 'DATE', 'تاريخ التسليم', 'Handover date'),
      asked('f3', 'LONG_TEXT', 'ملاحظات', 'Notes', { required: false, max_length: 500 }),
    ],
    previous_results: [
      { task_id: first.id, number: first.number, title: first.title, closed_by: first.closed_by, closed_at: first.closed_at, result_fields: cover, result: first.result! },
    ],
  });
  db.toldMe.add(first.id);
  for (const task of [first, second]) {
    db.tasks.push(task);
    db.events.set(task.id, []);
    db.comments.set(task.id, []);
  }
}

/** A task an approval opened (demo + tests of the request page). */
export function addOpenedTask(
  db: TasksDb,
  opened: {
    title: string;
    requestId: string;
    subject: Schemas['EmployeeRef'] | null;
    byRole: boolean;
    dueDays: number;
    rule: Schemas['TaskRuleRef'];
    asks?: Task['result_fields'];
    /** A task of an exit plan hangs on the settlement of the exit case (T-0258), not on a request. */
    settlementId?: string;
  },
): Task {
  db.seq += 1;
  const task = blankTask(db, db.seq, {
    title: opened.title,
    source: opened.settlementId ? 'OFFBOARDING' : 'REQUEST',
    record: opened.settlementId ? { type: 'EOS_SETTLEMENT', id: opened.settlementId } : { type: 'REQUEST', id: opened.requestId },
    subject: opened.subject,
    creator: null,
    rule: opened.rule,
    assignee: opened.byRole ? null : member(MOCK_ME),
    pool_role: opened.byRole ? ROLE_FINANCE : null,
    in_pool: opened.byRole,
    due_on: addDays(db.today, opened.dueDays),
    result_fields: opened.asks ?? [],
  });
  db.tasks.unshift(task);
  db.events.set(task.id, []);
  db.comments.set(task.id, []);
  return task;
}

function notFound() {
  return HttpResponse.json({ error: { code: 'NOT_FOUND', message: 'not found', request_id: null, details: [] } }, { status: 404 });
}
function invalid(details: Array<{ field: string; code: string }>) {
  return HttpResponse.json({ error: { code: 'VALIDATION_FAILED', message: 'invalid', request_id: null, details } }, { status: 422 });
}
/** Like the server (`tasks::conflict`): 409 `CONFLICT`, the reason is the code of the `task` detail. */
function conflict(code: string) {
  return HttpResponse.json({ error: { code: 'CONFLICT', message: code, request_id: null, details: [{ field: 'task', code }] } }, { status: 409 });
}

const LIST_FIELDS = [
  'id', 'number', 'title', 'title_key', 'state', 'priority', 'source', 'record', 'subject', 'assignee', 'pool_role',
  'in_pool', 'due_on', 'due_at', 'overdue_days', 'due_soon', 'proof_mode', 'proof_state', 'closed_as', 'waiting_reason',
  'checklist_total', 'checklist_done', 'series_id', 'created_at', 'updated_at', 'version',
] as const satisfies ReadonlyArray<keyof Schemas['TaskListItem']>;

/** A list row carries only the `TaskListItem` fields (no details, comments or checklist text). */
function listItem(task: Task): Schemas['TaskListItem'] {
  const row = Object.fromEntries(LIST_FIELDS.map((key) => [key, task[key]])) as Schemas['TaskListItem'];
  return { ...row, asks_result: (task.result_fields?.length ?? 0) > 0 };
}

/** What the server leaves of a task for a receiver of its result. */
const CUT = {
  priority: 'NORMAL', source: 'MANUAL', proof_mode: 'SELF', record: null, subject: null, assignee: null, pool_role: null, in_pool: false,
  due_on: null, due_at: null, overdue_days: null, due_soon: false, proof_state: null, closed_as: null, waiting_reason: null,
  checklist_total: 0, checklist_done: 0, series_id: null, result_only: true,
} as const satisfies Partial<Schemas['TaskListItem']>;

function onlyResult(task: Task): Task {
  return {
    ...task, ...CUT,
    details: null, record_summary: null, requester: null, creator: null, rule: null, template_id: null, series: null, close_reason: null,
    reassign_allowed: false, last_reminded_at: null, checklist: [], previous_results: [],
    actions: Object.fromEntries(Object.keys(task.actions).map((key) => [key, false])) as unknown as Task['actions'],
    result: task.state === 'DONE' ? task.result : null,
  };
}

/** `view=RECEIVED` takes only `state`, `q` and the page. */
const RECEIVED_PARAMS = ['view', 'include_closed', 'state', 'q', 'limit', 'cursor'];

function event(db: TasksDb, task: Task, kind: Schemas['TaskEventKind'], extra: Partial<TaskEvent> = {}) {
  db.seq += 1;
  const list = db.events.get(task.id) ?? [];
  list.push({ id: taskId(9000 + db.seq), kind, actor: member(MOCK_ME), rule: null, from_value: null, to_value: null, reason: null, at: new Date().toISOString(), ...extra });
  db.events.set(task.id, list);
}

function bump(db: TasksDb, task: Task) {
  task.version += 1;
  task.updated_at = new Date().toISOString();
  refresh(db, task);
}

/** The task endpoints of the T-0148 contract over an in-memory list (tests + `vite --mode mock`). */
export function createTasksHandlers(db: TasksDb): RequestHandler[] {
  const find = (id: string | readonly string[] | undefined) => db.tasks.find((t) => t.id === id);
  const visible = (view: string, task: Task) => {
    if (view === 'GIVEN') return task.source === 'MANUAL' && task.creator?.membership_id === MOCK_ME;
    if (view === 'ALL') return true;
    if (view === 'RECEIVED') return task.state === 'DONE' && db.toldMe.has(task.id);
    return task.assignee?.membership_id === MOCK_ME || (task.in_pool && task.pool_role?.id === FINANCE_ROLE_ID);
  };

  function act(id: string, run: (task: Task, body: Schemas['TaskDoneInput']) => Response | void) {
    return async ({ request }: { request: Request }) => {
      const task = find(id);
      if (!task) return notFound();
      const body = (await request.json().catch(() => ({}))) as Schemas['TaskDoneInput'];
      if (typeof body.version === 'number' && body.version !== task.version) return conflict('STATE_CHANGED');
      const refused = run(task, body);
      if (refused) return refused;
      bump(db, task);
      return HttpResponse.json(task);
    };
  }

  return [
    http.get('*/v1/tasks/assignees', () => HttpResponse.json(db.assignees)),
    http.get('*/v1/tasks/summary', () => {
      const all = db.tasks.map((t) => refresh(db, t));
      const mine = all.filter((t) => visible('MINE', t) && OPEN.includes(t.state));
      const open = all.filter((t) => OPEN.includes(t.state));
      return HttpResponse.json({
        mine_open: mine.length,
        mine_overdue: mine.filter((t) => (t.overdue_days ?? 0) > 0).length,
        mine_due_today: mine.filter((t) => t.overdue_days === 0).length,
        mine_pool: mine.filter((t) => t.in_pool).length,
        given_open: open.filter((t) => visible('GIVEN', t)).length,
        nav_badge: mine.filter((t) => t.overdue_days !== null).length,
        all_open: open.length,
        all_overdue: open.filter((t) => (t.overdue_days ?? 0) > 0).length,
        all_pool: open.filter((t) => t.in_pool).length,
      } satisfies Schemas['TaskSummary']);
    }),
    http.get('*/v1/task-templates', () => HttpResponse.json({ items: [] } satisfies Schemas['TaskTemplateList'])),
    http.get('*/v1/tasks', ({ request }) => {
      const q = new URL(request.url).searchParams;
      const view = q.get('view') ?? 'MINE';
      const refused = view === 'RECEIVED' ? [...q.keys()].filter((key) => !RECEIVED_PARAMS.includes(key)) : [];
      if (refused.length > 0) return invalid(refused.map((field) => ({ field, code: 'NOT_ALLOWED' })));
      const state = q.get('state');
      const text = (q.get('q') ?? '').toLowerCase();
      let rows = db.tasks.map((t) => refresh(db, t)).filter((t) => visible(view, t));
      rows = state ? rows.filter((t) => t.state === state) : q.get('include_closed') === 'true' || view === 'RECEIVED' ? rows : rows.filter((t) => OPEN.includes(t.state));
      for (const key of ['source', 'priority', 'proof_mode'] as const) {
        const value = q.get(key);
        if (value) rows = rows.filter((t) => t[key] === value);
      }
      if (q.get('pool_only') === 'true') rows = rows.filter((t) => t.in_pool);
      const due = q.get('due');
      if (due === 'OVERDUE') rows = rows.filter((t) => (t.overdue_days ?? 0) > 0);
      if (due === 'TODAY') rows = rows.filter((t) => t.overdue_days === 0);
      if (due === 'NONE') rows = rows.filter((t) => !t.due_on);
      const subject = q.get('subject_employee_id');
      if (subject) rows = rows.filter((t) => t.subject?.id === subject);
      const record = q.get('record_id');
      if (record) rows = rows.filter((t) => t.record?.id === record && t.record.type === q.get('record_type'));
      if (text) rows = rows.filter((t) => t.title.toLowerCase().includes(text) || t.number.toLowerCase().includes(text));
      const limit = Number(q.get('limit') ?? 50);
      const start = Number(q.get('cursor') ?? 0);
      const page = rows.slice(start, start + limit);
      const more = start + limit < rows.length;
      return HttpResponse.json({
        items: page.map((task) => (view === 'RECEIVED' ? { ...listItem(task), ...CUT } : listItem(task))),
        page: { has_more: more, next_cursor: more ? String(start + limit) : null },
      } satisfies Schemas['TaskPage']);
    }),
    http.post('*/v1/tasks/bulk', async ({ request }) => {
      const body = (await request.json()) as Schemas['TaskBulkInput'];
      const items = body.ids.map((id) => {
        const task = find(id);
        if (!task) return { id, ok: false, code: 'NOT_FOUND' };
        if (!OPEN.includes(task.state)) return { id, ok: false, code: 'NOT_ALLOWED' };
        if (body.action === 'CANCEL') {
          task.state = 'CANCELLED';
          task.closed_as = 'MANUAL';
          task.close_reason = body.reason ?? null;
        } else if (body.action === 'CHANGE_DUE') task.due_on = body.due_on ?? null;
        else if (body.assignee_membership_id) {
          task.assignee = member(body.assignee_membership_id);
          task.in_pool = false;
        }
        bump(db, task);
        return { id, ok: true, code: null };
      });
      return HttpResponse.json({
        items,
        ok_count: items.filter((i) => i.ok).length,
        failed_count: items.filter((i) => !i.ok).length,
      } satisfies Schemas['TaskBulkResult']);
    }),
    http.post('*/v1/tasks', async ({ request }) => {
      const body = (await request.json()) as Schemas['NewTaskInput'];
      db.seq += 1;
      const task = blankTask(db, db.seq, {
        title: body.title,
        details: body.details ?? null,
        priority: body.priority ?? 'NORMAL',
        due_on: body.due_on ?? null,
        due_at: body.due_at ?? null,
        assignee: body.assignee_membership_id ? member(body.assignee_membership_id) : null,
        pool_role: body.pool_role_id ? { ...ROLE_FINANCE, id: body.pool_role_id } : null,
        in_pool: !!body.pool_role_id,
        record: body.record ?? null,
        proof_mode: body.close_on_record ? 'RECORD' : body.checklist_closes ? 'CHECKLIST' : 'SELF',
        series_id: body.repeat ? taskId(8000 + db.seq) : null,
        checklist: (body.checklist ?? []).map((text, i) => ({
          id: taskId(7000 + db.seq * 10 + i),
          position: i + 1,
          text,
          done: false,
          done_at: null,
          done_by: null,
        })),
      });
      db.tasks.unshift(task);
      db.events.set(task.id, []);
      db.comments.set(task.id, []);
      event(db, task, 'CREATED');
      return HttpResponse.json(task, { status: 201 });
    }),
    http.get('*/v1/tasks/:id/comments', ({ params }) =>
      find(params.id) ? HttpResponse.json({ items: db.comments.get(String(params.id)) ?? [], page: { has_more: false, next_cursor: null } }) : notFound(),
    ),
    http.post('*/v1/tasks/:id/comments', async ({ params, request }) => {
      const task = find(params.id);
      if (!task) return notFound();
      const body = (await request.json()) as Schemas['TaskCommentInput'];
      db.seq += 1;
      const comment: TaskComment = {
        id: taskId(6000 + db.seq),
        author: member(MOCK_ME),
        body: body.body,
        mentions: body.mentions ?? [],
        created_at: new Date().toISOString(),
        edited_at: null,
        deleted: false,
        own: true,
      };
      db.comments.get(task.id)?.push(comment);
      return HttpResponse.json(comment, { status: 201 });
    }),
    http.patch('*/v1/tasks/:id/comments/:cid', async ({ params, request }) => {
      const comment = db.comments.get(String(params.id))?.find((c) => c.id === params.cid);
      if (!comment) return notFound();
      const body = (await request.json()) as Schemas['TaskCommentUpdateInput'];
      comment.body = body.body;
      comment.edited_at = new Date().toISOString();
      return HttpResponse.json(comment);
    }),
    http.delete('*/v1/tasks/:id/comments/:cid', ({ params }) => {
      const comment = db.comments.get(String(params.id))?.find((c) => c.id === params.cid);
      if (!comment) return notFound();
      comment.body = null;
      comment.deleted = true;
      return new HttpResponse(null, { status: 204 });
    }),
    http.get('*/v1/tasks/:id/events', ({ params }) =>
      find(params.id) ? HttpResponse.json({ items: db.events.get(String(params.id)) ?? [], page: { has_more: false, next_cursor: null } }) : notFound(),
    ),
    http.put('*/v1/tasks/:id/checklist', async ({ params, request }) => {
      const task = find(params.id);
      if (!task) return notFound();
      const body = (await request.json()) as Schemas['TaskChecklistInput'];
      task.checklist = body.items.map((item, i) => {
        const old = task.checklist.find((c) => c.id === item.id);
        return old ? { ...old, text: item.text, position: i + 1 } : { id: taskId(5000 + i + db.seq * 10), position: i + 1, text: item.text, done: false, done_at: null, done_by: null };
      });
      event(db, task, 'CHECKLIST_CHANGED');
      bump(db, task);
      return HttpResponse.json(task);
    }),
    http.patch('*/v1/tasks/:id/checklist/:item', async ({ params, request }) => {
      const task = find(params.id);
      const item = task?.checklist.find((c) => c.id === params.item);
      if (!task || !item) return notFound();
      const body = (await request.json()) as Schemas['TaskChecklistTickInput'];
      item.done = body.done;
      item.done_at = body.done ? new Date().toISOString() : null;
      item.done_by = body.done ? member(MOCK_ME) : null;
      event(db, task, body.done ? 'CHECKLIST_TICKED' : 'CHECKLIST_UNTICKED');
      if (task.proof_mode === 'CHECKLIST' && task.checklist.every((c) => c.done)) {
        task.state = 'DONE';
        task.closed_as = 'CHECKLIST';
        event(db, task, 'DONE');
      }
      bump(db, task);
      return HttpResponse.json(task);
    }),
    http.post('*/v1/tasks/:id/reassign', async ({ params, request }) => {
      const task = find(params.id);
      if (!task) return notFound();
      const body = (await request.json()) as Schemas['TaskReassignInput'];
      if (typeof body.version === 'number' && body.version !== task.version) return conflict('STATE_CHANGED');
      const from = task.assignee?.membership_id ?? task.pool_role?.id ?? null;
      task.assignee = body.assignee_membership_id ? member(body.assignee_membership_id) : null;
      task.in_pool = !body.assignee_membership_id;
      if (body.pool_role_id) task.pool_role = { ...ROLE_FINANCE, id: body.pool_role_id };
      event(db, task, 'REASSIGNED', { from_value: from, to_value: body.assignee_membership_id ?? body.pool_role_id ?? null, reason: body.reason ?? null });
      bump(db, task);
      return HttpResponse.json(task);
    }),
    http.post('*/v1/tasks/:id/:action', async (info) => {
      const id = String(info.params.id);
      const action = String(info.params.action);
      const handler = act(id, (task, body) => {
        switch (action) {
          case 'take':
            if (!task.in_pool) return conflict('STATE_CHANGED');
            task.assignee = member(MOCK_ME);
            task.in_pool = false;
            event(db, task, 'TAKEN');
            return;
          case 'start':
            task.state = 'IN_PROGRESS';
            task.waiting_reason = null;
            event(db, task, 'STARTED');
            return;
          case 'wait':
            task.state = 'WAITING';
            task.waiting_reason = body.reason ?? null;
            event(db, task, 'WAITING', { reason: body.reason ?? null });
            return;
          case 'done':
            if (task.proof_mode === 'RECORD') return conflict('NEEDS_PROOF');
            if (task.proof_mode === 'CHECKLIST') return conflict('NEEDS_CHECKLIST');
            if (task.result_fields?.length) {
              if (task.checklist.some((item) => !item.done)) return conflict('NEEDS_CHECKLIST');
              const missing = task.result_fields.filter((field) => field.required && !field.show_if && !(field.key! in (body.result ?? {})));
              if (missing.length) return invalid(missing.map((field) => ({ field: `result.${field.key}`, code: 'REQUIRED' })));
              task.result = body.result ?? {};
            }
            task.state = 'DONE';
            task.closed_as = 'SELF';
            task.closed_at = new Date().toISOString();
            task.closed_by = member(MOCK_ME);
            event(db, task, 'DONE');
            db.onDone?.(task);
            return;
          case 'reopen':
            if (task.closed_as === 'PROVEN') return conflict('NOT_REOPENABLE');
            task.state = 'OPEN';
            task.closed_as = null;
            task.closed_at = null;
            task.closed_by = null;
            event(db, task, 'REOPENED', { reason: body.reason ?? null });
            return;
          case 'cancel':
            task.state = 'CANCELLED';
            task.closed_as = 'MANUAL';
            task.close_reason = body.reason ?? null;
            event(db, task, 'CANCELLED', { reason: body.reason ?? null });
            return;
          case 'close-unproven':
            task.state = 'DONE';
            task.closed_as = 'UNPROVEN';
            task.close_reason = body.reason ?? null;
            event(db, task, 'CLOSED_UNPROVEN', { reason: body.reason ?? null });
            return;
          case 'remind':
            if (task.last_reminded_at) return conflict('REMINDED_RECENTLY');
            task.last_reminded_at = new Date().toISOString();
            event(db, task, 'REMINDER_SENT');
            return;
          default:
            return notFound();
        }
      });
      return handler(info);
    }),
    http.post('*/v1/task-series/:id/stop', ({ params }) => {
      const task = db.tasks.find((t) => t.series_id === params.id);
      if (!task) return notFound();
      event(db, task, 'SERIES_STOPPED');
      return HttpResponse.json({
        id: String(params.id),
        frequency: 'WEEKLY',
        interval_days: null,
        weekdays: [1],
        month_day: null,
        ends: 'NEVER',
        ends_after: null,
        ends_on: null,
        occurrences: 1,
        next_due_on: null,
        stopped_at: new Date().toISOString(),
      } satisfies Schemas['TaskSeries']);
    }),
    http.get('*/v1/tasks/:id', ({ params }) => {
      const task = find(params.id);
      if (!task) return notFound();
      const cut = !db.readsAll && db.toldMe.has(task.id) && !visible('MINE', task) && !visible('GIVEN', task);
      return HttpResponse.json(cut ? onlyResult(refresh(db, task)) : refresh(db, task));
    }),
    http.patch('*/v1/tasks/:id', async ({ params, request }) => {
      const task = find(params.id);
      if (!task) return notFound();
      const body = (await request.json()) as Schemas['TaskUpdateInput'];
      if (body.version !== task.version) return conflict('STATE_CHANGED');
      if (body.due_on !== task.due_on) event(db, task, 'DUE_CHANGED', { from_value: task.due_on, to_value: body.due_on ?? null });
      Object.assign(task, { title: body.title, details: body.details ?? null, due_on: body.due_on ?? null, due_at: body.due_at ?? null, priority: body.priority });
      bump(db, task);
      return HttpResponse.json(task);
    }),
  ];
}
