import { configure, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { COVER_TASK, HANDOVER_TASK, MOCK_ME, type TasksDb, createTasksDb, createTasksHandlers, seedAnswerTasks } from '@/mocks/tasksHandlers';
import { renderScreen } from '@/test/fakeApi';
import { TaskRoutePage } from './TaskRoutePage';
import { TasksPage } from './TasksPage';
import type { Task } from './tasksTypes';

vi.setConfig({ testTimeout: 30_000 });
configure({ asyncUtilTimeout: 8_000 });

const ME = grantedPermissions(['tasks.task.read', 'people.employee.read']);
const TITLE = 'تسليم الأجهزة والصلاحيات';

function mockApi(setup?: (db: TasksDb) => void, extra: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 6 });
  const db = createTasksDb({ people });
  seedAnswerTasks(db);
  setup?.(db);
  const sent: unknown[] = [];
  const spy = http.post('*/v1/tasks/:id/done', async ({ request }) => {
    sent.push(await request.clone().json());
    return undefined;
  });
  const client = createMockApiClient([spy, ...extra, ...createTasksHandlers(db), ...createPeopleHandlers(people)]);
  const task = (id: string) => db.tasks.find((one) => one.id === id)!;
  return { client, sent, task };
}

function openTask(id: string, setup?: (db: TasksDb) => void, extra?: RequestHandler[]) {
  window.history.replaceState(null, '', `/tasks/${id}`);
  const api = mockApi(setup, extra);
  return { ...api, ...renderScreen(<TaskRoutePage />, { client: api.client, permissions: ME }) };
}

const originalMatchMedia = window.matchMedia;
beforeEach(() => {
  const wide = { matches: true, onchange: null, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {}, dispatchEvent: () => false };
  window.matchMedia = ((media: string) => ({ ...wide, media })) as unknown as typeof window.matchMedia;
});
afterEach(() => {
  window.matchMedia = originalMatchMedia;
});

describe('A task that gives a result back (T-0199)', () => {
  it('shows the earlier step, refuses a missing answer, then closes and shows the answers', async () => {
    const { user, sent } = openTask(HANDOVER_TASK);
    const earlier = await screen.findByRole('region', { name: 'من الخطوات السابقة' });
    expect(within(earlier).getByText('خالد من فريق الدعم')).toBeInTheDocument();
    const how = screen.getByRole('region', { name: 'كيف تُنجز هذه المهمة' });
    expect(within(how).getAllByRole('listitem').map((item) => item.textContent)).toEqual(['هل سُلّمت الأجهزة؟', 'تاريخ التسليم', 'ملاحظات']);

    await user.click(screen.getByRole('button', { name: 'تم الإنجاز' }));
    const dialog = await screen.findByRole('dialog');
    await user.click(within(dialog).getByRole('radio', { name: 'نعم' }));
    await user.click(within(dialog).getByRole('button', { name: 'تم الإنجاز' }));
    await waitFor(() => expect(within(dialog).getByLabelText(/تاريخ التسليم/)).toHaveAttribute('aria-invalid', 'true'));
    expect(sent).toHaveLength(0);

    await user.type(within(dialog).getByLabelText(/تاريخ التسليم/), '2026-12-20');
    await user.click(within(dialog).getByRole('button', { name: 'تم الإنجاز' }));
    expect(await screen.findByText('أُنجزت المهمة.')).toBeInTheDocument();
    expect(sent).toEqual([{ version: 1, result: { f1: true, f2: '2026-12-20' } }]);
    expect(within(screen.getByRole('region', { name: 'نتيجة المهمة' })).getByText('نعم')).toBeInTheDocument();
  });

  it('puts a refusal of the server at its field', async () => {
    const refuse = http.post('*/v1/tasks/:id/done', () =>
      HttpResponse.json({ error: { code: 'VALIDATION_FAILED', message: 'x', request_id: null, details: [{ field: 'result.f2', code: 'OUT_OF_RANGE' }] } }, { status: 422 }),
    );
    const { user } = openTask(HANDOVER_TASK, undefined, [refuse]);
    await user.click(await screen.findByRole('button', { name: 'تم الإنجاز' }));
    const dialog = await screen.findByRole('dialog');
    await user.click(within(dialog).getByRole('radio', { name: 'لا' }));
    await user.type(within(dialog).getByLabelText(/تاريخ التسليم/), '2026-12-20');
    await user.click(within(dialog).getByRole('button', { name: 'تم الإنجاز' }));
    await waitFor(() => expect(within(dialog).getByLabelText(/تاريخ التسليم/)).toHaveAttribute('aria-invalid', 'true'));
  });

  it('keeps what was typed when the task changed meanwhile, and sends it with the new version', async () => {
    const { user, sent, task } = openTask(HANDOVER_TASK);
    await user.click(await screen.findByRole('button', { name: 'تم الإنجاز' }));
    const dialog = await screen.findByRole('dialog');
    await user.click(within(dialog).getByRole('radio', { name: 'لا' }));
    await user.type(within(dialog).getByLabelText(/تاريخ التسليم/), '2026-12-20');
    task(HANDOVER_TASK).version = 7;
    await user.click(within(dialog).getByRole('button', { name: 'تم الإنجاز' }));
    expect(await within(dialog).findByText(/تغيّرت حالة المهمة للتو/)).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'تم الإنجاز' }));
    expect(await screen.findByText('أُنجزت المهمة.')).toBeInTheDocument();
    expect(sent.at(-1)).toEqual({ version: 7, result: { f1: false, f2: '2026-12-20' } });
  });

  it('fills in the earlier answers after a reopening', async () => {
    const { user } = openTask(HANDOVER_TASK, (db) => {
      db.tasks.find((one) => one.id === HANDOVER_TASK)!.result = { f1: true, f2: '2026-12-18' } as unknown as Task['result'];
    });
    expect(await screen.findByRole('region', { name: 'الإجابة السابقة، قبل إعادة الفتح' })).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'تم الإنجاز' }));
    const dialog = await screen.findByRole('dialog');
    expect(within(dialog).getByLabelText(/تاريخ التسليم/)).toHaveValue('2026-12-18');
    expect(within(dialog).getByRole('radio', { name: 'نعم' })).toBeChecked();
  });

  it('offers no closing before the checklist is ticked, and says why', async () => {
    openTask(HANDOVER_TASK, (db) => {
      db.tasks.find((one) => one.id === HANDOVER_TASK)!.checklist = [
        { id: '7d000000-0000-4000-8000-000000000009', position: 1, text: 'جمع الأجهزة', done: false, done_at: null, done_by: null },
      ];
    });
    expect(await screen.findByText(/أكمل بنود قائمة التحقق أولًا/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'تم الإنجاز' })).not.toBeInTheDocument();
  });

  it('shows somebody who is only told the result nothing but the result', async () => {
    openTask(COVER_TASK, (db) => {
      db.readsAll = false;
    });
    expect(within(await screen.findByRole('region', { name: 'نتيجة المهمة' })).getByText('خالد من فريق الدعم')).toBeInTheDocument();
    expect(screen.getByText('تظهر لك هذه المهمة لأن نتيجتها تُرسل إليك.')).toBeInTheDocument();
    for (const name of ['الأشخاص', 'كيف تُنجز هذه المهمة']) expect(screen.queryByRole('region', { name })).not.toBeInTheDocument();
    expect(screen.queryByLabelText(/تعليق جديد/)).not.toBeInTheDocument();
    // The server sends constants in place of these; none of them is a fact about this task.
    expect(screen.queryByText(/أولوية|عادية|بلا موعد|يدوية/)).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /نسخ الرابط|^إجراءات/ })).not.toBeInTheDocument();
  });

  it('keeps the whole task for a receiver who may read it', async () => {
    openTask(COVER_TASK);
    expect(await screen.findByRole('region', { name: 'كيف تُنجز هذه المهمة' })).toBeInTheDocument();
    expect(screen.queryByText('تظهر لك هذه المهمة لأن نتيجتها تُرسل إليك.')).not.toBeInTheDocument();
  });
});

describe('The board and a task that asks for answers', () => {
  async function moveTo(user: ReturnType<typeof renderScreen>['user'], column: string) {
    await user.click(await screen.findByRole('button', { name: `نقل «${TITLE}» إلى` }));
    await user.click(await screen.findByRole('menuitem', { name: column }));
  }

  it('asks for the answers also after the card was moved once', async () => {
    window.history.replaceState(null, '', '/tasks?view=board');
    const { client, sent } = mockApi();
    const { user } = renderScreen(<TasksPage />, { client, permissions: ME });
    await moveTo(user, 'قيد التنفيذ');
    expect(await screen.findByText('المهمة الآن قيد التنفيذ.')).toBeInTheDocument();
    await moveTo(user, 'منجزة');
    const dialog = await screen.findByRole('dialog');
    await user.click(await within(dialog).findByRole('radio', { name: 'نعم' }));
    await user.type(within(dialog).getByLabelText(/تاريخ التسليم/), '2026-12-20');
    expect(sent).toHaveLength(0);
    await user.click(within(dialog).getByRole('button', { name: 'تم الإنجاز' }));
    expect(await screen.findByText('أُنجزت المهمة.')).toBeInTheDocument();
    expect(sent).toEqual([{ version: 2, result: { f1: true, f2: '2026-12-20' } }]);
    await waitFor(() => expect(within(screen.getByTestId('board-column-DONE')).getByText(TITLE)).toBeInTheDocument());
  });

  it('says that only the assignee closes it', async () => {
    window.history.replaceState(null, '', '/tasks?tab=all&view=board');
    const { client, sent } = mockApi((db) => {
      db.tasks.find((one) => one.id === HANDOVER_TASK)!.assignee = { membership_id: `${MOCK_ME.slice(0, -1)}9`, employee: null };
    });
    const { user } = renderScreen(<TasksPage />, { client, permissions: grantedPermissions(['tasks.task.read', 'tasks.task.manage', 'people.employee.read']) });
    await moveTo(user, 'منجزة');
    expect(await screen.findByText('لا ينجز هذه المهمة ويكتب إجاباتها إلا المكلَّف بها.')).toBeInTheDocument();
    expect(sent).toHaveLength(0);
  });
});
