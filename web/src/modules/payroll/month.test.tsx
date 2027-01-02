import { todayCivilDate } from '@datropix/date-utils';
import { payrollResources } from '@datropix/i18n/payroll';
import { screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { mayListRoute } from '@/app/routePermissions';
import { PERMISSION, type Permissions, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { type MonthMock, mockReason } from '@/mocks/payrollMonthHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { EmployeeFormPage } from '@/modules/people/EmployeeFormPage';
import { renderScreen } from '@/test/fakeApi';
import { MonthPage } from './MonthPage';
import { PayrollRunsPage } from './PayrollRunsPage';
import { type CheckPerson, type MonthState, REASON_CODES, fixOf, groupsOf, nextAction, nextKey, shownMonth, reasonChoices, reasonKey } from './monthModel';
import { readMonthQuery, readRunsQuery } from './paths';
import { payrollApi } from './payrollApi';

// Before and around the run of a month (T-0202): who is not paid and why, the way to repair it, the next step.
vi.setConfig({ testTimeout: 30_000 });

const HR = grantedPermissions([
  PERMISSION.employeeRead,
  PERMISSION.employeeWrite,
  PERMISSION.payrollRunRead,
  PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts,
  PERMISSION.timeAttendanceRead,
  PERMISSION.loansRead,
  PERMISSION.approvalsRead,
]);

function setup(month: MonthMock = {}) {
  const people = createPeopleDb({ count: 8 });
  const db = createPayrollDb({ people });
  db.month = month;
  const client = createMockApiClient([...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  const asked = { check: vi.spyOn(payrollApi, 'monthCheck'), state: vi.spyOn(payrollApi, 'monthState') };
  const run = db.runs.at(-1)!;
  const paid = people.employees.filter((one) => one.legal_entity_id === run.legal_entity_id && one.status === 'ACTIVE');
  return {
    db,
    run,
    client,
    asked,
    paid,
    noIban: paid.find((one) => !one.iban)!,
    show: (permissions: Permissions = HR, locale: 'ar' | 'en' = 'ar') => renderScreen(<MonthPage />, { client, permissions, locale }),
  };
}

const personRow = async (name: string) => within((await screen.findByText(name)).closest('li')!);

beforeEach(() => window.history.replaceState(null, '', '/payroll/month'));
afterEach(() => vi.restoreAllMocks());

describe('the list', () => {
  it('who stops the whole run stands first, with the hint at Art. 37 for a non-Saudi (T-0229)', async () => {
    const api = setup();
    const [a, b] = [api.paid.at(-1)!, api.paid.at(-2)!];
    api.db.month = {
      reasons: new Map([
        [a.id, [mockReason('CONTRACT_ENDED', 'STOPS', 'CONTRACT', { until: '2026-10-31', blocks_sending: true, article_37: true })]],
        [b.id, [mockReason('CONSENT_MISSING', 'STOPS', 'RUN', { blocks_sending: true })]],
      ]),
    };
    api.show(HR, 'en');
    const heading = await screen.findByRole('heading', { name: '2 employees stop the whole run from being sent' }, { timeout: 10_000 });
    const headings = screen.getAllByRole('heading', { level: 3 });
    expect(headings[0]).toBe(heading);
    const block = within(heading.closest('section')!);
    expect(block.getByText(/Art\. 37/)).toBeInTheDocument();
    expect(block.getByText(/date of his written consent is not recorded/)).toBeInTheDocument();
    expect(block.queryByText(/does not stop the salary/)).toBeNull();
  });

  it('a coming month in the address is this month: there is nothing to check yet', async () => {
    window.history.replaceState(null, '', '/payroll/month?month=2099-01');
    const api = setup();
    api.show();
    await waitFor(() => expect(api.asked.check).toHaveBeenCalled());
    for (const [, query] of [...api.asked.check.mock.calls, ...api.asked.state.mock.calls]) expect(query.month).toBe(todayCivilDate().slice(0, 7));
  });

  it('names who is not paid with the way to the exact field; repaired, he is gone at the next visit', async () => {
    const api = setup();
    const first = api.show();
    expect(await screen.findByRole('heading', { name: 'راتب واحد لن يُدفع' }, { timeout: 10_000 })).toBeInTheDocument();
    const row = await personRow(api.noIban.full_name_ar);
    expect(row.getByText(/لا رقم آيبان في ملفه/)).toBeInTheDocument();
    expect(row.getByRole('link', { name: `أضف الآيبان (${api.noIban.full_name_ar})` })).toHaveAttribute('href', `/people/employees/${api.noIban.id}/edit?field=iban`);
    expect(screen.getByText(/^آخر فحص/)).toBeInTheDocument();
    expect(screen.getByText(`شمل الفحص ${api.paid.length} موظفين.`)).toBeInTheDocument();
    expect(screen.getByText(/الشهر لم ينته، فالحضور محسوب حتى أمس/)).toBeInTheDocument();
    first.unmount();

    api.noIban.iban = api.paid[0]!.iban;
    api.show();
    expect(await screen.findByText('لا شيء يوقف الرواتب')).toBeInTheDocument();
    // Once per opening, whatever the page did in between.
    expect(api.asked.check).toHaveBeenCalledTimes(2);
  });

  it('several reasons stand at one person, what stops the salary first; the choice of a reason narrows the list', async () => {
    const api = setup();
    const { noIban, paid, run } = api;
    const loan = '77777777-7777-4777-8777-777777777777';
    const request = '88888888-8888-4888-8888-888888888888';
    api.db.month!.reasons = new Map([
      [noIban.id, [mockReason('CONTRACT_ENDS_IN_MONTH', 'CHANGES', 'CONTRACT', { until: '2026-12-20' })]],
      [paid[0]!.id, [mockReason('LEAVE_WAITING', 'CHANGES', 'LEAVE_REQUEST', { record_id: loan, approval_request_id: request, from: '2026-12-21', until: '2026-12-23' })]],
      [paid[1]!.id, [mockReason('LOAN_NOT_PAID_OUT', 'CHANGES', 'LOAN', { record_id: loan }), mockReason('A_NEW_WARNING', 'CHANGES', 'RUN')]],
    ]);
    const { user } = api.show();
    const both = within((await screen.findByText(noIban.full_name_ar)).closest('li')!).getAllByRole('listitem');
    expect(both).toHaveLength(2);
    expect(both[0]).toHaveTextContent('لا رقم آيبان');
    // The whole month is paid although the contract ends: what HR must do is said.
    expect(both[1]).toHaveTextContent(/فيُحسب له راتب الشهر كاملًا.*فأنهِ خدمته.*فجدّد عقده/);
    expect(both[1]).toHaveTextContent('هذا لا يوقف الراتب');
    expect(within(both[1]!).getByRole('link')).toHaveAttribute('href', `/people/employees/${noIban.id}?tab=contract`);
    expect(screen.getByRole('heading', { name: 'راتبان يُدفعان وقد يتغير مبلغهما' })).toBeInTheDocument();

    const waiting = await personRow(paid[0]!.full_name_ar);
    expect(waiting.getByRole('link')).toHaveAttribute('href', `/requests/${request}`);
    const other = await personRow(paid[1]!.full_name_ar);
    expect(other.getAllByRole('link').map((link) => link.getAttribute('href'))).toEqual([`/loans/${loan}`, `/payroll/runs/${run.id}`]);
    expect(other.getByText(/تنبيه يحتاج مراجعة/)).toBeInTheDocument();
    expect(document.body).not.toHaveTextContent('A_NEW_WARNING');

    await user.selectOptions(screen.getByRole('combobox', { name: 'السبب' }), 'لا آيبان (1)');
    expect(screen.queryByText(paid[0]!.full_name_ar)).toBeNull();
    expect(screen.getByText(noIban.full_name_ar)).toBeInTheDocument();
  });

  it('checks again only when asked; while payroll is busy it says so calmly and keeps the old list', async () => {
    const api = setup();
    const { user } = api.show();
    await screen.findByText(api.noIban.full_name_ar);
    expect(api.asked.check).toHaveBeenCalledTimes(1);
    api.db.month!.busy = true;
    await user.click(screen.getByRole('button', { name: 'افحص مرة أخرى' }));
    expect(await screen.findByText(/الرواتب تُحسب الآن من مكان آخر/)).toBeInTheDocument();
    expect(screen.queryByRole('alert')).toBeNull();
    expect(screen.getByText('القائمة أدناه من الفحص السابق.')).toBeInTheDocument();
    expect(screen.getByText(api.noIban.full_name_ar)).toBeInTheDocument();
    api.db.month!.busy = false;
    await user.click(screen.getByRole('button', { name: 'افحص مرة أخرى' }));
    await waitFor(() => expect(screen.queryByText(/الرواتب تُحسب الآن/)).toBeNull());
    expect(api.asked.state).toHaveBeenCalledTimes(3);
  });

  it('the first check finds payroll busy: the steps are there, the sentence too, no fault', async () => {
    const api = setup({ busy: true });
    api.show(HR, 'en');
    expect(await screen.findByText(/nothing is broken/)).toBeInTheDocument();
    expect(await screen.findByRole('list', { name: 'Steps of the month' })).toBeInTheDocument();
    expect(screen.queryByRole('alert')).toBeNull();
  });
});

describe('the steps', () => {
  it('a company that pays from the confirmed sheet: attendance first, with whom it waits for and the way to the sheet', async () => {
    const api = setup();
    api.db.attendance.source = 'CONFIRMED_SHEET';
    api.db.month!.waitsFor = api.paid.slice(0, 2);
    api.show();
    expect(await screen.findByText('أكّدوا كشف حضور الشهر')).toBeInTheDocument();
    expect(screen.getAllByText(`تنتظر أحد هؤلاء: ${api.paid[0]!.full_name_ar}، ${api.paid[1]!.full_name_ar}.`).length).toBeGreaterThan(0);
    expect(screen.getByRole('link', { name: 'افتح كشف الحضور' })).toHaveAttribute('href', `/time/sheet?entity=${api.run.legal_entity_id}&month=${api.run.month}`);
    expect(screen.queryByText(/يمكن إكمال الرواتب دون هذه الخطوة/)).toBeNull();
    const steps = within(screen.getByRole('list', { name: 'خطوات الشهر' })).getAllByRole('listitem');
    expect(steps).toHaveLength(6);
    expect(steps.filter((step) => step.getAttribute('aria-current') === 'step')).toHaveLength(1);
  });

  it.each(['LIVE', 'NONE'] as const)('a company that pays without the sheet (%s): the next thing is what its pay needs (T-0230)', async (source) => {
    const api = setup();
    api.db.attendance.source = source;
    api.show();
    expect(await screen.findByText('احسب المسير')).toBeInTheDocument();
    expect(screen.queryByText('أكّدوا كشف حضور الشهر')).toBeNull();
    const steps = within(screen.getByRole('list', { name: 'خطوات الشهر' })).getAllByRole('listitem');
    expect(steps[0]).toHaveTextContent('لا يحتاجه راتب شركتكم');
    expect(steps.filter((step) => step.getAttribute('aria-current') === 'step').map((step) => step.textContent)).toEqual([expect.stringContaining('حساب المسير')]);
  });

  it('without a sheet a request that waits still comes first', () => {
    const steps = [
      { step: 'ATTENDANCE', state: 'NOW', required: false },
      { step: 'REQUESTS', state: 'LATER', required: false },
      { step: 'CALCULATE', state: 'LATER', required: true },
    ];
    const shown = shownMonth({ next_step: 'ATTENDANCE', steps } as unknown as MonthState);
    expect([shown.next_step, ...shown.steps.map(({ state }) => state)]).toEqual(['REQUESTS', 'APART', 'NOW', 'LATER']);
    const needed = { next_step: 'ATTENDANCE', steps: steps.map((step) => ({ ...step, required: true })) } as unknown as MonthState;
    expect(shownMonth(needed)).toBe(needed);
  });

  it('requests that wait for others are shown in the list of this page', async () => {
    const api = setup({ attendanceConfirmedAt: '2026-12-02T08:00:00Z' });
    api.db.month!.reasons = new Map([[api.paid[0]!.id, [mockReason('CORRECTION_WAITING', 'CHANGES', 'ATTENDANCE_CORRECTION', { from: '2026-12-01', until: '2026-12-01' })]]]);
    const { user } = api.show();
    expect(await screen.findByText('طلب واحد يمس رواتب الشهر ينتظر القرار')).toBeInTheDocument();
    await screen.findByText(api.noIban.full_name_ar);
    await user.click(screen.getByRole('button', { name: 'اعرض الطلبات المنتظرة' }));
    expect(screen.getByRole('heading', { name: 'فحص الرواتب' })).toHaveFocus();
    expect(screen.getByRole('combobox', { name: 'السبب' })).toHaveDisplayValue('كل ما ينتظر قرارًا (1)');
    expect(screen.queryByText(api.noIban.full_name_ar)).toBeNull();
    expect(screen.getByText(api.paid[0]!.full_name_ar)).toBeInTheDocument();
  });

  it('the action of every state leads to one place, and to nothing this user may not do', () => {
    const run = { id: 'r', status: 'CALCULATED', approval_request_id: 'q' } as MonthState['run'];
    const at = (next: MonthState['next_step'], over: Partial<MonthState> = {}, you = false) =>
      ({ legal_entity_id: 'e', month: '2026-12', month_over: true, run, next_step: next, steps: next ? [{ step: next, state: 'NOW', waits_for_you: you }] : [], ...over }) as unknown as MonthState;
    const href = (state: MonthState, rights = HR) => {
      const action = nextAction(state, rights);
      return action && 'href' in action ? action.href : action;
    };
    const READER = grantedPermissions([PERMISSION.payrollRunRead]);
    expect(href(at('ATTENDANCE'), READER)).toBeNull();
    expect(href(at('REQUESTS', {}, true))).toBe('/approvals');
    expect(href(at('CALCULATE', { run: null }))).toBe('/payroll/runs?entity=e&new=2026-12');
    expect(href(at('CALCULATE', { run: null }), READER)).toBeNull();
    expect(href(at('SEND'))).toBe('/payroll/runs/r');
    expect(href(at('APPROVE', {}, true))).toBe('/requests/q');
    expect(href(at('APPROVE'))).toBe('/payroll/runs/r');
    expect(href(at(null))).toBe('/payroll/runs/r');
    expect([at('CALCULATE', { run: null }), at('CALCULATE'), at('SEND'), at(null)].map(nextKey)).toEqual(['CREATE', 'RECALCULATE', 'SEND', 'LOCKED']);
  });
});

describe('who sees it', () => {
  it('without the right to read payroll: no page, no menu entry, no card, and nothing is asked', async () => {
    const api = setup();
    const nobody = grantedPermissions([PERMISSION.employeeRead]);
    const page = api.show(nobody);
    expect(document.body).not.toHaveTextContent('شهر الرواتب');
    expect(api.asked.check).not.toHaveBeenCalled();
    expect(api.asked.state).not.toHaveBeenCalled();
    expect(mayListRoute('/payroll/month', nobody.can)).toBe(false);
    page.unmount();
    renderScreen(<PayrollRunsPage />, { client: api.client, permissions: nobody });
    expect(await screen.findByText('لا تملك صلاحية لعرض هذه الصفحة')).toBeInTheDocument();
    expect(screen.queryByRole('region', { name: /^حالة مسير الرواتب/ })).toBeNull();
  });

  it('a person without the right to change the file reads who can repair it, not a button that fails', async () => {
    const api = setup();
    api.show(grantedPermissions([PERMISSION.payrollRunRead, PERMISSION.employeeRead]));
    const row = await personRow(api.noIban.full_name_ar);
    expect(row.queryByRole('link')).toBeNull();
    expect(row.getByText('يصلحه من يملك صلاحية هذا المكان.')).toBeInTheDocument();
  });
});

describe('on the payroll page', () => {
  it('the count costs a calculation: it comes when somebody presses, and the last one is remembered', async () => {
    const api = setup();
    const first = renderScreen(<PayrollRunsPage />, { client: api.client, permissions: HR });
    const card = within(await screen.findByRole('region', { name: /^حالة مسير الرواتب/ }));
    expect(card.getByText('لم يُفحص في هذه الزيارة.')).toBeInTheDocument();
    // No share is claimed before a check.
    expect(card.getByRole('img', { name: 'لم تُعرف نسبة الرواتب السليمة بعد' })).toHaveTextContent('—');
    expect(api.asked.check).not.toHaveBeenCalled();
    await first.user.click(card.getByRole('button', { name: 'افحص الآن' }));
    // One sentence for all legal entities; the details open where somebody is not paid.
    expect(await card.findByText(/راتب واحد لن يُدفع/)).toBeInTheDocument();
    // One stopped: never a hundred, and not called good.
    const share = card.getByRole('img', { name: /^رواتب بلا سبب يوقفها: \d+%$/ });
    expect(Number(/\d+/.exec(share.textContent!)![0])).toBeLessThan(100);
    expect(card.getByText(/^(متوسط|يحتاج إلى مراجعة)$/)).toBeInTheDocument();
    expect(card.getByRole('link', { name: 'تفاصيل' })).toHaveAttribute('href', `/payroll/month?entity=${api.run.legal_entity_id}&month=${api.run.month}`);
    const asked = api.asked.check.mock.calls.length;
    first.unmount();
    renderScreen(<PayrollRunsPage />, { client: api.client, permissions: HR });
    expect(await screen.findByText(/راتب واحد لن يُدفع/)).toBeInTheDocument();
    expect(api.asked.check).toHaveBeenCalledTimes(asked);
  });

  it('"create the run" opens the dialog for that month and creates nothing by itself', async () => {
    const api = setup();
    const entity = api.run.legal_entity_id;
    window.history.replaceState(null, '', `/payroll/runs?entity=${entity}&new=2026-10`);
    const before = api.db.runs.length;
    const { user } = renderScreen(<PayrollRunsPage />, { client: api.client, permissions: HR });
    const dialog = within(await screen.findByRole('dialog', { name: 'مسير رواتب جديد' }));
    expect(dialog.getByLabelText(/^الشهر/)).toHaveValue('2026-10');
    expect(api.db.runs).toHaveLength(before);
    await user.keyboard('{Escape}');
    // The month stays in view, and a reload does not open the dialog again.
    expect(window.location.search).toBe(`?entity=${entity}&month=2026-10`);
  });
});

it('the employee form opens at the field it was asked for', async () => {
  const api = setup();
  window.history.replaceState(null, '', `/people/employees/${api.noIban.id}/edit?field=iban`);
  renderScreen(<EmployeeFormPage id={api.noIban.id} />, { client: api.client, permissions: HR });
  await waitFor(() => expect(document.activeElement).toHaveAttribute('name', 'iban'));
});

describe('words and rules', () => {
  it('every reason has its sentence and its short name in both languages', () => {
    for (const locale of ['ar', 'en'] as const) {
      const { reason, short } = payrollResources[locale].payMonth as { reason: Record<string, string>; short: Record<string, string> };
      expect(Object.keys(reason).sort()).toEqual([...REASON_CODES, 'OTHER'].sort());
      expect(Object.keys(short).sort()).toEqual([...REASON_CODES, 'OTHER'].sort());
    }
    expect(reasonKey('A_NEW_WARNING')).toBe('OTHER');
  });

  it('places, groups and choices', () => {
    const person = (id: string, ...reasons: CheckPerson['reasons']): CheckPerson => ({ employee: { id, employee_code: id, full_name_ar: id, full_name_en: id }, reasons });
    const iban = mockReason('NO_IBAN', 'STOPS', 'BANK_ACCOUNT');
    const leave = mockReason('LEAVE_WAITING', 'CHANGES', 'LEAVE_REQUEST');
    const net = mockReason('NET_ZERO', 'STOPS', 'RUN');
    const items = [person('a', leave), person('b', iban, leave), person('c', iban)];
    expect(groupsOf(items, '').stopped.map(({ employee }) => employee.id)).toEqual(['b', 'c']);
    expect(groupsOf(items, 'WAITING').changed.map(({ employee }) => employee.id)).toEqual(['a']);
    expect(reasonChoices(items)).toEqual([{ value: 'NO_IBAN', count: 2 }, { value: 'LEAVE_WAITING', count: 2 }, { value: 'WAITING', count: 2 }]);
    const href = (run_id: string | null, run_status: 'DRAFT' | 'LOCKED' | null) => fixOf(items[0]!, net, { month: '2026-12', run_id, run_status }, HR)?.href;
    expect(href(null, null)).toBe('/people/employees/a?tab=pay');
    expect(href('r', 'DRAFT')).toBe('/payroll/runs/r');
    expect(href('r', 'LOCKED')).toBe('/payroll/runs/r/payslips/a');
    expect(fixOf(items[0]!, leave, { month: '2026-12', run_id: null, run_status: null }, HR)?.href).toBe('/time/attendance?employee=a&month=2026-12');
    // Without the right to a loan or to a request there is no button to it.
    const reader = grantedPermissions([PERMISSION.payrollRunRead]);
    const open = { month: '2026-12', run_id: null, run_status: null };
    const loan = mockReason('LOAN_NOT_PAID_OUT', 'CHANGES', 'LOAN', { record_id: 'l' });
    const asked = mockReason('LEAVE_WAITING', 'CHANGES', 'LEAVE_REQUEST', { approval_request_id: 'q' });
    expect([loan, asked].map((reason) => fixOf(items[0]!, reason, open, HR)?.href)).toEqual(['/loans/l', '/requests/q']);
    expect([loan, asked].map((reason) => fixOf(items[0]!, reason, open, reader))).toEqual([null, null]);
    expect(readMonthQuery('?entity=x&month=2026-13')).toEqual({ entity: null, month: null });
    expect(readRunsQuery('?new=2026-12').newMonth).toBe('2026-12');
  });
});
