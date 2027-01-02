import { todayCivilDate } from '@datropix/date-utils';
import { configure, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { MOCK_FILE_HEADER } from '@/mocks/entryFileHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import type { ApprovalRequest } from '@/modules/approvals/approvalsTypes';
import { monthOf } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { fileColumns } from './amountParts';
import { totalAmount } from './groupedTable';
import { PayrollApprovalDetails } from './PayrollApprovalDetails';
import { OutsideApart } from './OutsideRun';
import { PayTab } from './PayTab';
import { PayrollRunPage } from './PayrollRunPage';
import { PayslipPage } from './PayslipPage';
import { payrollApi } from './payrollApi';
import type { RunEntry, RunEntryInput } from './payrollTypes';
import { openEntries, openUpload } from './run/runPageTestKit';
import { uncalculatedChanges, withEdited } from './runEntries';
import { DEFAULT_VIEW, loadView, saveView, viewKey } from './tableView';

// An addition paid by hand outside the run (T-0280 S3f): chosen where it is entered, shown beside the run, in none of its figures.
vi.setConfig({ testTimeout: 60_000 });
configure({ asyncUtilTimeout: 10_000 });
vi.mock('@/modules/auth/session', async (original) => ({
  ...(await original<typeof import('@/modules/auth/session')>()),
  useOptionalSession: () => ({ state: { status: 'signed-in', session: { membership_id: 'member-1', memberships: [] } } }),
}));

const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts]);
const IN = /^داخل مسير الرواتب/;
const OUT = /^صرف يدوي خارج المسير/;
type Ways = { payment_way: 'IN_RUN' | 'OUTSIDE_RUN' | 'BOTH'; default_payment_way?: 'IN_RUN' | 'OUTSIDE_RUN' };

function setup(extra: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 8 });
  const db = createPayrollDb({ people });
  const sent: Array<{ method: string; body: Record<string, unknown> }> = [];
  const asked: string[] = [];
  const spy = http.all('*', async ({ request }) => {
    const url = new URL(request.url);
    if (url.pathname.endsWith('/entry-names')) asked.push(url.search);
    if (/\/entries(\/|$)/.test(url.pathname) && request.method !== 'GET') sent.push({ method: request.method, body: (await request.clone().json()) as Record<string, unknown> });
    return undefined;
  });
  const client = createMockApiClient([spy, ...extra, ...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  const run = db.runs.find((one) => one.month === monthOf(todayCivilDate()))!;
  const paid = people.employees.filter((one) => one.legal_entity_id === run.legal_entity_id && one.status === 'ACTIVE');
  const person = paid[0]!;
  return {
    db,
    run,
    paid,
    person,
    client,
    sent,
    asked,
    ways: (body: Ways, code = 'BONUS') =>
      client.PUT('/v1/payroll/pay-items/{kind}/{code}/setting', { params: { path: { kind: 'ADDITION', code } }, body: { expected_version: db.payItems.settings.get(code)?.get('')?.version ?? 0, enabled: true, ...body } }),
    add: async (body: Partial<RunEntryInput> = {}) => {
      const answer = await payrollApi.addEntry(client, run.id, { employee_id: person.id, kind: 'ADDITION', code: 'BONUS', amount: 50_000, ...body });
      sent.length = 0;
      return answer.data!;
    },
    calculate: () => payrollApi.calculate(client, run.id),
    slip: () => db.payslips.get(run.id)!.find((one) => one.employee_id === person.id)!,
    show: (locale: 'ar' | 'en' = 'ar') => renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions: HR, locale }),
  };
}
type Api = ReturnType<typeof setup>;
type User = ReturnType<Api['show']>['user'];

/** The form of a new addition from the list of entries, for the first employee, with a bonus picked. */
async function openAdd(api: Api, user: User, name = 'مكافأة') {
  await openEntries(user);
  await user.click(await screen.findByRole('button', { name: 'إضافة بند' }));
  const form = within(await screen.findByRole('dialog'));
  await user.selectOptions(form.getByRole('combobox', { name: /^الموظف/ }), api.person.id);
  await user.selectOptions(form.getByRole('combobox', { name: /^البند/ }), 'ADDITION');
  await user.type(form.getByRole('combobox', { name: /^النوع/ }), name);
  await user.type(form.getByLabelText(/^المبلغ/), '500');
  await user.type(form.getByLabelText(/^السبب/), 'طلب الإدارة');
  return form;
}
const submit = (user: User, form: ReturnType<typeof within>) => user.click(form.getByRole('button', { name: /^(إضافة|حفظ|احفظ)/ }));
const row = (api: Api) => within(document.querySelector<HTMLElement>(`tr[data-employee="${api.person.id}"]`)!);

beforeEach(() => {
  window.history.replaceState(null, '', '/');
  window.localStorage.clear();
  vi.spyOn(window, 'matchMedia').mockImplementation(
    (query) => ({ matches: true, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList,
  );
});
afterEach(() => vi.restoreAllMocks());

describe('the way in the form of an entry', () => {
  it('is not asked while the item has the usual way only; that way is sent, so a setting that changed meanwhile is noticed', async () => {
    const api = setup();
    const { user } = api.show();
    const form = await openAdd(api, user);
    expect(await form.findByText(/سيُضاف 500\.00 .* إلى راتب/)).toBeInTheDocument();
    expect(form.queryByRole('radio')).toBeNull();
    // The names come with the ways of the pay group of the run.
    expect(api.asked.every((query) => (api.run.pay_group_id ? query.includes(`pay_group_id=${api.run.pay_group_id}`) : !query.includes('pay_group_id')))).toBe(true);
    await submit(user, form);
    await waitFor(() => expect(api.sent).toHaveLength(1));
    expect(api.sent[0]!.body).toHaveProperty('payment_way', 'IN_RUN');
  });

  it('with both ways the default is chosen first, and what is said follows the choice', async () => {
    const api = setup();
    await api.ways({ payment_way: 'BOTH', default_payment_way: 'OUTSIDE_RUN' });
    const { user } = api.show();
    const form = await openAdd(api, user);
    const outside = await form.findByRole('radio', { name: OUT });
    expect(outside).toBeChecked();
    expect(outside.closest('label')).toHaveTextContent('(الافتراضية)');
    expect(form.getByText(/للصرف يدويًا خارج المسير\. لا يدخل في صافي الراتب ولا في ملف البنك/)).toBeInTheDocument();
    await user.click(form.getByRole('radio', { name: IN }));
    expect(form.getByText(/سيُضاف 500\.00 .* إلى راتب/)).toBeInTheDocument();
    await user.click(outside);
    await submit(user, form);
    expect(await screen.findByText('حُفظ البند. يُصرف يدويًا خارج المسير، ولا يدخل في الصافي.')).toBeInTheDocument();
    expect(api.sent[0]!.body).toMatchObject({ code: 'BONUS', amount: 50_000, payment_way: 'OUTSIDE_RUN' });
  });

  it('one way outside: said, not asked', async () => {
    const api = setup();
    await api.ways({ payment_way: 'OUTSIDE_RUN' });
    const { user } = api.show();
    const form = await openAdd(api, user);
    expect(await form.findByText(/^هذه الإضافة تُصرف يدويًا خارج المسير/)).toBeInTheDocument();
    expect(form.queryByRole('radio')).toBeNull();
    await user.selectOptions(form.getByRole('combobox', { name: /^البند/ }), 'DEDUCTION');
    expect(form.queryByText(/^هذه الإضافة تُصرف يدويًا/)).toBeNull();
  });

  // q1047-4: nobody is surprised after the save by where the amount went.
  it.each(['رحلة عمل', 'مطالبه ماليه'])('a name typed in full that is paid by hand from the start says so before it is saved: %s', async (name) => {
    const api = setup();
    const { user } = api.show();
    const form = await openAdd(api, user, name);
    expect(await form.findByText(/^هذه الإضافة تُصرف يدويًا خارج المسير/)).toBeInTheDocument();
    expect(form.getByText(/للصرف يدويًا خارج المسير\. لا يدخل في صافي الراتب/)).toBeInTheDocument();
    await submit(user, form);
    await waitFor(() => expect(api.sent[0]?.body).toMatchObject({ payment_way: 'OUTSIDE_RUN' }));
  });

  it("the company's own item of that name is paid as it says", async () => {
    const api = setup();
    api.db.entryNames.push({ code: 'NAME_TRIP', kind: 'ADDITION', name_ar: 'رحلة عمل', name_en: null, listed: false });
    const { user } = api.show();
    const form = await openAdd(api, user, 'رحلة عمل');
    expect(await form.findByText(/سيُضاف 500\.00 .* إلى راتب/)).toBeInTheDocument();
    expect(form.queryByText(/^هذه الإضافة تُصرف يدويًا/)).toBeNull();
  });

  it('a way the item lost meanwhile is refused at the choice, which then shows the ways of now', async () => {
    const api = setup();
    await api.ways({ payment_way: 'BOTH', default_payment_way: 'OUTSIDE_RUN' });
    const { user } = api.show();
    const form = await openAdd(api, user);
    await form.findByRole('radio', { name: OUT });
    // The names of the whole word are read a moment after the typing: the item loses the way after that, not before.
    await waitFor(() => expect(api.asked.at(-1)).toContain(encodeURIComponent('مكافأة')));
    await api.ways({ payment_way: 'IN_RUN' });
    await submit(user, form);
    expect(await form.findByText(/^لم تعد طريقة الدفع هذه متاحة لهذا البند/)).toBeInTheDocument();
    await waitFor(() => expect(form.queryByRole('radio')).toBeNull());
    expect(form.getByText(/سيُضاف 500\.00 .* إلى راتب/)).toBeInTheDocument();
    await submit(user, form);
    await waitFor(() => expect(api.sent).toHaveLength(2));
    expect(api.sent[1]!.body).not.toHaveProperty('payment_way', 'OUTSIDE_RUN');
  });

  it('promises nothing of the salary while the server does not say how the item is paid', async () => {
    const api = setup([http.get('*/v1/payroll/entry-names', () => HttpResponse.json({ error: { code: 'SERVICE_UNAVAILABLE', message: 'x', request_id: 'r', details: [] } }, { status: 503 }))]);
    const { user } = api.show();
    const form = await openAdd(api, user);
    expect(await form.findByText(/بطريقة الدفع الافتراضية لهذا البند/)).toBeInTheDocument();
    expect(form.queryByText(/إلى راتب/)).toBeNull();
  });

  it('an entry that exists keeps its way, also when the item lost it, and can be moved', async () => {
    const api = setup();
    await api.ways({ payment_way: 'BOTH' });
    await api.add({ payment_way: 'OUTSIDE_RUN' });
    await api.ways({ payment_way: 'IN_RUN' });
    const { user } = api.show();
    await openEntries(user);
    const list = within(await screen.findByRole('table', { name: 'الإضافات والخصومات والعمل الإضافي لهذا الشهر' }));
    expect(list.getByText('خارج المسير')).toBeInTheDocument();
    await user.click(list.getByRole('button', { name: /^تعديل/ }));
    const form = within(await screen.findByRole('dialog'));
    expect(await form.findByRole('radio', { name: OUT })).toBeChecked();
    await user.type(form.getByLabelText(/^سبب|^السبب/), 'طلب الإدارة');
    await user.click(form.getByRole('radio', { name: IN }));
    await user.click(form.getByRole('button', { name: 'احفظ التعديل' }));
    await screen.findByText('حُفظ التعديل.');
    expect(api.sent[0]!.body).toMatchObject({ payment_way: 'IN_RUN', expected_version: 1 });
    expect(api.sent[0]!.body).not.toHaveProperty('amount');
    expect(list.queryByText('خارج المسير')).toBeNull();
  });

  /** The form of the stored entry. */
  async function openEdit(user: User) {
    await openEntries(user);
    await user.click(within(await screen.findByRole('table', { name: 'الإضافات والخصومات والعمل الإضافي لهذا الشهر' })).getByRole('button', { name: /^تعديل/ }));
    return within(await screen.findByRole('dialog'));
  }

  it('the form of an entry outside says nothing of the net, until it is moved into the run', async () => {
    const api = setup();
    await api.ways({ payment_way: 'BOTH' });
    await api.add({ payment_way: 'OUTSIDE_RUN' });
    await api.calculate();
    const { user } = api.show();
    const form = await openEdit(user);
    expect(await form.findByRole('radio', { name: OUT })).toBeChecked();
    expect(form.queryByText(/يدخل التعديل الصافي/)).toBeNull();
    await user.click(form.getByRole('radio', { name: IN }));
    expect(form.getByText('يدخل التعديل الصافي بعد إعادة الحساب.')).toBeInTheDocument();
  });

  it('and one in the run says it also when it is moved out', async () => {
    const api = setup();
    await api.ways({ payment_way: 'BOTH' });
    await api.add();
    await api.calculate();
    const { user } = api.show();
    const form = await openEdit(user);
    await user.click(await form.findByRole('radio', { name: OUT }));
    expect(form.getByText('يدخل التعديل الصافي بعد إعادة الحساب.')).toBeInTheDocument();
  });

  it('another item while the ways cannot be read: the entry keeps its own way, and the form says that', async () => {
    let down = false;
    const api = setup([http.get('*/v1/payroll/entry-names', () => (down ? HttpResponse.json({ error: { code: 'SERVICE_UNAVAILABLE', message: 'x', request_id: 'r', details: [] } }, { status: 503 }) : undefined))]);
    await api.ways({ payment_way: 'BOTH' });
    await api.add({ payment_way: 'OUTSIDE_RUN' });
    const { user } = api.show();
    await openEntries(user);
    down = true;
    await user.click(within(await screen.findByRole('table', { name: 'الإضافات والخصومات والعمل الإضافي لهذا الشهر' })).getByRole('button', { name: /^تعديل/ }));
    const form = within(await screen.findByRole('dialog'));
    const type = form.getByRole('combobox', { name: /^النوع/ });
    await user.clear(type);
    await user.type(type, 'عمولة');
    expect(await form.findByText(/وتبقى طريقة دفعه كما هي: صرف يدوي خارج المسير/)).toBeInTheDocument();
    expect(form.queryByText(/بطريقة الدفع الافتراضية/)).toBeNull();
  });

  it.each([false, true])('from the row of an employee (calculated: %s): the line under the title follows the way', async (calculated) => {
    const api = setup();
    await api.ways({ payment_way: 'BOTH', default_payment_way: 'OUTSIDE_RUN' });
    if (calculated) await api.calculate();
    const { user } = api.show();
    await user.click((await screen.findAllByRole('button', { name: `أضف: إضافة (${api.person.full_name_ar})` }))[0]!);
    const form = within(await screen.findByRole('dialog'));
    await user.type(await form.findByRole('combobox', { name: /^النوع/ }), 'مكافأة');
    expect(await form.findByRole('radio', { name: OUT })).toBeChecked();
    expect(form.getByText(/يُسجَّل المبلغ ولا يدخل الصافي\.$/)).toBeInTheDocument();
    expect(form.queryByText(/بعد إعادة الحساب|يدخل عند حساب/)).toBeNull();
    await user.click(form.getByRole('radio', { name: IN }));
    expect(form.getByText(calculated ? /يدخل الصافي بعد إعادة الحساب/ : /يدخل عند حساب المسير/)).toBeInTheDocument();
  });

  it("in the employee's file too, and his list marks it", async () => {
    const api = setup();
    await api.ways({ payment_way: 'BOTH', default_payment_way: 'OUTSIDE_RUN' });
    const employee = { id: api.person.id, legal_entity_id: api.person.legal_entity_id, name: api.person.full_name_ar, code: api.person.employee_code };
    const { user } = renderScreen(<PayTab employee={employee} />, { client: api.client, permissions: HR });
    await user.click(await screen.findByRole('button', { name: 'إضافة مبلغ' }));
    const form = within(await screen.findByRole('dialog'));
    await user.type(await form.findByRole('combobox', { name: /^النوع/ }), 'مكافأة');
    expect(await form.findByRole('radio', { name: OUT })).toBeChecked();
    expect(form.getByText('يُسجَّل في هذا الشهر ولا يدخل الصافي.')).toBeInTheDocument();
    await user.type(form.getByLabelText(/^المبلغ/), '500');
    await user.type(form.getByLabelText(/^السبب/), 'طلب الإدارة');
    await submit(user, form);
    expect(await screen.findByText('حُفظ البند. يُصرف يدويًا خارج المسير، ولا يدخل في الصافي.')).toBeInTheDocument();
    expect(await screen.findByText('خارج المسير')).toBeInTheDocument();
  });
});

describe('what is paid outside, beside the run', () => {
  async function calculated(extra: RequestHandler[] = []) {
    const api = setup(extra);
    await api.calculate();
    const before = api.slip().net_amount;
    await api.ways({ payment_way: 'BOTH' });
    await api.add({ payment_way: 'OUTSIDE_RUN' });
    await api.add({ amount: 20_000 });
    await api.calculate();
    return { ...api, before };
  }

  it('a column of its own, in no other figure; the net has the other bonus alone', async () => {
    const api = await calculated();
    expect(api.slip().net_amount).toBe(api.before + 20_000);
    const { user } = api.show();
    expect(await screen.findByRole('columnheader', { name: 'يُصرف يدويًا خارج المسير' })).toBeInTheDocument();
    const cell = row(api).getByRole('button', { name: /^500\.00 .*يُصرف يدويًا خارج المسير/ });
    // Beside the figures of the run, and said to be no part of them.
    const apart = document.querySelector<HTMLElement>('[data-outside-apart]')!;
    expect(apart).toHaveTextContent(/يُصرف يدويًا خارج المسير، وليس ضمن هذه الأرقام:\s*مكافأة 500\.00/);
    await user.click(cell);
    expect(within(await screen.findByRole('dialog')).getByText('خارج المسير')).toBeInTheDocument();
  });

  it('newly entered outside: the amount here is not said to change when the run is calculated again', async () => {
    const api = setup();
    const other = api.paid[1]!;
    await api.ways({ payment_way: 'BOTH' });
    await api.add({ employee_id: other.id, payment_way: 'IN_RUN' });
    await api.calculate();
    await api.add({ payment_way: 'OUTSIDE_RUN' });
    const { user } = api.show();
    await screen.findByRole('columnheader', { name: 'مكافأة' });
    const at = [...document.querySelectorAll('[data-column]')].findIndex((head) => head.getAttribute('data-column') === 'EARNING:BONUS');
    await user.click(within(document.querySelector(`tr[data-employee="${api.person.id}"]`)!.children[at + 1] as HTMLElement).getByRole('button', { name: /^0\.00/ }));
    const drawer = within(await screen.findByRole('dialog', { name: 'مكافأة' }));
    expect(await drawer.findByText(/^له بالاسم نفسه/)).toHaveTextContent('500.00');
    expect(drawer.queryByText(/^تغيّر ما أُدخل بعد آخر حساب/)).toBeNull();
  });

  it('moved out of the run after the calculation: the amount here is the old one, and that is said', async () => {
    const api = setup();
    await api.ways({ payment_way: 'BOTH' });
    const entry = await api.add({ payment_way: 'IN_RUN' });
    await api.calculate();
    const moved = await payrollApi.updateEntry(api.client, api.run.id, entry.id, { amount: 50_000, payment_way: 'OUTSIDE_RUN', expected_version: entry.version!, reason: 'طلب الإدارة' });
    expect(moved.data?.payment_way).toBe('OUTSIDE_RUN');
    const { user } = api.show();
    await screen.findByRole('columnheader', { name: 'مكافأة' });
    await user.click(row(api).getByRole('button', { name: /500\.00.*مكافأة/ }));
    const drawer = within(await screen.findByRole('dialog', { name: 'مكافأة' }));
    expect(await drawer.findByText(/^تغيّر ما أُدخل بعد آخر حساب/)).toBeVisible();
  });

  it('stands in the payslip beside the table, under the net', async () => {
    const api = await calculated();
    const { user } = api.show();
    await screen.findByRole('columnheader', { name: 'يُصرف يدويًا خارج المسير' });
    await user.click(row(api).getByRole('button', { name: 'عرض' }));
    const drawer = within(await screen.findByRole('dialog', { name: 'قسيمة الراتب' }));
    const outside = drawer.getByRole('region', { name: 'يُصرف يدويًا خارج المسير' });
    expect(outside).toHaveTextContent(/مكافأة\s*500\.00/);
    const net = document.querySelector('[data-payslip-net]')!;
    expect(net.compareDocumentPosition(outside) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it('the sum stays on the run page when the amounts of the table cannot be read', async () => {
    const api = await calculated([http.get('*/v1/payroll/runs/:id/columns', () => HttpResponse.json({ error: { code: 'INTERNAL', message: '' } }, { status: 500 }))]);
    api.show();
    await waitFor(() => expect(document.querySelector('[data-outside-apart]')).toHaveTextContent(/500\.00/));
  });

  it('whoever approves the run sees it in the request, with or without the right to open the run', async () => {
    const api = await calculated();
    const { month, employee_count, net_total } = api.run;
    const request = { id: 'q', entity_ref: api.run.id, request_type_code: 'payroll_run', status: 'PENDING', facts: { month, employee_count, net_total, outside_run_people: 1, outside_run_total: 50_000 } } as unknown as ApprovalRequest;
    for (const permissions of [HR, grantedPermissions([])]) {
      const { unmount } = renderScreen(<PayrollApprovalDetails request={request} />, { client: api.client, permissions });
      expect((await screen.findByText('مجموع ما يُصرف خارج المسير، وليس ضمن الصافي')).nextElementSibling).toHaveTextContent(/500\.00/);
      expect(screen.getByText('لهم مبالغ تُصرف يدويًا خارج المسير').nextElementSibling).toHaveTextContent('1');
      expect(screen.queryByText(/أكثر من المستحق/)).toBeNull();
      unmount();
    }
    const over = renderScreen(<PayrollApprovalDetails request={{ ...request, facts: { ...request.facts, outside_run_excess_people: 2, outside_run_excess: 5_000 } } as unknown as ApprovalRequest} />, { client: api.client, permissions: HR });
    expect((await screen.findByText('سُجّل لهم يدويًا أكثر من المستحق')).nextElementSibling).toHaveTextContent('2');
    expect(screen.getByText(/^مجموع الزيادة المسجلة يدويًا/).nextElementSibling).toHaveTextContent('50.00');
    over.unmount();
    const none = renderScreen(<PayrollApprovalDetails request={{ ...request, facts: { month, employee_count, net_total } } as unknown as ApprovalRequest} />, { client: api.client, permissions: HR });
    await screen.findByText('صافي المسير كله');
    expect(screen.queryByText(/خارج المسير/)).toBeNull();
    none.unmount();
  });

  it('says how much of it belongs to people who are left out, because leaving out does not hold it back', async () => {
    const api = await calculated();
    const columns = (await api.client.GET('/v1/payroll/runs/{run_id}/columns', { params: { path: { run_id: api.run.id } } })).data!;
    expect(columns.outside_run_left_out).toBe(0);
    expect(columns.items_nobody_has!.map(({ code }) => code)).not.toContain('BONUS');
    const { unmount } = renderScreen(<OutsideApart total={50_000} excess={0} items={columns.outside_run} leftOut={0} />, { client: api.client });
    expect(document.querySelector('[data-outside-apart]')).toHaveTextContent(/500\.00/);
    expect(screen.queryByText(/استُبعد/)).toBeNull();
    unmount();
    renderScreen(<OutsideApart total={50_000} excess={0} items={columns.outside_run} leftOut={20_000} />, { client: api.client });
    expect(screen.getByText(/^منها 200\.00 ر\.س لمن استُبعد من المسير/)).toBeInTheDocument();
  });

  it('two people with one item, one of them with too much: the run owes the whole of the other (s3m4-1)', async () => {
    const api = await calculated();
    const slips = api.db.payslips.get(api.run.id)!;
    const item = { code: 'ATTENDANCE_DIFFERENCE_2026_11', name_ar: 'فرق حضور', name_en: 'Difference' };
    slips.forEach((slip) => delete slip.facts.outside_run);
    slips[0]!.facts.outside_run = [{ ...item, amount: 30_000 }];
    slips[1]!.facts.outside_run = [{ ...item, amount: -5_000 }];
    const columns = (await api.client.GET('/v1/payroll/runs/{run_id}/columns', { params: { path: { run_id: api.run.id } } })).data!;
    expect(columns).toMatchObject({ outside_run_total: 30_000, outside_run_excess: 5_000 });
    expect(columns.outside_run).toEqual([{ ...item, amount: 30_000, employee_count: 1, excess: 5_000, excess_employee_count: 1 }]);
    expect(totalAmount('outsideRun', slips[1]!, undefined)).toBe(0);
    api.show();
    await waitFor(() => expect(document.querySelector('[data-outside-apart]')).toHaveTextContent(/300\.00.*زيادة على المستحق: 50\.00/));
    expect(document.body.textContent).not.toContain('250.00');
  });

  it('no column and no line in a run without any', async () => {
    const api = setup();
    await api.add();
    await api.calculate();
    api.show();
    await screen.findByRole('table', { name: /رواتب الموظفين/ });
    await waitFor(() => expect(document.querySelector('[data-tile]')).not.toBeNull());
    expect(screen.queryByRole('columnheader', { name: 'يُصرف يدويًا خارج المسير' })).toBeNull();
    expect(document.querySelector('[data-outside-apart]')).toBeNull();
  });

  it("his drawer names it under his total and never as paid", async () => {
    const api = await calculated();
    const { user } = api.show();
    await screen.findByRole('table', { name: /رواتب الموظفين/ });
    await user.click(row(api).getByRole('button', { name: api.person.full_name_ar }));
    const drawer = within(await screen.findByRole('dialog', { name: api.person.full_name_ar }));
    const section = within(drawer.getByRole('region', { name: 'يُصرف يدويًا خارج المسير' }));
    expect(section.getByText('مكافأة')).toBeInTheDocument();
    expect(section.getByText(/500\.00/)).toBeInTheDocument();
    expect(section.getByText('لا يدخل في صافي الراتب. يُسجَّل دفعه بعد قفل المسير.')).toBeInTheDocument();
  });

  it('the payslip page has it under the net, also on paper', async () => {
    const api = await calculated();
    renderScreen(<PayslipPage runId={api.run.id} employeeId={api.person.id} />, { client: api.client, permissions: HR });
    const section = await screen.findByRole('region', { name: 'يُصرف يدويًا خارج المسير' });
    // As the server's PDF.
    expect(section).not.toHaveClass('print:hidden');
    expect(within(section).getByText(/500\.00/)).toBeInTheDocument();
    // The bonus the run pays is a line; the other one is not.
    expect(screen.getAllByRole('rowheader', { name: 'مكافأة' })).toHaveLength(1);
  });

  it('a bonus in the run says what has the same name outside it', async () => {
    const api = await calculated();
    const { user } = api.show();
    await screen.findByRole('table', { name: /رواتب الموظفين/ });
    await user.click(row(api).getByRole('button', { name: /^200\.00 .*مكافأة/ }));
    const drawer = within(await screen.findByRole('dialog', { name: 'مكافأة' }));
    expect(drawer.getByText(/^له بالاسم نفسه 500\.00 ر\.س تُصرف يدويًا خارج المسير، وليست في هذا المبلغ/)).toBeInTheDocument();
    expect(document.querySelectorAll('[data-entry]')).toHaveLength(1);
    // The history knows both, and says which one was outside.
    expect((await drawer.findAllByText(/^أُضيف بمبلغ/)).map((line) => line.textContent!.replace(/[\u2066\u2069]/g, '')).sort()).toEqual(['أُضيف بمبلغ 200.00', 'أُضيف بمبلغ 500.00، وطريقة الدفع: صرف يدوي خارج المسير']);
  });

  it('the file of the salary table takes the column along', () => {
    expect(fileColumns(['outsideRun', 'net'])).toEqual([{ column: 'OUTSIDE_RUN' }, { column: 'NET' }]);
  });
});

describe('the file of entries', () => {
  it('says which of its additions take the way outside, and how much that is', async () => {
    const api = setup();
    await api.ways({ payment_way: 'BOTH', default_payment_way: 'OUTSIDE_RUN' });
    const { user } = api.show();
    await openUpload(user);
    const dialog = within(screen.getByRole('dialog'));
    const lines = [`${api.paid[0]!.employee_code},,إضافة,مكافأة,500,,,`, `${api.paid[1]!.employee_code},,إضافة,عمولة,300,,,`];
    await user.upload(screen.getByRole('dialog').querySelector<HTMLInputElement>('input[type="file"]')!, new File([[MOCK_FILE_HEADER, ...lines].join('\n')], 'items.xlsx'));
    expect(await dialog.findByText(/^يُصرف منها يدويًا خارج المسير/)).toHaveTextContent(/500\.00/);
    expect(dialog.getAllByText('خارج المسير')).toHaveLength(1);
    await user.click(dialog.getByRole('button', { name: /^احفظ/ }));
    await waitFor(() => expect(api.db.entries.map(({ code, payment_way }) => [code, payment_way])).toEqual([['BONUS', 'OUTSIDE_RUN'], ['COMMISSION', 'IN_RUN']]));
  });

  it('marks a trip and an expense claim before the save, which are paid by hand from the start (q1047-4)', async () => {
    const api = setup();
    const { user } = api.show();
    await openUpload(user);
    const dialog = within(screen.getByRole('dialog'));
    const lines = [`${api.paid[0]!.employee_code},,إضافة,رحلة عمل,500,,,`, `${api.paid[1]!.employee_code},,إضافة,مطالبة مالية,300,,,`, `${api.paid[1]!.employee_code},,إضافة,مكافأة,100,,,`];
    await user.upload(screen.getByRole('dialog').querySelector<HTMLInputElement>('input[type="file"]')!, new File([[MOCK_FILE_HEADER, ...lines].join('\n')], 'items.xlsx'));
    expect(await dialog.findByText(/^يُصرف منها يدويًا خارج المسير/)).toHaveTextContent(/800\.00/);
    expect(dialog.getAllByText('خارج المسير')).toHaveLength(2);
    expect(api.db.entries).toHaveLength(0);
  });
});

describe('what is not calculated yet', () => {
  const entry = (over: Partial<RunEntry> = {}): RunEntry => ({ id: 'e1', run_id: 'r', employee_id: 'p', kind: 'ADDITION', code: 'BONUS', amount: 500, overtime_minutes: null, note: null, file_count: 0, created_at: '2026-12-01T00:00:00Z', version: 1, ...over });
  const AT = '2026-12-02T00:00:00Z';
  it('sums each way apart, and moving leaves one and comes into the other', () => {
    const inRun = entry();
    const outside = entry({ id: 'e2', amount: 300, payment_way: 'OUTSIDE_RUN' });
    const of = (entries: RunEntry[], changed: Parameters<typeof uncalculatedChanges>[1], way?: 'OUTSIDE_RUN') => uncalculatedChanges(entries, changed, AT, false, way);
    expect(of([inRun, outside], []).calculated('p', 'ADDITION')).toEqual({ value: 500, days: 0 });
    expect(of([inRun, outside], [], 'OUTSIDE_RUN').calculated('p', 'ADDITION')).toEqual({ value: 300, days: 0 });
    const moved = { ...inRun, payment_way: 'OUTSIDE_RUN' as const, version: 2 };
    const changed = withEdited([], inRun, moved, AT);
    expect(changed).toHaveLength(1);
    expect(of([moved], changed).correction('p', 'ADDITION')).toEqual({ before: { value: 500, days: 0 }, after: { value: 0, days: 0 } });
    expect(of([moved], changed, 'OUTSIDE_RUN').correction('p', 'ADDITION')).toEqual({ before: { value: 0, days: 0 }, after: { value: 500, days: 0 } });
  });
});

describe('the column of a table somebody set up before', () => {
  it('comes once, and stays away when it was taken out', () => {
    window.localStorage.setItem(viewKey('m'), JSON.stringify({ since: 11, design: 'new', layout: 'grouped', columns: [], extra: ['payment'], extraOld: [], sort: null }));
    const view = loadView('m');
    expect(view.extra).toEqual(['outsideRun', 'notes', 'payment']);
    saveView('m', { ...view, extra: ['payment'] });
    expect(loadView('m').extra).toEqual(['payment']);
    expect(DEFAULT_VIEW.extra).toContain('outsideRun');
  });
});
