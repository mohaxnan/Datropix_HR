import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, type Permissions, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { calculate, createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { shiftMonth } from '@/modules/leave/leaveModel';
import type { SheetDifference } from '@/modules/time/sheet/sheetTypes';
import { renderScreen } from '@/test/fakeApi';
import { PAYROLL_PATHS } from '../paths';
import { OpenDifferencesPage } from './OpenDifferences';
import { type OpenDifference, mayMove, moveRefusal } from './waitingModel';

// T-0231 slice 2 on the screen: an ADDED difference moves to another salary or is settled outside (m1–m3, q560-2).
vi.setConfig({ testTimeout: 30_000 });

const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts, PERMISSION.timeSheetManage]);
const PAYROLL_ONLY = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts]);
const ID = (n: number) => `00000000-0000-4000-8000-${n.toString(16).padStart(12, '0')}`;
const LIST = 'فروقات حضور تنتظر';

interface Refuse {
  status: number;
  code: string;
}

/** The server of the move as the contract says, over the payroll mock's open differences. */
function setup() {
  const people = createPeopleDb({ count: 6 });
  const db = createPayrollDb({ people });
  const locked = db.runs.find((one) => one.status === 'LOCKED')!;
  const open = db.runs.find((one) => one.status !== 'LOCKED' && one.legal_entity_id === locked.legal_entity_id)!;
  const staff = people.employees.filter((one) => one.legal_entity_id === locked.legal_entity_id);
  const was = shiftMonth(locked.month, -1);
  const row = (n: number, person: (typeof staff)[number], over: Partial<OpenDifference> = {}): OpenDifference => ({
    difference_id: ID(n),
    legal_entity_id: locked.legal_entity_id,
    employee: { id: person.id, employee_code: person.employee_code, full_name_ar: person.full_name_ar, full_name_en: person.full_name_en },
    work_date: `${shiftMonth(was, -1)}-1${n}`,
    month: shiftMonth(was, -1),
    state: 'NO_RUN',
    amount: 15_000,
    overtime_waiting_minutes: 0,
    salary_month: was,
    run_month: null,
    run_id: null,
    left_on: null,
    since: '2026-11-02T08:00:00Z',
    days_waiting: 30,
    ...over,
  });
  const sent: unknown[] = [];
  const reads: string[] = [];
  const state = { refuse: null as Refuse | null, own: new Set<string>() };
  const sheetOf = (item: OpenDifference): SheetDifference =>
    ({
      id: item.difference_id,
      status: item.salary_month ? 'ADDED' : 'SETTLED_OUTSIDE',
      added_to_month: item.salary_month,
      open_months: [open.month],
      own_record: state.own.has(item.difference_id),
      employee: item.employee,
    }) as unknown as SheetDifference;
  const find = (id: unknown) => db.openDifferences!.find((item) => item.difference_id === id)!;
  const client = createMockApiClient([
    http.get('*/v1/time/sheet-differences/:id', ({ params }) => {
      reads.push(String(params.id));
      return HttpResponse.json(sheetOf(find(params.id)));
    }),
    http.post('*/v1/time/sheet-differences/:id/move', async ({ params, request }) => {
      const body = (await request.json()) as { expected_month: string; salary_month?: string; settled_outside?: boolean; reason?: string };
      sent.push(body);
      const item = find(params.id);
      if (state.refuse) {
        const { status, code } = state.refuse;
        state.refuse = null;
        return HttpResponse.json({ error: { code: status === 403 ? 'FORBIDDEN' : 'CONFLICT', message: 'mock', request_id: null, details: [{ field: 'difference_id', code }] } }, { status });
      }
      if (body.expected_month !== item.salary_month) {
        return HttpResponse.json({ error: { code: 'CONFLICT', message: 'mock', request_id: null, details: [{ field: 'expected_month', code: 'STALE_VERSION' }] } }, { status: 409 });
      }
      if (body.settled_outside) db.openDifferences = db.openDifferences!.filter((one) => one !== item);
      else Object.assign(item, { salary_month: body.salary_month, state: 'NOT_IN_RUN', run_month: body.salary_month, run_id: open.id });
      return HttpResponse.json(sheetOf(item));
    }),
    ...createPeopleHandlers(people),
    ...createPayrollHandlers(db),
  ]);
  const show = (permissions: Permissions = HR) => {
    window.history.replaceState(null, '', PAYROLL_PATHS.openDifferences());
    return renderScreen(<OpenDifferencesPage />, { client, permissions });
  };
  return { db, open, staff, was, row, sent, reads, state, show };
}

const rowOf = async (name: string) => within((await within(await screen.findByRole('list', { name: LIST })).findByText(name)).closest('li')!);

beforeEach(() => window.history.replaceState(null, '', '/payroll/open-differences'));
afterEach(() => vi.restoreAllMocks());

describe('the rules', () => {
  it('only an added difference that no run holds may move', () => {
    expect(mayMove({ state: 'NO_RUN', salary_month: '2026-10' })).toBe(true);
    expect(mayMove({ state: 'IN_RUN', salary_month: '2026-10' })).toBe(false);
    expect(mayMove({ state: 'UNDECIDED', salary_month: null })).toBe(false);
    expect(moveRefusal([{ code: 'IN_RUN' }])).toBe('IN_RUN');
    expect(moveRefusal([{ code: 'IN_SETTLEMENT' }])).toBe('IN_SETTLEMENT');
    expect(moveRefusal([{ code: 'SOMETHING_NEW' }])).toBeNull();
  });
});

describe('moving an added difference', () => {
  it('the actions stand on added rows for whoever manages the sheet; not on a row a run holds, not undecided, not without the right', async () => {
    const api = setup();
    const [a, b, c] = api.staff;
    api.db.openDifferences = [
      api.row(1, a!),
      api.row(2, b!, { state: 'IN_RUN', run_month: api.open.month, run_id: api.open.id }),
      api.row(3, c!, { state: 'UNDECIDED', salary_month: null }),
    ];
    const view = api.show();
    expect((await rowOf(a!.full_name_ar)).getByRole('button', { name: `انقله إلى راتب آخر (${a!.full_name_ar})` })).toBeInTheDocument();
    expect((await rowOf(a!.full_name_ar)).getByRole('button', { name: `سُوّي خارج المسير (${a!.full_name_ar})` })).toBeInTheDocument();
    expect((await rowOf(b!.full_name_ar)).queryByRole('button', { name: /انقله|سُوّي/ })).toBeNull();
    expect((await rowOf(c!.full_name_ar)).queryByRole('button', { name: /انقله|سُوّي/ })).toBeNull();
    view.unmount();
    api.show(PAYROLL_ONLY);
    expect((await rowOf(a!.full_name_ar)).queryByRole('button', { name: /انقله|سُوّي/ })).toBeNull();
  });

  it('moves to a month whose run was calculated without it: sends the month shown, then says to calculate that run again (q560-2)', async () => {
    const api = setup();
    const a = api.staff[0]!;
    api.db.openDifferences = [api.row(1, a)];
    calculate(api.db, api.open);
    const { user } = api.show();
    await user.click((await rowOf(a.full_name_ar)).getByRole('button', { name: /^انقله إلى راتب آخر/ }));
    const dialog = within(await screen.findByRole('dialog'));
    const month = await dialog.findByRole('combobox', { name: /^الراتب الجديد/ });
    // Nothing chosen: asked, nothing sent.
    await user.click(dialog.getByRole('button', { name: 'انقله' }));
    expect(await dialog.findByText('اختر الراتب الذي ينتقل إليه.')).toBeInTheDocument();
    expect(api.sent).toHaveLength(0);
    await user.selectOptions(month, api.open.month);
    await user.click(dialog.getByRole('button', { name: 'انقله' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(api.sent).toEqual([{ expected_month: api.was, salary_month: api.open.month }]);
    expect(await screen.findByText(/حُسب قبل النقل بدون هذا الفرق: أعد حسابه/)).toBeInTheDocument();
    expect(screen.getByRole('link', { name: /^افتح مسير / })).toHaveAttribute('href', PAYROLL_PATHS.run(api.open.id));
    expect(await screen.findByText(/^ينتظر راتب .*: أعد حساب مسيره$/)).toBeInTheDocument();
  });

  it('a run not calculated yet: moved without the warning', async () => {
    const api = setup();
    const a = api.staff[0]!;
    api.db.openDifferences = [api.row(1, a)];
    api.open.calculated_at = null;
    const { user } = api.show();
    await user.click((await rowOf(a.full_name_ar)).getByRole('button', { name: /^انقله إلى راتب آخر/ }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.selectOptions(await dialog.findByRole('combobox', { name: /^الراتب الجديد/ }), api.open.month);
    await user.click(dialog.getByRole('button', { name: 'انقله' }));
    expect(await screen.findByText(new RegExp(`^نُقل فرق ${a.full_name_ar} إلى راتب `))).toBeInTheDocument();
    expect(screen.queryByText(/حُسب قبل النقل/)).toBeNull();
  });

  it('a day that came after his settlement was approved is left as it is unless it was really paid or taken by hand, and nothing says that the settlement takes it (q1144-9)', async () => {
    const api = setup();
    const a = api.staff[0]!;
    api.db.openDifferences = [api.row(1, a, { state: 'AFTER_SETTLEMENT', left_on: '2026-10-31' })];
    api.show();
    const row = await rowOf(a.full_name_ar);
    expect(row.getByText(/إن صرفته أو استرددته فعلًا يدويًا فسجّل أنه سُوّي خارج المسير، وإلا فاتركه كما هو/)).toBeInTheDocument();
    expect(row.getByRole('button', { name: /^سُوّي خارج المسير/ })).toBeInTheDocument();
    expect(row.queryByText(/من تلقاء نفسها/)).toBeNull();
  });

  it('settled outside needs a reason of 3 to 300 characters; then it leaves the list', async () => {
    const api = setup();
    const a = api.staff[0]!;
    api.db.openDifferences = [api.row(1, a, { state: 'FINAL_SETTLEMENT', left_on: '2026-10-31' })];
    const { user } = api.show();
    // His settlement takes it by itself: whoever enters it there by hand pays it twice (q1144-1).
    expect((await rowOf(a.full_name_ar)).getByText(/تأخذه مخالصته النهائية من تلقاء نفسها، فلا تُدخله فيها يدويًا/)).toBeInTheDocument();
    await user.click((await rowOf(a.full_name_ar)).getByRole('button', { name: /^سُوّي خارج المسير/ }));
    const dialog = within(await screen.findByRole('dialog'));
    const reason = await dialog.findByRole('textbox', { name: /^السبب/ });
    await user.type(reason, 'لا');
    await user.click(dialog.getByRole('button', { name: 'سجّل أنه سُوّي خارج المسير' }));
    expect(await dialog.findByText('اكتب سببًا من 3 إلى 300 حرفًا.')).toBeInTheDocument();
    expect(api.sent).toHaveLength(0);
    await user.type(reason, ' في المخالصة');
    await user.click(dialog.getByRole('button', { name: 'سجّل أنه سُوّي خارج المسير' }));
    expect(await screen.findByText(new RegExp(`^سُجّل أن فرق ${a.full_name_ar} سُوّي خارج المسير`))).toBeInTheDocument();
    expect(api.sent).toEqual([{ expected_month: api.was, settled_outside: true, reason: 'لا في المخالصة' }]);
    expect(await screen.findByRole('heading', { name: 'لا فروقات حضور تنتظر' })).toBeInTheDocument();
  });

  it('the refusals in words; moved by somebody meanwhile reads it again before anything else', async () => {
    const api = setup();
    const a = api.staff[0]!;
    api.db.openDifferences = [api.row(1, a, { run_month: api.open.month })];
    const { user } = api.show();
    await user.click((await rowOf(a.full_name_ar)).getByRole('button', { name: /^سُوّي خارج المسير/ }));
    const dialog = within(await screen.findByRole('dialog'));
    const reason = await dialog.findByRole('textbox', { name: /^السبب/ });
    await user.type(reason, 'سُوّي في المخالصة');
    const send = () => user.click(dialog.getByRole('button', { name: 'سجّل أنه سُوّي خارج المسير' }));

    api.state.refuse = { status: 409, code: 'IN_RUN' };
    await send();
    expect(await dialog.findByRole('alert')).toHaveTextContent(/^محسوب في مسير .* لم يُقفل بعد: احذف ذلك المسير أو أعد حسابه أولًا، ثم انقله\.$/);
    api.state.refuse = { status: 409, code: 'ALREADY_PAID' };
    await send();
    expect(await dialog.findByText('صُرف أو خُصم في راتب مقفل، فلا يُنقل ولا يُسوّى من جديد.')).toBeInTheDocument();
    api.state.refuse = { status: 409, code: 'PAYROLL_BUSY' };
    await send();
    expect(await dialog.findByText('يُعالَج مسير لهذا الكيان الآن. حاول بعد قليل.')).toBeInTheDocument();

    // Somebody moved it: the month shown is old, the server refuses, the dialog reads it again.
    const readsBefore = api.reads.length;
    api.db.openDifferences[0]!.salary_month = shiftMonth(api.was, 1);
    await send();
    expect(await dialog.findByText(/نقله أحد في هذه الأثناء، فقُرئ من جديد/)).toBeInTheDocument();
    await waitFor(() => expect(api.reads.length).toBe(readsBefore + 1));
    await send();
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(api.sent.at(-1)).toMatchObject({ expected_month: shiftMonth(api.was, 1), settled_outside: true });
  });

  it('his own record: told that a colleague does it, nothing to send', async () => {
    const api = setup();
    const a = api.staff[0]!;
    api.db.openDifferences = [api.row(1, a)];
    api.state.own.add(ID(1));
    const { user } = api.show();
    await user.click((await rowOf(a.full_name_ar)).getByRole('button', { name: /^انقله إلى راتب آخر/ }));
    const dialog = within(await screen.findByRole('dialog'));
    expect(await dialog.findByText('هذا فرق في سجلك أنت، فينقله أو يسوّيه زميل آخر.')).toBeInTheDocument();
    expect(dialog.queryByRole('button', { name: 'انقله' })).toBeNull();
  });
});
