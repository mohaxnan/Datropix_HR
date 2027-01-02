import { todayCivilDate } from '@datropix/date-utils';
import { render, screen, waitFor, within } from '@testing-library/react';
import { HttpResponse, type RequestHandler, http } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { calculate, createPayrollDb, createPayrollHandlers, runSummaryOf, sendRun } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { leaveOut } from '@/mocks/salaryHoldsMock';
import { monthOf } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { PayrollRunPage } from '../PayrollRunPage';
import { formatSar } from '../payrollModel';
import { DEFAULT_VIEW, changedChoices, saveView as storeView, sorted } from '../tableView';
import { CutName } from './ColumnHead';
import { columnRule } from './columnRules';
import { customise, saveView, showNet } from './runPageTestKit';

// What the run's table says about what it shows (T-0280 S5): counts, who is not paid, its columns, and the figures above it.
vi.setConfig({ testTimeout: 40_000 });

vi.mock('@/modules/auth/session', async (original) => ({
  ...(await original<typeof import('@/modules/auth/session')>()),
  useOptionalSession: () => ({ state: { status: 'signed-in', session: { membership_id: 'member-1', memberships: [] } } }),
}));

const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts]);

function setup({ count = 6, previous = true, extra = [] }: { count?: number; previous?: boolean; extra?: RequestHandler[] } = {}) {
  const people = createPeopleDb({ count });
  const db = createPayrollDb({ people });
  const run = db.runs.find((one) => one.month === monthOf(todayCivilDate()))!;
  if (!previous) db.runs.splice(0, db.runs.length, run);
  calculate(db, run);
  const client = createMockApiClient([...extra, ...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  const slips = () => db.payslips.get(run.id)!;
  return {
    db, run, slips,
    nameOf: (id: string) => people.employees.find((one) => one.id === id)!.full_name_ar,
    show: (locale: 'ar' | 'en' = 'ar') => renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions: HR, locale }),
  };
}
const table = () => screen.findByRole('table', { name: /رواتب الموظفين في هذا المسير/ });
const shownPeople = () => [...document.querySelectorAll('tr[data-employee]')].map((row) => row.getAttribute('data-employee'));
const tabs = () => within(screen.getByRole('group', { name: 'مَن يظهر في الجدول' })).getAllByRole('button');
const counts = () => tabs().map((one) => Number(/\d+$/.exec(one.textContent!)![0]));
const cellOf = (id: string, column: string) => {
  const heads = [...document.querySelectorAll('[data-column]')].map((head) => head.getAttribute('data-column'));
  return document.querySelector(`[data-employee="${id}"]`)!.children[heads.indexOf(column) + 1]!;
};

beforeEach(() => {
  window.localStorage.clear();
  window.history.replaceState(null, '', '/payroll/runs/x');
  vi.spyOn(window, 'matchMedia').mockImplementation(
    (query) => ({ matches: true, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList,
  );
});
afterEach(() => vi.restoreAllMocks());

describe('who is shown', () => {
  it('each tab counts what the search leaves of it', async () => {
    const api = setup();
    const out = api.slips()[1]!.employee_id;
    leaveOut(api.db, api.run.id, out, 'NO_CONTRACT');
    const { user } = api.show();
    await table();
    const all = api.slips().length;
    await waitFor(() => expect(counts()).toEqual([all, all - 1, 1]));
    await user.type(screen.getByRole('searchbox'), api.nameOf(out));
    await waitFor(() => expect(shownPeople()).toEqual([out]));
    expect(counts()).toEqual([1, 0, 1]);
  });

  it('whoever is not paid stands last, whichever way the amounts go', async () => {
    const api = setup();
    const byNet = [...api.slips()].sort((a, b) => b.net_amount - a.net_amount);
    // The highest net of all: by his amount he would be first.
    const out = byNet[0]!.employee_id;
    leaveOut(api.db, api.run.id, out, 'NO_CONTRACT');
    const { user } = api.show();
    await table();
    await waitFor(() => expect(cellOf(out, 'net')).toHaveTextContent('مستبعد'));
    // Greyed as his dashes are; the others stand out.
    expect([...document.querySelectorAll('tr[data-employee] [data-person-button]')].filter((one) => one.classList.contains('text-muted-foreground')).map((one) => one.closest('tr')!.dataset.employee)).toEqual([out]);
    const sort = () => within(document.querySelector<HTMLElement>('[data-column="net"]')!).getByRole('button', { name: 'الراتب الصافي' });
    await user.click(sort());
    expect(shownPeople()[0]).toBe(byNet[1]!.employee_id);
    expect(shownPeople().at(-1)).toBe(out);
    await user.click(sort());
    expect(shownPeople().at(-1)).toBe(out);
  });

  const askToSend = async (user: ReturnType<ReturnType<typeof setup>['show']>['user']) => {
    await user.click(await screen.findByRole('button', { name: 'إرسال المسير للموافقة' }));
    return within(await screen.findByRole('dialog', { name: 'إرسال المسير للموافقة' }));
  };
  const submit = 'نعم، أرسل للموافقة';

  it('sending says whom the run pays and the net they get, without the left-out person (q1084-1)', async () => {
    const api = setup();
    const out = api.slips()[1]!;
    leaveOut(api.db, api.run.id, out.employee_id, 'NO_CONTRACT');
    expect(out.net_amount).toBeGreaterThan(0);
    const { user } = api.show();
    await table();
    const dialog = await askToSend(user);
    const valueOf = async (label: string) => (await dialog.findByText(label)).nextElementSibling;
    expect(await valueOf('موظفون يُصرف لهم')).toHaveTextContent(new RegExp(`^${api.slips().length - 1}$`));
    expect(await valueOf('صافي الرواتب')).toHaveTextContent(formatSar(api.slips().reduce((sum, one) => sum + one.net_amount, 0) - out.net_amount));
    expect(await valueOf('المستبعدون')).toHaveTextContent(/^1$/);
    await waitFor(() => expect(dialog.getByRole('button', { name: submit })).toBeEnabled());
  });

  it('nobody sends while who is left out cannot be read: it says so and asks again (q1084-2)', async () => {
    let broken = true;
    const api = setup({ extra: [http.get('*/v1/payroll/runs/:runId/summary', () => (broken ? HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: 'r', details: [] } }, { status: 500 }) : undefined))] });
    const { user } = api.show();
    await table();
    const dialog = await askToSend(user);
    const warning = (await dialog.findByText(/^تعذّر التحقق ممن استُبعد من المسير/)).closest<HTMLElement>('[role=alert]')!;
    expect(dialog.queryByText('المستبعدون')).toBeNull();
    expect(dialog.queryByText('صافي الرواتب')).toBeNull();
    expect(dialog.getByRole('button', { name: submit })).toBeDisabled();
    broken = false;
    await user.click(within(warning).getByRole('button'));
    expect((await dialog.findByText('المستبعدون')).nextElementSibling).toHaveTextContent(/^0$/);
    await waitFor(() => expect(dialog.getByRole('button', { name: submit })).toBeEnabled());
  });

  it('a sending whose answer was lost is found out, not sent or refused again (q1098-6); the drawer names the run (q1098-7)', async () => {
    let posts = 0;
    const holder: { api?: ReturnType<typeof setup> } = {};
    const api = setup({
      extra: [
        http.post('*/v1/payroll/runs/:runId/review', () => {
          posts += 1;
          sendRun(holder.api!.db, holder.api!.run);
          return HttpResponse.error();
        }),
      ],
    });
    holder.api = api;
    const { user } = api.show();
    await table();
    const dialog = await askToSend(user);
    expect(document.querySelector('[data-which-run]')).toHaveTextContent(/ · .*\d{4}/);
    await waitFor(() => expect(dialog.getByRole('button', { name: submit })).toBeEnabled());
    await user.click(dialog.getByRole('button', { name: submit }));
    expect(await screen.findByText('أُرسل المسير للموافقة.')).toBeInTheDocument();
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(posts).toBe(1);
  });

  it('a dash stands for all his amounts and days, while his calculated pay stays in the totals', async () => {
    const api = setup();
    const slip = api.slips()[1]!;
    leaveOut(api.db, api.run.id, slip.employee_id, 'NO_CONTRACT');
    storeView('member-1', { ...DEFAULT_VIEW, extra: [...DEFAULT_VIEW.extra, 'diff'] });
    api.show();
    await table();
    await waitFor(() => expect(cellOf(slip.employee_id, 'net')).toHaveTextContent(/^مستبعد$/));
    for (const column of ['EARNING:BASIC', 'deductionTotal', 'workDays', 'diff']) expect(cellOf(slip.employee_id, column), column).toHaveTextContent(/^—$/);
    expect(slip.net_amount).toBeGreaterThan(0);
    expect(within(await table()).getAllByRole('row').at(-1)!).toHaveTextContent(formatSar(api.slips().reduce((sum, one) => sum + one.net_amount, 0)));
  });

  it('the sign of a heading stands after its name, and the old look has none', async () => {
    const api = setup();
    const { user } = api.show();
    await table();
    const head = () => document.querySelector<HTMLElement>('th[data-column="EARNING:BASIC"]')!;
    const buttons = () => within(head()).getAllByRole('button');
    await waitFor(() => expect(buttons()).toHaveLength(2));
    expect(buttons()[0]).toHaveTextContent('الراتب الأساسي');
    await user.click(screen.getByRole('switch', { name: 'جدول الرواتب الجديد' }));
    await waitFor(() => expect(buttons()).toHaveLength(1));
    expect(buttons()[0]).toHaveTextContent('الراتب الأساسي');
  });

  it('on a phone his tag stands under his name, where his net would be', async () => {
    vi.spyOn(window, 'matchMedia').mockImplementation((query) => ({ matches: false, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList);
    const api = setup();
    const slip = api.slips()[1]!;
    leaveOut(api.db, api.run.id, slip.employee_id, 'NO_CONTRACT');
    api.show();
    await table();
    const name = () => document.querySelector<HTMLElement>(`tr[data-employee="${slip.employee_id}"] th`)!;
    await waitFor(() => expect(name()).toHaveTextContent('مستبعد'));
    expect(name()).not.toHaveTextContent('الصافي');
  });

  it('the last row says whose amounts it holds: of those found, also the left-out ones, and only them in their tab', async () => {
    const api = setup();
    const out = api.slips()[1]!;
    leaveOut(api.db, api.run.id, out.employee_id, 'NO_CONTRACT');
    const { user } = api.show();
    await table();
    const last = async () => within(await table()).getAllByRole('row').at(-1)!;
    await waitFor(async () => expect(await last()).toHaveTextContent('للمسير كله، ومنهم مستبعد واحد'));
    await user.type(screen.getByRole('searchbox'), api.nameOf(out.employee_id));
    await waitFor(() => expect(shownPeople()).toEqual([out.employee_id]));
    for (const which of [0, 2]) {
      await user.click(tabs()[which]!);
      const row = await last();
      expect(row).toHaveTextContent('إجمالي الظاهرين موظف واحد');
      expect(row).toHaveTextContent('منها المبالغ المحسوبة لمستبعد واحد');
      expect(row).not.toHaveTextContent('للمسير كله');
      expect(row).toHaveTextContent(formatSar(out.net_amount));
    }
  });

  it('a calculated net below zero is said in the drawer of whoever is not paid', async () => {
    const api = setup();
    const out = api.slips()[1]!;
    out.deduction_amount = out.gross_amount + 12_300;
    out.net_amount = -12_300;
    leaveOut(api.db, api.run.id, out.employee_id, 'NO_CONTRACT');
    const { user } = api.show();
    await table();
    await waitFor(() => expect(cellOf(out.employee_id, 'net')).toHaveTextContent('مستبعد'));
    await user.click(document.getElementById(`run-row-name-${out.employee_id}`)!);
    expect((await screen.findByRole('dialog')).querySelector('[data-calculated-net]')).toHaveTextContent(`الصافي المحسوب: ${formatSar(-12_300)}`);
  });

  it('an empty tab says why it is empty', async () => {
    const api = setup({ count: 3 });
    const { user } = api.show();
    await table();
    await waitFor(() => expect(tabs()).toHaveLength(3));
    await user.click(tabs()[2]!);
    expect(await screen.findByText('لا يوجد مستبعدون')).toBeInTheDocument();
    expect(screen.getByText('كل الموظفين يُصرف لهم في هذا المسير.')).toBeInTheDocument();
  });

  it('a run in which nobody is paid says so, and where the reason stands', async () => {
    const api = setup({ count: 3 });
    for (const { employee_id } of api.slips()) leaveOut(api.db, api.run.id, employee_id, 'NO_CONTRACT');
    const { user } = api.show();
    await table();
    await waitFor(() => expect(counts()[1]).toBe(0));
    await user.click(tabs()[1]!);
    expect(await screen.findByText('لا أحد في هذا المسير')).toBeInTheDocument();
    expect(screen.getByText('كل الموظفين مستبعدون. افتح «مستبعدون» لترى السبب.')).toBeInTheDocument();
  });
});

describe('the figures against the last run', () => {
  const change = async (key: string) => waitFor(() => document.querySelector<HTMLElement>(`[data-tile="${key}"] [data-change]`) ?? Promise.reject(new Error(`no change of ${key}`)));

  it('the percentage says the amount it is counted from', async () => {
    const api = setup();
    const { user } = api.show();
    await table();
    await showNet(user);
    const before = runSummaryOf(api.db, api.run, api.slips()).previous!.totals.net;
    expect((await change('net')).title).toMatch(new RegExp(`^في مسير .*: ${formatSar(before).replace('.', '\\.')} ر\\.س$`));
  });

  it('without a last run there is a dash and no number made up', async () => {
    const api = setup({ previous: false });
    const { user } = api.show();
    await table();
    await showNet(user);
    const net = await change('net');
    expect(net).toHaveTextContent('— لا يوجد مسير سابق مقفل للمقارنة.');
    expect(net.querySelector('[aria-hidden]')!.textContent).toBe('—');
  });
});

describe('what the table says beside its figures', () => {
  const LINE = { quantity: null, unit: null, rate_bp: null };

  it('the sign of more stands beside an amount and not beside 0.00, which opens all the same', async () => {
    const api = setup();
    api.slips()[0]!.lines.push({ ...LINE, code: 'OVERTIME', kind: 'EARNING', amount: 12_500 });
    const { user } = api.show();
    await table();
    const [paid, ...rest] = api.slips().map((slip) => cellOf(slip.employee_id, 'EARNING:OVERTIME').querySelector<HTMLElement>('button[data-amount]')!);
    expect(paid).toHaveTextContent('125.00');
    expect(paid!.querySelector('svg')).not.toBeNull();
    for (const zero of rest) {
      expect(zero).toHaveTextContent('0.00');
      expect(zero.querySelector('svg')).toBeNull();
    }
    await user.click(rest[0]!);
    expect(await screen.findByRole('dialog')).toBeVisible();
  });

  it('how an allowance is worked out stands in the drawer of its amount, not in the head; the basic salary keeps its sign', async () => {
    const api = setup();
    const slip = api.slips()[0]!;
    const housing = slip.lines.find(({ code }) => code === 'HOUSING')!;
    const { user } = api.show();
    await table();
    expect(document.querySelector('[data-column="EARNING:BASIC"] [data-column-info]')).not.toBeNull();
    expect(document.querySelector('[data-column="EARNING:HOUSING"]')).not.toBeNull();
    expect(document.querySelector('[data-column="EARNING:HOUSING"] [data-column-info]')).toBeNull();
    await user.click(cellOf(slip.employee_id, 'EARNING:HOUSING').querySelector<HTMLElement>('button[data-amount]')!);
    const drawer = await screen.findByRole('dialog');
    expect(drawer).toHaveTextContent(formatSar(housing.amount));
    const how = within(drawer).getByRole('region', { name: 'طريقة الحساب' });
    expect(how).toHaveTextContent('المبلغ الشهري للبند، كما هو في آخر يوم مدفوع من الشهر.');
    expect(how).toHaveTextContent('من باشر أو انتهت خدمته خلال الشهر');
    // The drawer is no column (q1196-4).
    expect(how).not.toHaveTextContent('هذا العمود');
  });

  it('an entered amount and the 0.00 of an allowance explain nothing', async () => {
    const api = setup();
    const [none, entered] = api.slips();
    none!.lines = none!.lines.filter(({ code }) => code !== 'HOUSING');
    entered!.lines.push({ ...LINE, code: 'BONUS', kind: 'EARNING', amount: 12_500 });
    const { user } = api.show();
    await table();
    for (const [slip, column] of [[none!, 'EARNING:HOUSING'], [entered!, 'EARNING:BONUS']] as const) {
      await user.click(cellOf(slip.employee_id, column).querySelector<HTMLElement>('button[data-amount]')!);
      const drawer = await screen.findByRole('dialog');
      expect(within(drawer).queryByRole('region', { name: 'طريقة الحساب' })).toBeNull();
      await user.keyboard('{Escape}');
      await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    }
  });

  it('a loan paid out stands with the loans, and the total that holds it says so', async () => {
    const api = setup();
    api.slips()[0]!.lines.push({ ...LINE, code: 'LOAN_PAYOUT', kind: 'EARNING', amount: 300_000 }, { ...LINE, code: 'LOAN_INSTALLMENT', kind: 'DEDUCTION', amount: 10_000 });
    api.show();
    await table();
    const columns = [...document.querySelectorAll('[data-column]')].map((head) => head.getAttribute('data-column'));
    expect(columns.indexOf('DEDUCTION:LOAN_INSTALLMENT') - columns.indexOf('EARNING:LOAN_PAYOUT')).toBe(1);
    expect(columns.indexOf('EARNING:LOAN_PAYOUT')).toBeGreaterThan(columns.indexOf('deductionTotal'));
    expect(document.querySelector('[data-column="additionTotal"]')).toHaveTextContent('مع صرف السلف');
  });

  it('the paid days are a number alone; the last row names the total and then how many people', async () => {
    const api = setup();
    api.show();
    await table();
    const slip = api.slips()[0]!;
    expect(cellOf(slip.employee_id, 'workDays')).toHaveTextContent(new RegExp(`^${slip.work_days!.days_paid}$`));
    expect(within(await table()).getAllByRole('row').at(-1)!).toHaveTextContent(/^الإجمالي \d+ موظف/);
  });
});

describe('the columns', () => {
  it('the monthly allowances and the totals say how they come about; an entered item has nothing to say', () => {
    const rules = { day_basis: 'DAYS_30', proration: 'CALENDAR_DAYS', joiner_difference: 'IN_PAY' } as const;
    expect(columnRule('EARNING:HOUSING', rules, 'amount')).toEqual(['allowance.full', 'part.calendar', 'allowance.unpaidDays']);
    expect(columnRule('EARNING:HOUSING', { ...rules, joiner_difference: 'OWN_LINES' }, 'amount')).toEqual(['allowance.full', 'allowance.ownColumn', 'leaver.calendar', 'allowance.unpaidDays']);
    // What a formula gives follows none of these sentences.
    expect(columnRule('EARNING:HOUSING', rules, 'formula')).toEqual(['allowance.formula']);
    expect(columnRule('additionTotal', rules)).toEqual(['total.additions', 'total.payouts']);
    expect(columnRule('employer', rules)).toEqual(['insurance.employer']);
    expect(columnRule('EARNING:BONUS', rules)).toEqual([]);
  });

  it('what stands in brackets has its own line; a column of entered amounts is marked', () => {
    const { container } = render(<CutName label="خصم جزاء (غياب) (2)" own="مخصص" />);
    const [name, more] = [...container.querySelectorAll('[data-cut-name]')];
    expect(name).toHaveTextContent(/^خصم جزاء$/);
    expect(more).toHaveTextContent(/^\(غياب\)$/);
    expect(container).toHaveTextContent('(2)');
    expect(container.querySelector('[data-own]')).toHaveTextContent('مخصص');
  });

  it('the word for entered amounts describes the head and is no part of its name', async () => {
    setup().show();
    await table();
    const head = await screen.findByRole('columnheader', { name: 'مكافأة' });
    expect(head).toHaveAccessibleDescription('مخصص');
    expect(screen.getByRole('columnheader', { name: 'بدل سكن' })).not.toHaveAccessibleDescription();
  });

  it('are found by name in the drawer, or by the name of their group, and the search chooses nothing', async () => {
    const { user } = ((api) => api.show())(setup());
    await table();
    const drawer = await customise(user);
    const pay = drawer.getByRole('searchbox', { name: /بيانات راتب الموظف$/ });
    await user.type(pay, 'سكن');
    expect(drawer.getByRole('checkbox', { name: 'بدل سكن' })).toBeInTheDocument();
    expect(drawer.queryByRole('checkbox', { name: 'الراتب الأساسي' })).toBeNull();
    await user.clear(pay);
    await user.type(pay, 'لا عمود كهذا');
    expect(drawer.getByText('لا يوجد عمود بهذا الاسم.')).toBeInTheDocument();
    expect(drawer.getByRole('button', { name: 'حفظ التغييرات' })).toBeDisabled();
  });

  it('the button says how many choices differ from the standard table', async () => {
    const { user } = ((api) => api.show())(setup());
    await table();
    expect(screen.getByRole('button', { name: 'تخصيص العرض' })).toBeInTheDocument();
    const drawer = await customise(user);
    await user.click(drawer.getByRole('checkbox', { name: 'بدل سكن' }));
    await user.click(drawer.getByRole('checkbox', { name: 'صفوف متقاربة' }));
    await saveView(user);
    expect(screen.getByRole('button', { name: 'تخصيص العرض تغييران' })).toHaveTextContent('(2)');
  });

  it('counts a taken away column as well as an added one', () => {
    expect(changedChoices(DEFAULT_VIEW)).toBe(0);
    expect(changedChoices({ ...DEFAULT_VIEW, extra: [...DEFAULT_VIEW.extra].reverse() })).toBe(0);
    expect(changedChoices({ ...DEFAULT_VIEW, extra: [...DEFAULT_VIEW.extra, 'diff'], hidden: ['EARNING:HOUSING'] })).toBe(2);
    expect(changedChoices({ ...DEFAULT_VIEW, extra: DEFAULT_VIEW.extra.slice(1) })).toBe(1);
    expect(changedChoices({ ...DEFAULT_VIEW, layout: 'compact' })).toBe(1);
  });
});

it('rows that are last keep their order behind the sorted ones', () => {
  const rows = [{ n: 1, v: 9 }, { n: 2, v: 1 }, { n: 3, v: 5 }, { n: 4, v: 7 }];
  const last = ({ n }: { n: number }) => n === 1 || n === 4;
  expect(sorted(rows, true, ({ v }) => v, 'ar', last).map(({ n }) => n)).toEqual([3, 2, 1, 4]);
  expect(sorted(rows, false, ({ v }) => v, 'ar', last).map(({ n }) => n)).toEqual([2, 3, 1, 4]);
});
