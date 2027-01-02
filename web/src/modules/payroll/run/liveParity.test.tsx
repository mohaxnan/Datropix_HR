import { todayCivilDate } from '@datropix/date-utils';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { MOCK_COLLEAGUE, createApprovalsDb, createApprovalsHandlers } from '@/mocks/approvalsHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { type PayrollDb, calculate, createPayrollDb, createPayrollHandlers, linkPayrollApprovals, sendRun } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { monthOf } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { PayrollRunPage } from '../PayrollRunPage';
import { formatSar } from '../payrollModel';
import type { PayrollRun, Payslip } from '../payrollTypes';
import { DEFAULT_VIEW, saveView } from '../tableView';
import { CutName } from './ColumnHead';
import { columnRule } from './columnRules';
import { rowNote } from './runPageTestKit';

// What was seen on the live reference and our page did not have (T-0278 S9).
vi.setConfig({ testTimeout: 40_000 });

vi.mock('@/modules/auth/session', async (original) => ({
  ...(await original<typeof import('@/modules/auth/session')>()),
  useOptionalSession: () => ({ state: { status: 'signed-in', session: { membership_id: 'member-1', memberships: [] } } }),
}));

const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts]);
const TABLE = { name: /^(رواتب الموظفين في هذا المسير|Employee pay in this run)/ };

beforeEach(() => {
  window.localStorage.clear();
  vi.spyOn(window, 'matchMedia').mockImplementation(
    (query) => ({ matches: true, media: query, addEventListener: () => {}, removeEventListener: () => {} }) as unknown as MediaQueryList,
  );
});
afterEach(() => vi.restoreAllMocks());

function setup(change: (slip: Payslip, run: PayrollRun, db: PayrollDb) => void = () => {}, reason?: 'NO_CONTRACT') {
  const people = createPeopleDb({ count: 5 });
  const db = createPayrollDb({ people });
  const run = db.runs.find((one) => one.month === monthOf(todayCivilDate()))!;
  db.entryNames.push({ code: 'NAME_A', kind: 'ADDITION', name_ar: 'بدل العمل في المواقع البعيدة عن المدينة', name_en: null, listed: false });
  calculate(db, run);
  const slip = db.payslips.get(run.id)![0]!;
  change(slip, run, db);
  const exclusions = http.get('*/v1/payroll/runs/:id/exclusions', () =>
    HttpResponse.json({
      run_id: run.id, month: run.month, status: run.status, total: 1,
      groups: [{ reason, count: 1, people: [{ employee: { employee_id: slip.employee_id, employee_code: slip.employee_code }, hold_id: null, net_amount: 0, held_amount: null, given_back: false }] }],
    }),
  );
  const client = createMockApiClient([...(reason ? [exclusions] : []), ...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  return { run, slip, show: (locale: 'ar' | 'en' = 'ar') => renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions: HR, locale }) };
}
const table = async () => within(await screen.findByRole('table', TABLE));
const rowOf = (slip: Payslip) => document.querySelector<HTMLElement>(`[data-employee="${slip.employee_id}"]`)!;
const cellOf = (slip: Payslip, column: string) => {
  const heads = [...document.querySelectorAll('[data-column]')].map((head) => head.getAttribute('data-column'));
  return rowOf(slip).children[heads.indexOf(column) + 1]!;
};
/** The employment as the server sends it, ending on this day of the month. */
const endOn = (slip: Payslip, run: PayrollRun, last: string) => {
  slip.facts.employment = { first_day: run.period_start, last_day: last, monthly_wage: slip.gross_amount };
};

describe('the sign in the head of a column', () => {
  it('says how the column is worked out, by pointer and keyboard, and is no part of its name', async () => {
    const { user } = setup().show();
    const page = await table();
    const net = page.getByRole('columnheader', { name: 'الراتب الصافي' });
    const sign = within(net).getByRole('button', { name: 'كيف يُحسب عمود الراتب الصافي' });
    fireEvent.focus(sign);
    expect(await screen.findByRole('tooltip')).toHaveTextContent('ناقص كل الخصومات');
    fireEvent.blur(sign);
    await waitFor(() => expect(screen.queryByRole('tooltip')).toBeNull());
    await user.click(within(document.querySelector<HTMLElement>('[data-column="workDays"]')!).getByRole('button', { name: /^كيف يُحسب/ }));
    expect(await screen.findByRole('tooltip')).toHaveTextContent('الأيام المخصومة يدويًا');
    // Pressing it sorts nothing.
    expect(document.querySelector('[data-column="workDays"]')).not.toHaveAttribute('aria-sort');
    // An item that is entered by hand has nothing to explain.
    expect(document.querySelector('[data-column="EARNING:BONUS"] [data-column-info]')).toBeNull();
  });

  it('follows the rule the run is calculated with, and claims nothing the server does not say', () => {
    const rules = { day_basis: 'DAYS_30', proration: 'CALENDAR_DAYS', joiner_difference: 'IN_PAY' } as const;
    const basic = (day_rules: PayrollRun['day_rules']) => columnRule('EARNING:BASIC', day_rules);
    expect(basic(rules)).toContain('part.calendar');
    expect(basic({ ...rules, proration: 'DAY_BASIS' })).toContain('part.thirty');
    expect(basic({ ...rules, proration: 'DAY_BASIS', day_basis: 'CALENDAR_DAYS' })).toContain('part.calendar');
    expect(basic({ ...rules, proration: 'DAYS_BEFORE_JOINING' })).toContain('part.beforeJoining');
    expect(basic({ ...rules, joiner_difference: 'OWN_LINES' })).toEqual(expect.arrayContaining(['basic.ownColumn', 'leaver.calendar']));
    // The cell of a joiner holds the whole amount then: what he is paid is not its rule.
    expect(basic({ ...rules, joiner_difference: 'OWN_LINES' })).not.toContain('part.calendar');
    expect(basic({ ...rules, joiner_difference: 'OWN_LINES', proration: 'DAYS_BEFORE_JOINING' })).toContain('leaver.thirty');
    expect(basic(rules)).not.toContain('basic.ownColumn');
    expect(basic(undefined)).toEqual(['basic.full', 'basic.unpaidDays']);
    // By parts (T-0287): what the count says, never the days of the calendar where it is another one.
    const parts = (days: number | null, day_basis: NonNullable<PayrollRun['day_rules']>['day_basis'] = 'DAYS_30'): NonNullable<PayrollRun['day_rules']> =>
      ({ ...rules, day_basis, proration: 'BY_PARTS', worked_days: { by: days ? 'FIXED' : 'CALENDAR', days } });
    const said = (of: ReturnType<typeof parts>, own = false) => columnRule('EARNING:BASIC', own ? { ...of, joiner_difference: 'OWN_LINES' } : of, undefined, () => false).slice(1, -1);
    expect(said(parts(null))).toEqual(['part.thirty', 'part.notLess']);
    expect(said(parts(26))).toEqual(['part.thirty', 'part.atMost26', 'part.notLess']);
    expect(said(parts(30))).toEqual(['part.daysOf30', 'part.notLess']);
    expect(said(parts(30, 'CALENDAR_DAYS'))).toEqual(['part.daysOf30InMonth', 'part.notLess']);
    expect(said(parts(24, 'CALENDAR_DAYS'))).toEqual(['part.calendar']);
    expect(said(parts(24), true)).toEqual(['leaver.thirty', 'leaver.atMost24', 'part.notLess']);
    expect(said(parts(30, 'CALENDAR_DAYS'), true)).toEqual(['leaver.calendar']);
    expect(columnRule('EARNING:JOINER_DIFFERENCE_BASIC', parts(26))).toEqual(['joiner.basic', 'difference.lessPaid', 'part.thirty', 'part.atMost26', 'part.notLess']);
    // A rule without a sentence is not told as another one.
    expect(said(parts(null, 'DAYS_24'))).toEqual([]);

    expect(columnRule('EARNING:JOINER_DIFFERENCE_BASIC', rules)).toEqual(['joiner.basic', 'difference.calendar']);
    expect(columnRule('EARNING:JOINER_DIFFERENCE_ALLOWANCE', { ...rules, proration: 'DAYS_BEFORE_JOINING' })).toEqual(['joiner.allowances', 'difference.beforeJoining']);
    expect(columnRule('EARNING:HOUSING', rules)).toEqual([]);
    // The days of annual leave, apart or not (T-0280 S7).
    const apart = { ...rules, paid_leave_difference: 'OWN_LINES' } as const;
    expect(basic(rules)).not.toContain('basic.leaveColumn');
    expect(basic(apart)).toEqual(['basic.full', 'part.calendar', 'basic.leaveColumn', 'basic.unpaidDays']);
    expect(columnRule('EARNING:HOUSING', apart, 'amount')).toContain('allowance.leaveColumn');
    expect(columnRule('EARNING:HOUSING', apart, 'formula')).toEqual(['allowance.formula']);
    // Nobody in the run has such a line: no column is pointed to. The short table has those days in the basic pay itself.
    const nobody = () => false;
    expect(columnRule('EARNING:HOUSING', apart, 'amount', nobody)).not.toContain('allowance.leaveColumn');
    expect(columnRule('EARNING:BASIC', { ...apart, joiner_difference: 'OWN_LINES' }, undefined, nobody).join()).not.toMatch(/Column/);
    expect(columnRule('basic', { ...apart, joiner_difference: 'OWN_LINES' }).join()).not.toMatch(/Column/);
    expect(columnRule('EARNING:PAID_LEAVE_BASIC', apart)).toEqual(['leave.basic', 'leave.thirty', 'leave.whole']);
    // A day taken off is never divided by less than 30 (T-0286).
    expect(columnRule('EARNING:PAID_LEAVE_BASIC', { ...apart, day_basis: 'DAYS_24' })).toEqual(['leave.basic', 'leave.thirty', 'leave.whole']);
    expect(columnRule('EARNING:PAID_LEAVE_ALLOWANCE', { ...apart, day_basis: 'CALENDAR_DAYS' })).toEqual(['leave.allowances', 'leave.calendar', 'leave.whole']);
  });
});

describe('a long name in a head', () => {
  it('is whole for a screen reader, and shown whole at the focus when it is cut', async () => {
    setup().show();
    await table();
    const long = 'بدل العمل في المواقع البعيدة عن المدينة';
    const sort = await screen.findByRole('button', { name: long });
    fireEvent.focus(sort);
    // Nothing is cut: nothing to add.
    expect(screen.queryByRole('tooltip')).toBeNull();
    fireEvent.blur(sort);
    vi.spyOn(sort.querySelector('[data-cut-name]')!, 'scrollWidth', 'get').mockReturnValue(300);
    fireEvent.focus(sort);
    expect(await screen.findByRole('tooltip')).toHaveTextContent(long);
  });

  it('never loses the number that tells two items of one name apart', () => {
    const { container } = render(<CutName label="حافز المبيعات (2)" />);
    expect(container.querySelector('[data-cut-name]')).toHaveTextContent(/^حافز المبيعات$/);
    expect(container).toHaveTextContent('حافز المبيعات (2)');
  });
});

describe('somebody whose service ended', () => {
  it('keeps his amounts while the run pays him, with the chip and his last day', async () => {
    const { slip, show } = setup((one, run) => endOn(one, run, run.period_start));
    const { user } = show();
    await table();
    const row = rowOf(slip);
    expect(within(row).getByText(slip.facts.employment!.last_day < todayCivilDate() ? 'تم إنهاء خدمته' : 'ستنتهي خدمته')).toBeInTheDocument();
    expect(cellOf(slip, 'net')).toHaveTextContent(formatSar(slip.net_amount));
    expect(cellOf(slip, 'EARNING:BASIC')).not.toHaveTextContent('—');
    expect(await rowNote(user, row)).toHaveTextContent('آخر يوم في خدمته');
    expect(screen.getAllByText(/^(تم إنهاء خدمته|ستنتهي خدمته)$/)).toHaveLength(1);
  });

  it('has dashes when the run does not pay him and nothing was calculated', async () => {
    const { slip, show } = setup((one, run) => {
      endOn(one, run, run.period_start);
      Object.assign(one, { lines: [], gross_amount: 0, deduction_amount: 0, net_amount: 0, employer_contribution: 0 });
    }, 'NO_CONTRACT');
    show();
    await table();
    expect(cellOf(slip, 'net')).toHaveTextContent(/^مستبعد$/);
    expect(rowOf(slip)).not.toHaveTextContent('0.00');
    expect(cellOf(slip, 'EARNING:BASIC')).toHaveTextContent(/^—$/);
  });

  it('an entry made after the calculation is not hidden by the dash: at its item, or in the total when that has no column', async () => {
    const empty = (one: Payslip, run: PayrollRun, db: PayrollDb) => {
      endOn(one, run, run.period_start);
      Object.assign(one, { lines: [], gross_amount: 0, deduction_amount: 0, net_amount: 0, employer_contribution: 0 });
      db.entries.push({ id: 'later', run_id: run.id, employee_id: one.employee_id, kind: 'ADDITION', code: 'BONUS', amount: 12_300, overtime_minutes: null, note: null, file_count: 0, created_at: new Date(Date.parse(run.calculated_at!) + 60_000).toISOString() });
    };
    const first = setup(empty, 'NO_CONTRACT');
    const { unmount } = first.show();
    await table();
    await waitFor(() => expect(cellOf(first.slip, 'EARNING:BONUS')).toHaveTextContent(/^—.*123\.00/));
    expect(cellOf(first.slip, 'additionTotal')).toHaveTextContent(/^—$/);
    unmount();

    saveView('member-1', { ...DEFAULT_VIEW, hidden: ['EARNING:BONUS'] });
    const second = setup(empty, 'NO_CONTRACT');
    const hidden = second.show();
    await table();
    await waitFor(() => expect(cellOf(second.slip, 'additionTotal')).toHaveTextContent(/^—.*123\.00/));
    hidden.unmount();

    saveView('member-1', { ...DEFAULT_VIEW, layout: 'compact' });
    const third = setup(empty, 'NO_CONTRACT');
    third.show();
    await table();
    await waitFor(() => expect(rowOf(third.slip)).toHaveTextContent('123.00'));
    expect(rowOf(third.slip)).not.toHaveTextContent(/(^|[^\d.])0\.00/);
  });

  it('somebody left out has dashes too when he did not leave, or when something was calculated for him', async () => {
    const empty = { lines: [], gross_amount: 0, deduction_amount: 0, net_amount: 0, employer_contribution: 0 };
    const stays = setup((one) => void Object.assign(one, empty), 'NO_CONTRACT');
    const { unmount } = stays.show();
    await table();
    await waitFor(() => expect(cellOf(stays.slip, 'net')).toHaveTextContent(/^مستبعد$/));
    unmount();
    const owes = setup((one, run) => {
      endOn(one, run, run.period_start);
      one.deduction_amount = one.gross_amount;
      one.net_amount = 0;
    }, 'NO_CONTRACT');
    owes.show();
    await table();
    await waitFor(() => expect(cellOf(owes.slip, 'EARNING:BASIC')).toHaveTextContent(/^—$/));
  });
});

describe('the chip of the approval', () => {
  it('counts who approved, shows their initials, and opens the steps', async () => {
    const people = createPeopleDb({ count: 4 });
    const payroll = createPayrollDb({ people });
    const approvals = createApprovalsDb({ withRequests: false });
    linkPayrollApprovals(payroll, approvals);
    const client = createMockApiClient([...createPeopleHandlers(people), ...createPayrollHandlers(payroll), ...createApprovalsHandlers(approvals)]);
    const run = payroll.runs.find((candidate) => candidate.status === 'DRAFT')!;
    calculate(payroll, run);
    const before = renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions: HR });
    await table();
    expect(screen.queryByRole('button', { name: /^اعتمده/ })).toBeNull();
    before.unmount();

    sendRun(payroll, run);
    const waiting = renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions: HR });
    await waiting.user.click(await screen.findByRole('button', { name: 'اعتمده 0 من 1' }));
    expect(within(await screen.findByRole('dialog', { name: 'اعتمده 0 من 1' })).getByText('بانتظاره')).toBeInTheDocument();
    expect(document.querySelectorAll('[data-approver]')).toHaveLength(0);
    waiting.unmount();

    const request = approvals.requests.at(-1)!;
    approvals.me = MOCK_COLLEAGUE;
    await client.POST('/v1/approvals/requests/{request_id}/decision', { params: { path: { request_id: request.id } }, body: { decision: 'APPROVE', comment: null, activation: request.activation } });
    renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions: HR });
    expect(await screen.findByRole('button', { name: 'اعتمده 1 من 1' })).toBeInTheDocument();
    expect(document.querySelectorAll('[data-approver]')).toHaveLength(1);
  });
});
