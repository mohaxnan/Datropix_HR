import { screen, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { addMockSettlement, createEosDb, createEosHandlers, recalculateMockSettlement } from '@/mocks/eosHandlers';
import { createLoansDb } from '@/mocks/loansHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { salaryMonth } from '@/mocks/settlementSalaryMock';
import { giveMockSheet } from '@/mocks/settlementSheetMock';
import { renderScreen } from '@/test/fakeApi';
import { EosRoutePage } from '../EosRoutePage';
import { type SalaryMonth, checkDecision, decisionsFor, standOf } from './salaryModel';

vi.setConfig({ testTimeout: 20_000 });
const P = PERMISSION;
const HR = [P.employeeRead, P.eosRead, P.eosManage];
const DECIDE = '*/v1/eos/settlements/:id/salary-months/:month';
const REASON = 'Paid with the run of March';
const refusal = (status: number, field: string, code: string) => HttpResponse.json({ error: { code: 'CONFLICT', message: 'x', request_id: 'r', details: [{ field, code }] } }, { status });

function world(months: SalaryMonth[]) {
  const people = createPeopleDb({ count: 6 });
  const loans = createLoansDb({ people });
  loans.loans.length = 0;
  const db = createEosDb({ loans });
  const settlement = addMockSettlement(db, { employee_id: people.employees[0]!.id, termination_type: 'CONTRACT_END', last_working_day: '2026-03-20' });
  const before = settlement.net_amount;
  db.salary.set(settlement.id, months);
  recalculateMockSettlement(db, settlement);
  const extra: RequestHandler[] = [];
  const show = (permissions: readonly string[] = HR) => {
    window.history.replaceState(null, '', `/eos/settlements/${settlement.id}`);
    const me = http.get('*/v1/leave/me', () => HttpResponse.json({ employee_id: people.employees[1]!.id, requestable_types: [] }));
    return renderScreen(<EosRoutePage />, { client: createMockApiClient([...extra, me, ...createPeopleHandlers(people), ...createEosHandlers(db)]), permissions: grantedPermissions(permissions as string[]), locale: 'en' });
  };
  return { db, settlement, before, extra, show };
}
type User = ReturnType<typeof renderScreen>['user'];
const card = async () => within(await screen.findByRole('region', { name: 'Salary up to the last working day' }));
const open = async (user: User, name: RegExp) => {
  await user.click((await card()).getByRole('button', { name }));
  return within(await screen.findByRole('dialog'));
};
const send = async (user: User) => {
  await user.click(screen.getByRole('button', { name: 'Send for approval' }));
  await user.click(await screen.findByRole('button', { name: 'Yes, send for approval' }));
};

beforeEach(() => window.history.replaceState(null, '', '/'));

describe('the last salary in the settlement (T-0290 S-F1)', () => {
  it('a month is in the net with its days and lines, once on the card and once on the paper, under the names of then', async () => {
    const lines: SalaryMonth['lines'] = [
      ...salaryMonth('2026-03').lines,
      { code: 'FOOD', kind: 'EARNING', amount: 20_000, quantity: null, unit: null, rate_bp: null },
      { code: 'GOSI_EMPLOYER', kind: 'EMPLOYER', amount: 99_900, quantity: null, unit: null, rate_bp: null },
    ];
    const w = world([salaryMonth('2026-03', { lines, amount: 405_000, component_names: [{ code: 'FOOD', name_ar: 'بدل طعام', name_en: 'Food allowance' }] })]);
    expect(w.settlement.net_amount).toBe(w.before + 405_000);
    w.show();
    const section = await card();
    expect(section.getByText('In the net')).toBeInTheDocument();
    expect(section.getByText('Amount of the month:')).toHaveTextContent('4,050.00');
    expect(section.getByText(/Days paid: 20 of 30/)).toBeInTheDocument();
    expect(section.getByText('Attendance comes from the confirmed monthly sheet.')).toBeInTheDocument();
    const paper = within(screen.getByRole('article'));
    expect(paper.getByText(/^Food allowance:/)).toHaveTextContent('200.00');
    expect(paper.getByText(/^Absence.*:/)).toHaveTextContent('-150.00');
    expect(screen.queryByText(/999\.00/)).toBeNull();
    expect(paper.queryByText(/^Salary of March 2026$/)).toBeNull();
    expect(paper.getByText(/as all my dues for my time with the company/)).toBeInTheDocument();
    expect(paper.queryByText(/This does not cover/)).toBeNull();
  });

  it('deductions above the salary are taken, in words and with a minus', async () => {
    const w = world([salaryMonth('2026-03', { amount: -2_500 })]);
    expect(w.settlement.net_amount).toBe(w.before - 2_500);
    w.show();
    expect((await card()).getByText(/the employee owes the rest:/)).toHaveTextContent(/: 25\.00/);
    expect(within(screen.getByRole('article')).getByText('Deductions of the last salary above it')).toBeInTheDocument();
  });

  it('leaving a month out needs a reason, takes it out of the net, and the paper says that it is not here', async () => {
    const w = world([salaryMonth('2026-03')]);
    const { user } = w.show();
    const dialog = await open(user, /Change the choice/);
    await user.click(dialog.getByRole('radio', { name: 'Leave it out with a reason' }));
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(w.settlement.salary_to_pay).toBe(385_000);
    await user.type(dialog.getByRole('textbox'), 'short');
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(dialog.getByText('Write 10 to 300 characters.')).toBeInTheDocument();
    await user.clear(dialog.getByRole('textbox'));
    await user.type(dialog.getByRole('textbox'), REASON);
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('The choice was saved and the settlement calculated again.')).toBeInTheDocument();
    expect(w.settlement.net_amount).toBe(w.before);
    const section = await card();
    expect(section.getByText('Left out of the settlement')).toBeInTheDocument();
    expect(section.getByText(/It is paid only if a payroll run includes the employee/)).toBeInTheDocument();
    expect(section.getByText(`Reason: ${REASON}`)).toBeInTheDocument();
    const paper = within(screen.getByRole('article'));
    expect(paper.getByText('Salary of March 2026')).toBeInTheDocument();
    expect(paper.getByText(/received the dues listed in this settlement\. This does not cover .*: March 2026 \(left out of this settlement\)\.$/)).toBeInTheDocument();
    expect(paper.queryByText(/all my dues/)).toBeNull();
  });

  it('a skipped month is paid only when it is chosen, and stops nothing until then', async () => {
    const w = world([salaryMonth('2026-02', { state: 'SKIPPED' })]);
    expect(w.settlement.net_amount).toBe(w.before);
    expect(w.settlement.warnings).not.toContain('SALARY_NOT_CALCULATED');
    const { user } = w.show();
    const dialog = await open(user, /^Choose/);
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(dialog.getByRole('radio', { name: 'This settlement pays it' })).toHaveAttribute('aria-invalid', 'true');
    await user.click(dialog.getByRole('radio', { name: 'This settlement pays it' }));
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('The choice was saved and the settlement calculated again.')).toBeInTheDocument();
    expect(w.settlement.net_amount).toBe(w.before + 385_000);
  });

  it('a month of a sent run and days paid too long are only said: no amount, no button', async () => {
    const empty = { lines: [], amount: 0, paid_days: 0, month_days: 0, run_id: 'a7000000-0000-4000-8000-000000000003' };
    const w = world([salaryMonth('2026-02', { ...empty, state: 'RUN_NOT_LOCKED' }), salaryMonth('2026-03', { ...empty, state: 'PAID_TOO_LONG', from: '2026-03-21', to: '2026-03-31' })]);
    w.show([...HR, P.payrollRunRead]);
    const section = await card();
    expect(section.getByText(/the run pays it and this settlement does not/)).toBeInTheDocument();
    expect(section.getByText(/Nothing is taken back by itself/)).toBeInTheDocument();
    expect(section.queryByRole('button')).toBeNull();
    expect(section.queryByText(/Amount of the month/)).toBeNull();
    expect(section.getAllByRole('link', { name: /Open the run/ })).toHaveLength(2);
    const paper = within(screen.getByRole('article'));
    expect(paper.getByText('Salary of February 2026').parentElement).toHaveTextContent('Paid in the payroll run');
    expect(paper.queryByText('Salary of March 2026')).toBeNull();
    // Days paid too long are no month that is missing.
    expect(paper.getByText(/This does not cover .*: February 2026 \(paid in the payroll run\)\.$/)).toBeInTheDocument();
  });

  it('a sent run that goes past the last day is to be returned, not deducted; it also pays the month he leaves', async () => {
    const sent: Partial<SalaryMonth> = { state: 'SENT_RUN_TOO_LONG', lines: [], amount: 0, paid_days: 0, month_days: 0, run_id: 'a7000000-0000-4000-8000-000000000003' };
    world([salaryMonth('2026-03', { ...sent, from: '2026-03-21', to: '2026-03-31' }), salaryMonth('2026-04', { ...sent, to: '2026-04-30' })]).show();
    const section = await card();
    expect(section.getAllByText(/Nothing is paid yet.*return the run and calculate it again/)).toHaveLength(2);
    // The days up to the last one are in that run too, in the month he leaves only (q1138-10).
    expect(section.getAllByText(/^It also pays the days of this month up to the last working day, so this settlement does not pay them/)).toHaveLength(1);
    expect(section.queryByText(/add them as a deduction/)).toBeNull();
    expect(section.queryByRole('button')).toBeNull();
    expect(within(screen.getByRole('article')).getByText(/This does not cover .*: March 2026 \(paid in the payroll run\)\.$/)).toBeInTheDocument();
  });

  it('a month that cannot be calculated says why and how to repair it, and stops the sending', async () => {
    const w = world([salaryMonth('2026-03', { problem: 'NO_CONTRACT', lines: [], amount: 0 })]);
    // The sending asks for the contract of the wage first; this is about the month.
    const { user } = w.show();
    const section = await card();
    expect(section.getByText('Cannot be calculated')).toBeInTheDocument();
    expect(section.getByText(/^No contract covers this month/)).toBeInTheDocument();
    expect(section.getByRole('button', { name: /Leave it out/ })).toBeInTheDocument();
    await send(user);
    expect(await screen.findByText(/^The settlement was not sent: the salary of a month in it cannot be calculated\. Repair/)).toBeInTheDocument();
    expect(w.settlement.status).toBe('DRAFT');
  });

  it.each([
    ['salary_months', 'SALARY_CHANGED', /the salary up to the last working day changed since the last calculation/],
    ['salary_months', 'SALARY_NOT_CALCULATED', /Recalculate to see which month and why/],
    ['month', 'PAYROLL_BUSY', /a payroll run or a leave of this employee is being processed\. Wait a moment, then send it again/],
  ])('sending refused with %s %s says so', async (field, code, text) => {
    const w = world([salaryMonth('2026-03')]);
    w.extra.push(http.post('*/v1/eos/settlements/:id/submit', () => refusal(409, field, code)));
    const { user } = w.show();
    await card();
    await send(user);
    expect(await screen.findByText(text)).toBeInTheDocument();
  });

  it.each([
    ['seen_amount', 'AMOUNTS_CHANGED', /the amount of this month changed since the last calculation/],
    ['month', 'NOT_IN_SETTLEMENT', /no longer decides about this month/],
    ['month', 'PAYROLL_BUSY', /a payroll run of this employee is being processed/],
  ])('a decision refused with %s %s saves nothing and says what to do', async (field, code, text) => {
    const w = world([salaryMonth('2026-03')]);
    w.extra.push(http.put(DECIDE, () => refusal(409, field, code)));
    const { user } = w.show();
    const dialog = await open(user, /Change the choice/);
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(await dialog.findByText(text)).toBeInTheDocument();
    expect(dialog.getByRole('button', { name: 'Save' })).toBeDisabled();
  });

  it('its run closed without him: both ways out are said, and left out it says what still pays it (q1138-14)', async () => {
    const closed = salaryMonth('2026-02', { problem: 'RUN_CLOSED', counts: false, amount: 0, lines: [] });
    const first = world([closed]).show();
    expect((await card()).getByText(/^There are two ways out: HR returns or reopens that run.*add the salary by hand/)).toBeInTheDocument();
    const dialog = await open(first.user, /^Leave it out/);
    expect(dialog.getByText(/^This settlement does not calculate it, and its run was sent or locked without the employee/)).toBeInTheDocument();
    first.unmount();
    world([{ ...closed, decision: 'LEAVE_OUT', reason: REASON }]).show();
    expect((await card()).getByText(/^This settlement does not calculate it, and its run was sent or locked without the employee/)).toBeInTheDocument();
    expect((await card()).queryByText(/^There are two ways out/)).toBeNull();
  });

  it.each(['PENDING_APPROVAL', 'CONFIRMED'] as const)('a run that closed after it was sent is said while it is %s, and before it is paid (q1138-13, -15)', async (status) => {
    const w = world([salaryMonth('2026-02')]);
    Object.assign(w.settlement, { status, warnings: ['SALARY_RUN_CLOSED'] });
    const { user } = w.show();
    expect((await card()).getByText(/was sent or locked after this settlement was sent, so the month was not calculated again/)).toBeInTheDocument();
    if (status !== 'CONFIRMED') return;
    await user.click(await screen.findByRole('button', { name: 'Record payment' }));
    expect(within(await screen.findByRole('dialog')).getByText(/Before you pay, check whether the salary, leave or attendance of that month changed since/)).toBeInTheDocument();
  });

  it('what is paid by hand, kept back and exported to the bank is said beside the amount', async () => {
    const w = world([salaryMonth('2026-03', { outside_amount: 12_000, kept_back: 7_000, bank_file_exported: true, attendance: 'NOT_REVIEWED', attendance_to: null })]);
    w.show();
    const section = await card();
    expect(section.getByText(/^Overtime and additions paid by hand/)).toHaveTextContent(/120\.00.*no payroll run lists it any more/);
    expect(section.getByText(/^Penalties and custody charges/)).toHaveTextContent(/70\.00.*no later run takes them/);
    expect(section.getByText(/Make sure the bank did not pay the employee/)).toBeInTheDocument();
    expect(section.getByText(/^Nobody confirmed the attendance/)).toBeInTheDocument();
    expect(screen.queryByText(/SALARY_/)).toBeNull();
  });

  it('what he signs leaves out what is paid by hand, and every salary when no month is here', async () => {
    const first = world([salaryMonth('2026-03', { outside_amount: 12_000 })]).show();
    expect(await screen.findByText(/^I, .*, confirm that I received the dues listed in this settlement\. It does not cover overtime and additions .*: March 2026 \(120\.00 SAR\)\.$/)).toBeInTheDocument();
    first.unmount();
    world([]).show();
    expect(await screen.findByText(/This does not cover any salary, because no month of the salary is in this settlement\.$/)).toBeInTheDocument();
    expect(screen.queryByText(/as all my dues/)).toBeNull();
  });

  it('a month with nothing left of it stands on the paper with its lines', async () => {
    const all = { code: 'UNPAID_LEAVE', kind: 'DEDUCTION', amount: 400_000, quantity: 30, unit: 'DAYS', rate_bp: null } as const;
    world([salaryMonth('2026-03', { amount: 0, lines: [salaryMonth('2026-03').lines[0]!, all] })]).show();
    const row = (await within(await screen.findByRole('article')).findByText('Salary of March 2026')).parentElement!;
    expect(row).toHaveTextContent(/-4,000\.00.*0\.00$/);
    expect(screen.getByText(/as all my dues/)).toBeInTheDocument();
  });

  it('without a month it does not promise that the salary is paid; who only reads has no button', async () => {
    const none = world([]);
    const first = none.show();
    expect((await card()).getByText(/^No month of the salary is in this settlement: payroll runs paid/)).toBeInTheDocument();
    first.unmount();
    world([salaryMonth('2026-03')]).show([P.employeeRead, P.eosRead]);
    expect((await card()).queryByRole('button')).toBeNull();
  });

  it('an older settlement or another amount by now: what can be chosen and what is sent', () => {
    expect(decisionsFor(salaryMonth('2026-03'))).toEqual(['PAY', 'LEAVE_OUT']);
    expect(standOf(salaryMonth('2026-02', { state: 'SKIPPED', decision: 'PAY', problem: 'RUN_CLOSED', counts: false }))).toBe('STUCK');
    expect(checkDecision(salaryMonth('2026-03'), 'PAY', 'left from before').body).toEqual({ decision: 'PAY', reason: null, seen_amount: 385_000 });
  });

  it('overtime the settlement does not count: the paper never says "all my dues", and names it (T-0326)', async () => {
    const w = world([salaryMonth('2026-03', { attendance: 'LEFT_OUT', overtime_unpaid_minutes: 90 })]);
    const at = '2026-04-02T08:00:00Z';
    const left_out = { by: null, at, reason: 'Agreed', days: 2, absent_days: 0, late_minutes: 0, early_leave_minutes: 0, short_minutes: 0, overtime_approved_minutes: 60, overtime_waiting_minutes: 30 };
    const request = { id: 'd7000000-0000-4000-8000-0000000000c1', state: 'DISMISSED', asked_at: at, asked_by: null, by_system: true, decided_at: at, decided_by: null, handed_to: null, reason: 'Agreed', day_count: 2, last_day: '2026-03-20', left_out } as const;
    giveMockSheet(w.db, w.settlement, { requests: [request] });
    const first = w.show();
    expect(await screen.findByText(/received the dues listed in this settlement\. It does not cover overtime recorded for me that this settlement does not count: 1 hour 30 minutes\.$/)).toBeInTheDocument();
    expect(screen.queryByText(/all my dues/)).toBeNull();
    expect((await card()).getByText(/^This settlement goes on without the attendance of these days/)).toBeInTheDocument();
    expect((await card()).getByText('Overtime of this month that this settlement does not count: 1 hour 30 minutes.')).toBeInTheDocument();
    first.unmount();
    // Beside an addition it says only that it is listed, not that it pays this overtime.
    const entry = { id: 'd7000000-0000-4000-8000-0000000000c2', kind: 'ADDITION', code: 'BONUS', name_ar: 'مكافأة', name_en: 'Bonus', amount: 50_000, note: null, created_at: at, created_by: null, file_count: 0, unusable_file_count: 0, version: 1 } as const;
    w.settlement.entries = [entry];
    w.show();
    expect(await screen.findByText(/this settlement does not count: 1 hour 30 minutes\. Additions are listed separately in this settlement\.$/)).toBeInTheDocument();
  });
});
