import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { addMockSettlement, createEosDb, createEosHandlers, recalculateMockSettlement } from '@/mocks/eosHandlers';
import { createLoansDb } from '@/mocks/loansHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { type MockDifference, differenceLine } from '@/mocks/settlementDifferencesMock';
import { renderScreen } from '@/test/fakeApi';
import { EosRoutePage } from '../EosRoutePage';
import { eosApi } from '../eosApi';
import { checkChoice, type SettlementDifferenceInput } from './differencesModel';

vi.setConfig({ testTimeout: 20_000 });
const P = PERMISSION;
const HR = [P.employeeRead, P.eosRead, P.eosManage];
const CHOOSE = '*/v1/eos/settlements/:id/attendance-differences/:difference';
const overtime = (patch: Partial<MockDifference> = {}) => differenceLine('2026-02-10', { cause: 'PUNCH', state: 'OVERTIME_OPEN', amount: null, priced: 9_000, overtime_waiting_minutes: 90, overtime_offered_minutes: 60, ...patch });

function world(lines: MockDifference[]) {
  const people = createPeopleDb({ count: 6 });
  const loans = createLoansDb({ people });
  loans.loans.length = 0;
  const db = createEosDb({ loans });
  const settlement = addMockSettlement(db, { employee_id: people.employees[0]!.id, termination_type: 'CONTRACT_END', last_working_day: '2026-03-31' });
  const before = settlement.net_amount;
  db.differences.set(settlement.id, lines);
  recalculateMockSettlement(db, settlement);
  const handlers = [...createPeopleHandlers(people), ...createEosHandlers(db)];
  const extra: RequestHandler[] = [];
  const server = createMockApiClient(handlers);
  const show = (permissions: readonly string[] = HR, locale: 'ar' | 'en' = 'en') => {
    window.history.replaceState(null, '', `/eos/settlements/${settlement.id}`);
    return renderScreen(<EosRoutePage />, { client: createMockApiClient([...extra, http.get('*/v1/leave/me', () => HttpResponse.json({ employee_id: people.employees[1]!.id, requestable_types: [] })), ...handlers]), permissions: grantedPermissions(permissions as string[]), locale });
  };
  return { db, settlement, before, extra, server, show, line: (at = 0) => db.differences.get(settlement.id)![at]! };
}
type User = ReturnType<typeof renderScreen>['user'];
const card = (name = 'Attendance differences') => screen.findByRole('region', { name });
const open = async (user: User, name: RegExp) => {
  await user.click(within(await card()).getByRole('button', { name }));
  return within(await screen.findByRole('dialog'));
};
const send = async (user: User) => {
  await user.click(screen.getByRole('button', { name: 'Send for approval' }));
  await user.click(await screen.findByRole('button', { name: 'Yes, send for approval' }));
};

beforeEach(() => window.history.replaceState(null, '', '/'));

describe('the changed attendance days of a leaver (T-0290)', () => {
  it('both directions are in the net and in the breakdown, each day with its cause', async () => {
    const w = world([differenceLine('2026-01-12', { amount: 12_300 }), differenceLine('2026-02-03', { amount: -4_500 })]);
    expect(w.settlement.net_amount).toBe(w.before + 7_800);
    w.show();
    const section = await card();
    expect(within(section).getAllByText('In the net')).toHaveLength(2);
    expect(section).toHaveTextContent(/In favour of the employee:? .*123\.00/);
    expect(section).toHaveTextContent(/Against the employee:? .*45\.00/);
    expect(section).not.toHaveTextContent('-45');
    expect(screen.getByText('Attendance differences in favour of the employee')).toHaveTextContent('123.00');
    expect(screen.getByText('Attendance differences against the employee')).toHaveTextContent('45.00');
  });

  it('left out with a reason: the net is without it, and it can be taken again', async () => {
    const w = world([differenceLine('2026-01-12', { amount: 12_300 })]);
    const { user } = w.show();
    const dialog = await open(user, /Change the choice/);
    expect(dialog.getByRole('radio', { name: 'It goes into the settlement' })).toBeChecked();
    await user.click(dialog.getByRole('radio', { name: 'It is left out, with a reason' }));
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(dialog.getByText('This field is required.')).toBeInTheDocument();
    await user.type(dialog.getByLabelText(/Reason/), 'Paid cash');
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(dialog.getByText('Write 10 to 300 characters.')).toBeInTheDocument();
    await user.type(dialog.getByLabelText(/Reason/), ' in March');
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('The choice was saved and the settlement calculated again.')).toBeInTheDocument();
    expect(within(await card()).getByText('Left out')).toBeInTheDocument();
    expect(within(await card()).getByText('Reason: Paid cash in March')).toBeInTheDocument();
    expect(w.settlement.net_amount).toBe(w.before);
    expect(screen.queryByText('Attendance differences in favour of the employee')).toBeNull();
    const again = await open(user, /Change the choice/);
    await user.click(again.getByRole('radio', { name: 'It goes into the settlement' }));
    await user.click(again.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(w.settlement.net_amount).toBe(w.before + 12_300));
    expect(w.line().choice).toMatchObject({ choice: 'TAKE', reason: null, accepted_minutes: null });
  });

  it('overtime nobody answered: the suggested minutes need no reason, others do', async () => {
    const w = world([overtime()]);
    const { user } = w.show();
    expect(await card()).toHaveTextContent('neither accepted nor refused');
    const dialog = await open(user, /^Choose/);
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(dialog.getByText('This field is required.')).toBeInTheDocument();
    await user.click(dialog.getByRole('radio', { name: 'It goes into the settlement' }));
    const minutes = dialog.getByLabelText(/Overtime minutes accepted/);
    expect(minutes).toHaveValue('60');
    expect(dialog.queryByLabelText(/Reason/)).toBeNull();
    await user.clear(minutes);
    await user.type(minutes, '91');
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(dialog.getByText('Write a whole number from 0 to 90.')).toBeInTheDocument();
    await user.clear(minutes);
    await user.type(minutes, '30');
    await user.type(dialog.getByLabelText(/Reason/), 'He left at seven');
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(await within(await card()).findByText('Overtime minutes accepted: 30.')).toBeInTheDocument();
    expect(w.line()).toMatchObject({ state: 'TAKEN', choice: { accepted_minutes: 30, reason: 'He left at seven' } });
  });

  it('what is sent follows the contract: a hidden field never goes along', () => {
    const key = { facts_key: 'k1' };
    const body = (line: MockDifference, choice: 'TAKE' | 'LEAVE_OUT', minutes: string, reason: string) => checkChoice(line, { choice, minutes, reason }).body;
    expect(body(overtime(), 'TAKE', '60', 'typed before')).toEqual({ choice: 'TAKE', accepted_minutes: 60, reason: null, ...key });
    expect(body(overtime(), 'TAKE', '0', 'None was asked for')).toEqual({ choice: 'TAKE', accepted_minutes: 0, reason: 'None was asked for', ...key });
    expect(body(overtime(), 'LEAVE_OUT', '60', 'Settled by hand')).toEqual({ choice: 'LEAVE_OUT', accepted_minutes: null, reason: 'Settled by hand', ...key });
    expect(body(differenceLine('2026-01-12'), 'TAKE', '0', '')).toEqual({ choice: 'TAKE', accepted_minutes: null, reason: null, ...key });
    for (const wrong of ['', '1.5', '-1', 'x']) expect(body(overtime(), 'TAKE', wrong, 'A long enough reason')).toBeNull();
  });

  it('without an amount a day can only be left out; not taken back or in review there is nothing to choose', async () => {
    const w = world([
      differenceLine('2026-01-12', { state: 'NOT_PRICED', amount: null }),
      differenceLine('2026-01-13', { state: 'NOT_TAKEN_BACK', amount: -3_000 }),
      differenceLine('2026-01-14', { state: 'IN_REVIEW', amount: 2_000 }),
    ]);
    expect(w.settlement.net_amount).toBe(w.before);
    const { user } = w.show();
    expect(within(await card()).getAllByRole('button')).toHaveLength(1);
    const dialog = await open(user, /^Choose/);
    expect(dialog.getAllByRole('radio')).toHaveLength(1);
    expect(dialog.getByRole('radio', { name: 'It is left out, with a reason' })).toBeChecked();
    expect(dialog.getByText(/If it has one, add it under/)).toBeInTheDocument();
  });

  it('the day changed meanwhile, or a run has it: nothing is stored and it says what to do', async () => {
    const w = world([differenceLine('2026-01-12')]);
    const { user } = w.show();
    const dialog = await open(user, /Change the choice/);
    w.line().facts_key = 'k2';
    await user.click(dialog.getByRole('radio', { name: 'It is left out, with a reason' }));
    await user.type(dialog.getByLabelText(/Reason/), 'Paid cash in March');
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(await dialog.findByText(/Your choice was not saved: this day changed meanwhile/)).toBeInTheDocument();
    expect(dialog.getByRole('button', { name: 'Save' })).toBeDisabled();
    expect(w.line().choice).toBeNull();
    await user.click(dialog.getByRole('button', { name: 'Cancel' }));
    const again = await open(user, /Change the choice/);
    w.db.differences.set(w.settlement.id, []);
    await user.click(again.getByRole('radio', { name: 'It is left out, with a reason' }));
    await user.type(again.getByLabelText(/Reason/), 'Paid cash in March');
    await user.click(again.getByRole('button', { name: 'Save' }));
    expect(await again.findByText(/this difference is no longer here/)).toBeInTheDocument();
  });

  it('a lost answer: the same is sent again, and a refusal of the second try does not hide that the first one is stored', async () => {
    const w = world([differenceLine('2026-01-12')]);
    const sent: SettlementDifferenceInput[] = [];
    w.extra.push(
      http.put(CHOOSE, async ({ request }) => {
        sent.push((await request.json()) as SettlementDifferenceInput);
        if (sent.length > 1) return HttpResponse.json({ error: { code: 'CONFLICT', message: 'x', details: [{ field: 'facts_key', code: 'DAY_CHANGED' }] } }, { status: 409 });
        await eosApi.chooseDifference(w.server, w.settlement.id, w.line().difference_id, sent[0]!);
        return HttpResponse.error();
      }),
    );
    const { user } = w.show();
    const dialog = await open(user, /Change the choice/);
    await user.click(dialog.getByRole('radio', { name: 'It is left out, with a reason' }));
    await user.type(dialog.getByLabelText(/Reason/), 'Paid cash in March');
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    await user.click(await dialog.findByRole('button', { name: 'Send again' }));
    expect(await screen.findByText('The choice was saved and the settlement calculated again.')).toBeInTheDocument();
    expect(sent[1]).toEqual(sent[0]);
    expect(within(await card()).getByText('Left out')).toBeInTheDocument();
  });

  it('a choice that is outdated stops sending and leads to the day; chosen again, it is sent', async () => {
    const w = world([differenceLine('2026-01-12', { state: 'CHANGED', choice: { choice: 'LEAVE_OUT', accepted_minutes: null, reason: 'Paid cash in March', chosen_at: '2026-03-31T08:00:00Z', chosen_by: null } })]);
    const { user } = w.show();
    expect(await card()).toHaveTextContent('Choose again before sending the settlement.');
    await send(user);
    expect(await screen.findByText(/The settlement was not sent: a day changed.*Choose again, then send it/)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Go to the attendance differences' }));
    expect(within(await card()).getByRole('heading')).toHaveFocus();
    const dialog = await open(user, /^Choose/);
    await user.click(dialog.getByRole('radio', { name: 'It goes into the settlement' }));
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('The choice was saved and the settlement calculated again.')).toBeInTheDocument();
    expect(screen.queryByText(/The settlement was not sent/)).toBeNull();
    await send(user);
    expect(await screen.findByText('The settlement was sent for approval.')).toBeInTheDocument();
    expect(within(await card()).queryByRole('button')).toBeNull();
  });

  it('more is deducted than at the last calculation: it is not sent', async () => {
    const w = world([differenceLine('2026-01-12', { amount: -2_000 })]);
    const { user } = w.show();
    await card();
    w.line().amount = -5_000;
    await send(user);
    expect(await screen.findByText(/more is now deducted for attendance differences than at the last calculation/)).toBeInTheDocument();
    expect(w.settlement.status).toBe('DRAFT');
  });

  it('payroll works on a run with these days: nothing was sent, and it says to wait', async () => {
    const w = world([differenceLine('2026-01-12')]);
    w.extra.push(http.post('*/v1/eos/settlements/:id/submit', () => HttpResponse.json({ error: { code: 'CONFLICT', message: 'x', details: [{ field: 'month', code: 'PAYROLL_BUSY' }] } }, { status: 409 })));
    const { user } = w.show();
    await card();
    await send(user);
    expect(await screen.findByText(/a payroll run or a leave of this employee is being processed/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Go to the attendance differences' })).toBeNull();
  });

  it('overtime paid by hand stands apart, also once the settlement is confirmed', async () => {
    const w = world([differenceLine('2026-01-12', { by_hand: 4_000 })]);
    w.settlement.status = 'CONFIRMED';
    w.show();
    const section = await card();
    expect(section).toHaveTextContent('That part is not in the settlement: HR settles it by hand.');
    expect(section).toHaveTextContent(/Overtime paid by hand, in favour of the employee:.*40\.00/);
    expect(within(section).queryByRole('button')).toBeNull();
  });

  it('minutes accepted before are not said once no overtime of the day waits, or it was left out (q1144-2)', async () => {
    const choice = { choice: 'TAKE' as const, accepted_minutes: 60, reason: null, chosen_at: '2026-03-31T08:00:00Z', chosen_by: null };
    world([differenceLine('2026-01-12', { choice }), overtime({ state: 'LEFT_OUT', choice: { ...choice, choice: 'LEAVE_OUT', accepted_minutes: null, reason: 'Paid cash in March' } })]).show();
    const section = await card();
    expect(section).not.toHaveTextContent('Overtime minutes accepted');
    expect(section).toHaveTextContent(/Overtime nobody accepted: 1.*30/);
  });

  it('the paper names what is or may be in his favour and is not in the net, and nothing that is against him (q1144-7)', async () => {
    world([
      differenceLine('2026-01-11', { amount: 7_700 }),
      differenceLine('2026-01-12', { amount: 12_300, state: 'LEFT_OUT' }),
      differenceLine('2026-01-13', { amount: -4_500, state: 'LEFT_OUT' }),
      differenceLine('2026-01-14', { amount: -3_000, by_hand: -500, state: 'NOT_TAKEN_BACK' }),
      differenceLine('2026-01-15', { amount: null, state: 'NOT_PRICED', cause: 'PAID_BEFORE' }),
      overtime(),
    ]).show();
    expect(within(await card()).getByText(/above what is right/)).not.toHaveTextContent('HR settles it by hand');
    // His amount may be in the net by an addition, or paid another way: the paper must not deny it (q1144-8).
    const block = screen.getByRole('region', { name: 'Days not counted as attendance differences' });
    expect(block).toHaveTextContent('may have been paid in another way or be among the additions above');
    expect(block).not.toHaveTextContent(/not in the net/);
    expect(within(block).getAllByRole('term')).toHaveLength(3);
    expect(block).toHaveTextContent('123.00');
    expect(block).toHaveTextContent('Counted in a run that was sent before the sheet was confirmed');
    expect(within(block).getAllByText('No amount calculated')).toHaveLength(2);
    for (const no of ['77.00', '45.00', '30.00']) expect(block).not.toHaveTextContent(no);
  });

  it('who only reads sees the days without a button, in Arabic too; a settlement without such days has no card', async () => {
    const w = world([differenceLine('2026-01-12'), overtime()]);
    const first = w.show([P.employeeRead, P.eosRead], 'ar');
    const section = await card('فروقات الحضور');
    expect(within(section).queryByRole('button')).toBeNull();
    expect(section).toHaveTextContent('عمل إضافي ينتظر جوابًا');
    expect(section.textContent).not.toMatch(/differences\.|\{\{/);
    first.unmount();
    world([]).show();
    await screen.findByRole('button', { name: 'Send for approval' });
    expect(screen.queryByRole('region', { name: 'Attendance differences' })).toBeNull();
  });
});
