import type { Schemas } from '@datropix/api-client';
import { configure, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { FINANCE_ROLE_ID, MOCK_ME, MOCK_OTHER, type TasksDb, createTasksDb, createTasksHandlers, taskId } from '@/mocks/tasksHandlers';
import { TasksCard } from '@/modules/today/TasksCard';
import { renderScreen } from '@/test/fakeApi';
import { TaskNavBadge } from './TaskNavBadge';
import { TaskRoutePage } from './TaskRoutePage';
import { TasksPage } from './TasksPage';

vi.setConfig({ testTimeout: 30_000 });
configure({ asyncUtilTimeout: 8_000 });

const HR = grantedPermissions(['tasks.task.read', 'tasks.task.create', 'tasks.task.manage', 'tasks.task.close_unproven', 'people.employee.read']);
const LOAN_TASK = taskId(1);
const CHECKLIST_TASK = taskId(2);

/** `GET /v1/tasks/assignees` (D6 list): me and one colleague, no role pools. */
function assignees(people: ReturnType<typeof createPeopleDb>): Schemas['TaskAssigneeOptions'] {
  const emp = people.employees[0]!;
  const ref = { id: emp.id, employee_code: emp.employee_code, full_name_ar: emp.full_name_ar, full_name_en: emp.full_name_en };
  return {
    people: [
      { membership_id: MOCK_ME, employee: null },
      { membership_id: MOCK_OTHER, employee: ref },
    ],
    roles: [],
  };
}

function mockApi(extra: RequestHandler[] = [], setup?: (db: TasksDb) => void) {
  const people = createPeopleDb({ count: 6 });
  const db = createTasksDb({ people });
  setup?.(db);
  const seen: Array<{ method: string; path: string; body: unknown }> = [];
  const spy = http.all('*', async ({ request }) => {
    const body = request.method === 'GET' || request.method === 'DELETE' ? undefined : await request.clone().json().catch(() => undefined);
    seen.push({ method: request.method, path: new URL(request.url).pathname, body });
    return undefined;
  });
  const directory = [http.get('*/v1/tasks/assignees', () => HttpResponse.json(assignees(people)))];
  const client = createMockApiClient([spy, ...extra, ...directory, ...createTasksHandlers(db), ...createPeopleHandlers(people)]);
  return { client, db, people, seen };
}

function setWide(wide: boolean) {
  window.matchMedia = ((query: string) => ({
    matches: wide,
    media: query,
    onchange: null,
    addEventListener: () => {},
    removeEventListener: () => {},
    addListener: () => {},
    removeListener: () => {},
    dispatchEvent: () => false,
  })) as unknown as typeof window.matchMedia;
}

const originalMatchMedia = window.matchMedia;
beforeEach(() => {
  window.history.replaceState(null, '', '/tasks');
});
afterEach(() => {
  window.matchMedia = originalMatchMedia;
  vi.restoreAllMocks();
});

describe('Tasks list (spec 11 §1)', () => {
  it('shows my tasks with counts, overdue line and the proof hint; the attention chip filters', async () => {
    setWide(true);
    const { client, seen } = mockApi();
    const { user } = renderScreen(<TasksPage />, { client, permissions: HR });
    expect(await screen.findByRole('heading', { level: 1, name: 'المهام' })).toBeInTheDocument();
    const table = await screen.findByRole('table', { name: 'قائمة المهام' });
    const rows = within(table).getAllByRole('row');
    // Mine: the pool loan task + 2 manual tasks assigned to me (the DONE one is hidden: open states only).
    expect(rows).toHaveLength(1 + 3);
    const loan = rows.find((row) => within(row).queryByText('TSK-2026-000001'))!;
    expect(within(loan).getByText('متأخرة يومًا واحدًا')).toBeInTheDocument();
    expect(within(loan).getByText('تُغلق تلقائيًا عند اكتمال الإجراء في السجل المرتبط')).toBeInTheDocument();
    expect(within(loan).getByText('غير مُسندة لشخص')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /مهامي/ })).toHaveAttribute('aria-pressed', 'true');

    await user.click(await screen.findByRole('button', { name: 'متأخرة 1' }));
    await waitFor(() => expect(window.location.search).toBe('?due=OVERDUE'));
    await waitFor(() => expect(seen.some((r) => r.path === '/v1/tasks' && r.method === 'GET')).toBe(true));
    await waitFor(() => expect(within(screen.getByRole('table', { name: 'قائمة المهام' })).getAllByRole('row')).toHaveLength(2));
  });

  it('cards on a phone, an empty «أسندتها» tab offers a new task', async () => {
    setWide(false);
    const { client } = mockApi([], (db) => {
      db.tasks = db.tasks.filter((t) => t.creator?.membership_id !== MOCK_ME || t.source !== 'MANUAL');
    });
    window.history.replaceState(null, '', '/tasks?tab=given');
    renderScreen(<TasksPage />, { client, permissions: HR });
    expect(await screen.findByText('لم تُسند أي مهمة بعد.')).toBeInTheDocument();
    // The floating «مهمة جديدة» (with its label, not an icon only) + the empty-state action.
    expect(screen.getAllByRole('button', { name: 'مهمة جديدة' }).length).toBeGreaterThanOrEqual(1);
    expect(screen.queryByRole('table')).not.toBeInTheDocument();
  });

  it('bulk-cancels in «أسندتها» and reports the result', async () => {
    setWide(true);
    const { client, seen } = mockApi();
    window.history.replaceState(null, '', '/tasks?tab=given');
    const { user } = renderScreen(<TasksPage />, { client, permissions: HR });
    const table = await screen.findByRole('table', { name: 'قائمة المهام' });
    await user.click(within(table).getByRole('checkbox', { name: 'تحديد كل المهام المعروضة' }));
    await user.click(within(screen.getByRole('region', { name: 'إجراءات على المهام المحددة' })).getByRole('button', { name: 'إلغاء المهام' }));
    const dialog = await screen.findByRole('dialog');
    await user.type(within(dialog).getByLabelText(/سبب الإلغاء/), 'لم تعد مطلوبة');
    await user.click(within(dialog).getByRole('button', { name: 'إلغاء المهام المحددة' }));
    expect(await screen.findByText(/تم تحديث/)).toBeInTheDocument();
    const bulk = seen.find((r) => r.path === '/v1/tasks/bulk');
    expect(bulk?.body).toMatchObject({ action: 'CANCEL', reason: 'لم تعد مطلوبة' });
  });
});

describe('Task page (spec 11 §3)', () => {
  it('a record-proven task explains why it cannot be ticked, leads to the record and can be taken from the pool', async () => {
    window.history.replaceState(null, '', `/tasks/${LOAN_TASK}`);
    const { client } = mockApi();
    const { user } = renderScreen(<TaskRoutePage />, { client, permissions: HR });
    expect(await screen.findByRole('heading', { level: 1, name: /صرف سلفة/ })).toBeInTheDocument();
    const proof = screen.getByRole('region', { name: 'كيف تُنجز هذه المهمة' });
    expect(within(proof).getByText('تُغلق تلقائيًا عندما يصبح السلفة رقم L-118 «مصروفة».')).toBeInTheDocument();
    expect(within(proof).getByText(/لا يمكن وضع علامة الإنجاز عليها يدويًا/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'تم الإنجاز' })).not.toBeInTheDocument();
    const links = screen.getAllByRole('link', { name: 'فتح السلفة رقم L-118' });
    expect(links[0]).toHaveAttribute('href', '/loans/7b000000-0000-4000-8000-000000000001');
    // Rule S: four people apart.
    const people = screen.getByRole('region', { name: 'الأشخاص' });
    expect(within(people).getByText('النظام · قاعدة «صرف السلف المعتمدة»')).toBeInTheDocument();
    expect(within(people).getByText('دور «مسؤول المالية»')).toBeInTheDocument();
    // Fact of the record: the amount.
    expect(screen.getByText('5,000.00 ر.س')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'استلام المهمة' }));
    expect(await screen.findByText('استلمت المهمة، وهي الآن عليك.')).toBeInTheDocument();
  });

  it('hides the record facts when the record is out of reach (D3) but keeps the task', async () => {
    window.history.replaceState(null, '', `/tasks/${LOAN_TASK}`);
    const { client } = mockApi([], (db) => db.hiddenRecords.add('7b000000-0000-4000-8000-000000000001'));
    renderScreen(<TaskRoutePage />, { client, permissions: HR });
    expect(await screen.findByText(/السجل المرتبط خارج صلاحياتك/)).toBeInTheDocument();
    expect(screen.queryByText('5,000.00 ر.س')).not.toBeInTheDocument();
  });

  it('says what a hidden request is about when the server tells whoever does the task (T-0230)', async () => {
    window.history.replaceState(null, '', `/tasks/${LOAN_TASK}`);
    const { client } = mockApi([], (db) => {
      db.hiddenRecords.add('7b000000-0000-4000-8000-000000000001');
      db.briefs.set('7b000000-0000-4000-8000-000000000001', {
        title_ar: 'طلب معدات',
        title_en: 'Equipment request',
        lines: [{ label_ar: 'ما المطلوب؟', label_en: 'What is needed?', value_ar: 'حامل شاشة', value_en: 'حامل شاشة' }],
      });
    });
    renderScreen(<TaskRoutePage />, { client, permissions: HR });
    expect(await screen.findByText('طلب معدات')).toBeInTheDocument();
    expect(screen.getByText('ما المطلوب؟').nextElementSibling).toHaveTextContent('حامل شاشة');
    expect(screen.queryByText(/السجل المرتبط خارج صلاحياتك/)).toBeNull();
  });

  it('closing without proof needs a reason of 10+ characters', async () => {
    window.history.replaceState(null, '', `/tasks/${LOAN_TASK}`);
    const { client, seen } = mockApi();
    const { user } = renderScreen(<TaskRoutePage />, { client, permissions: HR });
    await screen.findByRole('heading', { level: 1, name: /صرف سلفة/ });
    await user.click(screen.getByRole('button', { name: /المزيد/ }));
    await user.click(await screen.findByRole('menuitem', { name: 'إغلاق دون إثبات' }));
    const dialog = await screen.findByRole('dialog');
    await user.type(within(dialog).getByLabelText(/سبب الإغلاق دون إثبات/), 'قصير');
    await user.click(within(dialog).getByRole('button', { name: 'إغلاق دون إثبات' }));
    expect(await within(dialog).findByText(/السبب قصير جدًا/)).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText(/سبب الإغلاق دون إثبات/), ' — دفع نقدي موثق خارج النظام');
    await user.click(within(dialog).getByRole('button', { name: 'إغلاق دون إثبات' }));
    expect(await screen.findByText('أُغلقت المهمة دون إثبات.')).toBeInTheDocument();
    expect(screen.getAllByText('أُغلقت دون إثبات').length).toBeGreaterThan(0);
    expect(seen.some((r) => r.path.endsWith('/close-unproven'))).toBe(true);
  });

  it('ticks the checklist, writes a comment with a mention, and never sends the text anywhere else', async () => {
    window.history.replaceState(null, '', `/tasks/${CHECKLIST_TASK}`);
    const { client, seen } = mockApi();
    const { user } = renderScreen(<TaskRoutePage />, { client, permissions: HR });
    await screen.findByRole('heading', { level: 1, name: 'تجهيز مكتب الموظف الجديد' });
    const checklist = screen.getByRole('region', { name: /قائمة التحقق/ });
    await user.click(within(checklist).getByRole('checkbox', { name: 'إنشاء البريد' }));
    await waitFor(() => expect(within(checklist).getByRole('checkbox', { name: 'إنشاء البريد' })).toBeChecked());

    const box = await screen.findByLabelText(/تعليق جديد/);
    await user.type(box, 'راجعها @');
    const suggestions = await screen.findByRole('list', { name: 'أشخاص للإشارة إليهم' });
    await user.click(within(suggestions).getAllByRole('button')[0]!);
    await user.type(box, 'من فضلك');
    await user.click(screen.getByRole('button', { name: 'إرسال' }));
    await waitFor(() => expect(seen.some((r) => r.method === 'POST' && r.path.endsWith('/comments'))).toBe(true));
    const post = seen.find((r) => r.method === 'POST' && r.path.endsWith('/comments'))!;
    expect(post.body).toMatchObject({ mentions: [MOCK_OTHER] });
    // The comment text goes to the comments endpoint only.
    const text = JSON.stringify((post.body as { body: string }).body);
    expect(seen.filter((r) => r !== post && JSON.stringify(r.body ?? '').includes(text.slice(1, 8)))).toHaveLength(0);
  });

  // The server answers 409 CONFLICT with STATE_CHANGED in the details (`tasks::state_changed`), not as the top-level code.
  it('somebody took the task first: says so and reloads the task', async () => {
    window.history.replaceState(null, '', `/tasks/${LOAN_TASK}`);
    const { client, db, seen } = mockApi();
    const { user } = renderScreen(<TaskRoutePage />, { client, permissions: HR });
    const take = await screen.findByRole('button', { name: 'استلام المهمة' });
    const task = db.tasks.find((t) => t.id === LOAN_TASK)!;
    task.in_pool = false;
    task.assignee = { membership_id: MOCK_OTHER, employee: null };
    const reads = () => seen.filter((r) => r.method === 'GET' && r.path === `/v1/tasks/${LOAN_TASK}`).length;
    const before = reads();
    await user.click(take);
    expect(await screen.findByText(/تغيّرت حالة المهمة للتو، فأُعيد تحميلها/)).toBeInTheDocument();
    await waitFor(() => expect(reads()).toBe(before + 1));
    await waitFor(() => expect(screen.queryByRole('button', { name: 'استلام المهمة' })).not.toBeInTheDocument());
    expect(screen.getByText(/تغيّرت حالة المهمة للتو، فأُعيد تحميلها/)).toBeInTheDocument();
  });

  it('a reason sent with an old version: the dialog keeps the text, the task reloads and the second try goes through', async () => {
    window.history.replaceState(null, '', `/tasks/${LOAN_TASK}`);
    const { client, db, seen } = mockApi();
    const { user } = renderScreen(<TaskRoutePage />, { client, permissions: HR });
    await screen.findByRole('heading', { level: 1, name: /صرف سلفة/ });
    await user.click(screen.getByRole('button', { name: /المزيد/ }));
    await user.click(await screen.findByRole('menuitem', { name: 'إغلاق دون إثبات' }));
    const dialog = await screen.findByRole('dialog');
    const reason = 'دفع نقدي موثق خارج النظام';
    await user.type(within(dialog).getByLabelText(/سبب الإغلاق دون إثبات/), reason);
    db.tasks.find((t) => t.id === LOAN_TASK)!.version = 9;
    await user.click(within(dialog).getByRole('button', { name: 'إغلاق دون إثبات' }));
    expect(await within(dialog).findByText(/تغيّرت حالة المهمة للتو، فأُعيد تحميلها/)).toBeInTheDocument();
    expect(within(dialog).getByLabelText(/سبب الإغلاق دون إثبات/)).toHaveValue(reason);
    const sends = () => seen.filter((r) => r.path.endsWith('/close-unproven'));
    await waitFor(async () => {
      await user.click(within(dialog).getByRole('button', { name: 'إغلاق دون إثبات' }));
      expect(screen.getByText('أُغلقت المهمة دون إثبات.')).toBeInTheDocument();
    });
    expect(sends().at(-1)!.body).toEqual({ reason, version: 9 });
  });

  it('unknown id = not found, no hint the task exists', async () => {
    window.history.replaceState(null, '', `/tasks/${taskId(999)}`);
    const { client } = mockApi();
    renderScreen(<TaskRoutePage />, { client, permissions: HR });
    expect(await screen.findByText('لم نجد هذه المهمة')).toBeInTheDocument();
  });
});

describe('Board (spec 11 §2)', () => {
  it('«نقل إلى» refuses «منجزة» on a record-proven card with a link to the record; waiting asks a reason', async () => {
    setWide(true);
    window.history.replaceState(null, '', '/tasks?view=board');
    const { client } = mockApi();
    const { user } = renderScreen(<TasksPage />, { client, permissions: HR });
    const loanCard = await screen.findByRole('button', { name: /نقل «صرف سلفة/ });
    await user.click(loanCard);
    await user.click(await screen.findByRole('menuitem', { name: 'منجزة' }));
    expect(await screen.findByText(/لا تُغلق هذه المهمة يدويًا/)).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'فتح السجل' })).toHaveAttribute('href', '/loans/7b000000-0000-4000-8000-000000000001');

    await user.click(screen.getByRole('button', { name: 'نقل «تجهيز مكتب الموظف الجديد» إلى' }));
    await user.click(await screen.findByRole('menuitem', { name: 'بانتظار' }));
    const dialog = await screen.findByRole('dialog');
    await user.type(within(dialog).getByLabelText(/سبب الانتظار/), 'بانتظار وصول الجهاز');
    await user.click(within(dialog).getByRole('button', { name: 'حفظ' }));
    expect(await screen.findByText('المهمة الآن بانتظار.')).toBeInTheDocument();
    await waitFor(() =>
      expect(within(screen.getByTestId('board-column-WAITING')).getByText('تجهيز مكتب الموظف الجديد')).toBeInTheDocument(),
    );
  });

  it('shows one column at a time on a phone, with no drag', async () => {
    setWide(false);
    window.history.replaceState(null, '', '/tasks?view=board');
    const { client } = mockApi();
    renderScreen(<TasksPage />, { client, permissions: HR });
    expect(await screen.findByTestId('board-column-OPEN')).toBeInTheDocument();
    expect(screen.queryByTestId('board-column-IN_PROGRESS')).not.toBeInTheDocument();
    expect(document.querySelector('[draggable="true"]')).toBeNull();
  });
});

describe('New task (spec 11 §4)', () => {
  it('validates, then creates a weekly task assigned to a person', async () => {
    setWide(true);
    const { client, seen } = mockApi();
    const { user } = renderScreen(<TasksPage />, { client, permissions: HR });
    await screen.findByRole('table', { name: 'قائمة المهام' });
    await user.click(screen.getByRole('button', { name: 'مهمة جديدة' }));
    const dialog = await screen.findByRole('dialog');
    await user.click(within(dialog).getByRole('button', { name: 'إنشاء المهمة' }));
    expect(await within(dialog).findByText('راجع الحقول المظللة ثم أعد المحاولة.')).toBeInTheDocument();

    await user.type(within(dialog).getByLabelText(/^العنوان/), 'تحديث سجل الحضور');
    await user.selectOptions(within(dialog).getByRole('combobox', { name: /^شخص/ }), MOCK_OTHER);
    const due = within(dialog).getByLabelText(/^الاستحقاق/);
    await user.clear(due);
    await user.type(due, '2099-01-05');
    await user.selectOptions(within(dialog).getByLabelText(/^يتكرر/), 'WEEKLY');
    await user.click(within(dialog).getByRole('button', { name: 'إنشاء المهمة' }));
    expect(await screen.findByText(/أُنشئت المهمة TSK-2026-/)).toBeInTheDocument();
    const post = seen.find((r) => r.method === 'POST' && r.path === '/v1/tasks');
    expect(post?.body).toMatchObject({
      title: 'تحديث سجل الحضور',
      assignee_membership_id: MOCK_OTHER,
      due_on: '2099-01-05',
      repeat: { frequency: 'WEEKLY', weekdays: [1], ends: 'NEVER' },
    });
    expect(FINANCE_ROLE_ID).toBeTruthy();
  });
});

describe('Menu badge and Today tiles (spec 11 §9.1)', () => {
  it('the badge shows my overdue + due today', async () => {
    const { client } = mockApi();
    renderScreen(<TaskNavBadge />, { client });
    expect(await screen.findByText('(2 متأخرة أو تستحق اليوم)')).toBeInTheDocument();
  });

  it('Today tiles link to the filtered list', async () => {
    const { client } = mockApi();
    renderScreen(<TasksCard refreshKey={0} />, { client, permissions: HR });
    const overdue = await screen.findByRole('link', { name: /مهام متأخرة/ });
    expect(overdue).toHaveAttribute('href', '/tasks?tab=all&due=OVERDUE');
    expect(screen.getByRole('link', { name: /غير مُسندة لشخص/ })).toHaveAttribute('href', '/tasks?tab=all&pool=1');
  });
});
