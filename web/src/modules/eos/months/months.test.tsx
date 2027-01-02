import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { type MockMonths, owedMonth } from '@/mocks/earlierMonthsMock';
import { addMockSettlement, createEosDb, createEosHandlers } from '@/mocks/eosHandlers';
import { createLoansDb } from '@/mocks/loansHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { refusalOf } from '@/modules/approvals/standIn';
import { renderScreen } from '@/test/fakeApi';
import { EosRoutePage } from '../EosRoutePage';
import { eosApi } from '../eosApi';
import { standsNow } from './monthsModel';

vi.setConfig({ testTimeout: 20_000 });
const P = PERMISSION;
const HR = [P.employeeRead, P.eosRead, P.eosManage];
const MONTH = '*/v1/eos/settlements/:id/earlier-months/:month';

function world(owed: MockMonths['owed']) {
  const people = createPeopleDb({ count: 6 });
  const loans = createLoansDb({ people });
  loans.loans.length = 0;
  const db = createEosDb({ loans });
  const settlement = addMockSettlement(db, { employee_id: people.employees[0]!.id, termination_type: 'CONTRACT_END', last_working_day: '2026-03-31' });
  db.months.set(settlement.id, { owed, answered: [] });
  const handlers = [...createPeopleHandlers(people), ...createEosHandlers(db)];
  const extra: RequestHandler[] = [];
  const server = createMockApiClient(handlers);
  const addition = async (amount: number) => {
    const names = await eosApi.items(server, settlement.id, 'ADDITION');
    await eosApi.addEntry(server, settlement.id, { kind: 'ADDITION', code: names.data!.items[0]!.code, amount, note: null, idempotency_key: crypto.randomUUID() });
    return db.byHand.get(settlement.id)!.entries.at(-1)!;
  };
  const show = (permissions: readonly string[] = HR, locale: 'ar' | 'en' = 'en') => {
    window.history.replaceState(null, '', `/eos/settlements/${settlement.id}`);
    return renderScreen(<EosRoutePage />, { client: createMockApiClient([...extra, http.get('*/v1/leave/me', () => HttpResponse.json({ employee_id: people.employees[1]!.id, requestable_types: [] })), ...handlers]), permissions: grantedPermissions(permissions as string[]), locale });
  };
  return { db, settlement, extra, server, addition, show, months: () => db.months.get(settlement.id)! };
}
type User = ReturnType<typeof renderScreen>['user'];
const card = () => screen.findByRole('region', { name: 'Earlier months' });
const open = async (user: User, name: string) => {
  await user.click(within(await card()).getByRole('button', { name }));
  return within(await screen.findByRole('dialog'));
};

beforeEach(() => window.history.replaceState(null, '', '/'));

describe('the months a leaver is still owed from before (T-0280 S7)', () => {
  it('an undecided month stops sending; answered as paid outside, it is sent', async () => {
    const w = world([owedMonth('2026-01'), owedMonth('2026-02', { state: 'DECIDED_NOT_PAID', amount: 500_000, run_id: 'a7000000-0000-4000-8000-000000000002' })]);
    const { user } = w.show([...HR, P.payrollRunRead]);
    expect(await card()).toHaveTextContent('nobody decided about it');
    expect(within(await card()).getByRole('link', { name: 'Open the run February 2026' })).toHaveAttribute('href', '/payroll/runs/a7000000-0000-4000-8000-000000000002');
    const send = async () => {
      await user.click(screen.getByRole('button', { name: 'Send for approval' }));
      await user.click(await screen.findByRole('button', { name: 'Yes, send for approval' }));
    };
    await send();
    expect(await screen.findByText(/The settlement was not sent: an earlier month/)).toBeInTheDocument();
    const dialog = await open(user, 'Say how it was settled January 2026');
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(dialog.getAllByText('This field is required.')).toHaveLength(2);
    await user.selectOptions(dialog.getByLabelText(/Answer/), 'PAID_OUTSIDE');
    await user.type(dialog.getByLabelText(/Reason/), 'By bank');
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(dialog.getByText('Write 10 to 300 characters.')).toBeInTheDocument();
    await user.type(dialog.getByLabelText(/Reason/), ' transfer in February');
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('The answer was saved.')).toBeInTheDocument();
    expect(within(await card()).getByText('Reason: By bank transfer in February')).toBeInTheDocument();
    await send();
    expect(await screen.findByText('The settlement was sent for approval.')).toBeInTheDocument();
    // Sent: the addition way is closed, paid outside is still possible.
    const late = await open(user, 'Say how it was settled February 2026');
    expect(late.queryByRole('option', { name: 'To be paid by an addition of this settlement' })).toBeNull();
  });

  it('an addition pays it: it comes first, a lower one is said, and deleting it opens the month again', async () => {
    const w = world([owedMonth('2026-02', { state: 'DECIDED_NOT_PAID', amount: 500_000 })]);
    const first = w.show();
    let dialog = await open(first.user, 'Say how it was settled February 2026');
    await first.user.selectOptions(dialog.getByLabelText(/Answer/), 'IN_SETTLEMENT');
    expect(dialog.getByText(/This settlement has no addition/)).toBeInTheDocument();
    first.unmount();
    const entry = await w.addition(450_000);
    const { user } = w.show();
    dialog = await open(user, 'Say how it was settled February 2026');
    await user.selectOptions(dialog.getByLabelText(/Answer/), 'IN_SETTLEMENT');
    await user.selectOptions(dialog.getByLabelText(/Which addition pays it/), entry.id);
    await user.type(dialog.getByLabelText(/Reason/), 'Paid with what he is owed');
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('The answer was saved.')).toBeInTheDocument();
    expect(await card()).toHaveTextContent('The addition is below what was decided for the months it covers');
    await user.click(screen.getByRole('button', { name: new RegExp(`^Delete ${entry.name_en}`) }));
    const sure = await screen.findByRole('dialog');
    expect(sure).toHaveTextContent('These months are then unpaid again: February 2026.');
    await user.click(within(sure).getByRole('button', { name: 'Yes, delete' }));
    await waitFor(() => expect(w.months().owed).toHaveLength(1));
    expect(within(await card()).getByRole('button', { name: 'Say how it was settled February 2026' })).toBeInTheDocument();
  });

  it('an addition paid by hand outside is never said to be paid by the settlement, and one of a request is not offered', async () => {
    const w = world([owedMonth('2026-02', { state: 'DECIDED_NOT_PAID', amount: 500_000 })]);
    const trip = await w.addition(70_000);
    const entry = await w.addition(500_000);
    // The settlement has its own copies of what was added.
    const both = (id: string) => [w.db.byHand.get(w.settlement.id)!.entries, w.settlement.entries!].map((list) => list.find((one) => one.id === id)!);
    for (const one of both(trip.id)) Object.assign(one, { request: { kind: 'BUSINESS_TRIP', request_id: 'a9000000-0000-4000-8000-000000000001', first_day: '2026-03-01', last_day: '2026-03-02' } });
    for (const one of both(entry.id)) one.payment_way = 'OUTSIDE_RUN';
    const first = w.show();
    const dialog = await open(first.user, 'Say how it was settled February 2026');
    await first.user.selectOptions(dialog.getByLabelText(/Answer/), 'IN_SETTLEMENT');
    expect(within(dialog.getByLabelText(/Which addition pays it/)).getAllByRole('option')).toHaveLength(2);
    await first.user.selectOptions(dialog.getByLabelText(/Which addition pays it/), entry.id);
    expect(dialog.getByText(/^HR pays it by hand outside this settlement/)).toBeInTheDocument();
    await first.user.type(dialog.getByLabelText(/Reason/), 'Handed over by HR');
    await first.user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('The answer was saved.')).toBeInTheDocument();
    expect(await card()).toHaveTextContent('HR pays it by hand outside this settlement');
    first.unmount();
    Object.assign(w.settlement, { status: 'CONFIRMED', payment: { id: 'b3000000-0000-4000-8000-000000000001', amount: w.settlement.net_amount, paid_on: '2026-04-05', method: 'CASH', reference: null, method_reason: null, payee_note: null, recorded_by_membership_id: null, recorded_by: null, recorded_at: '2026-04-05T08:00:00Z' } });
    w.show();
    expect(await card()).toHaveTextContent('HR pays it by hand outside this settlement');
    expect(await card()).not.toHaveTextContent('Paid by an addition of this settlement');
  });

  it('a lost answer: the same is sent again and stored once; changed by somebody else, it says so', async () => {
    const w = world([owedMonth('2026-01')]);
    let lost = true;
    w.extra.push(
      http.put(MONTH, async ({ request }) => {
        if (!lost) return HttpResponse.json({ error: { code: 'CONFLICT', message: 'x', details: [{ field: 'check', code: 'CHANGED' }] } }, { status: 409 });
        lost = false;
        await eosApi.answerMonth(w.server, w.settlement.id, '2026-01', (await request.json()) as Parameters<typeof eosApi.answerMonth>[3]);
        return HttpResponse.error();
      }),
    );
    const { user } = w.show();
    const dialog = await open(user, 'Say how it was settled January 2026');
    await user.selectOptions(dialog.getByLabelText(/Answer/), 'PAID_OUTSIDE');
    await user.type(dialog.getByLabelText(/Reason/), 'By bank transfer');
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    await user.click(await dialog.findByRole('button', { name: 'Send again' }));
    expect(await screen.findByText('The answer was saved.')).toBeInTheDocument();
    const again = await open(user, 'Change the answer January 2026');
    await user.type(again.getByLabelText(/Reason/), ', on the 3rd');
    await user.click(again.getByRole('button', { name: 'Save' }));
    expect(await again.findByText(/somebody else changed the decision about this month/)).toBeInTheDocument();
  });

  it('somebody else answered meanwhile: his answer stays and is shown, nothing is sent over it (q1121-2)', async () => {
    const w = world([owedMonth('2026-01')]);
    const { user } = w.show();
    const dialog = await open(user, 'Say how it was settled January 2026');
    await eosApi.answerMonth(w.server, w.settlement.id, '2026-01', { answer: 'PAID_OUTSIDE', entry_id: null, reason: 'Cash on the 5th of February', replaces: null });
    w.months().answered[0]!.answered_by = { id: 'other', employee_code: 'E-9', full_name_ar: 'سارة', full_name_en: 'Sara' };
    await user.selectOptions(dialog.getByLabelText(/Answer/), 'PAID_OUTSIDE');
    await user.type(dialog.getByLabelText(/Reason/), 'By bank transfer');
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(await dialog.findByText(/somebody else answered this month meanwhile/)).toBeInTheDocument();
    expect(dialog.getByText('Reason: Cash on the 5th of February')).toBeInTheDocument();
    expect(dialog.getByText(/Sara/)).toBeInTheDocument();
    expect(dialog.getByRole('button', { name: 'Save' })).toBeDisabled();
    expect(w.months().answered).toMatchObject([{ reason: 'Cash on the 5th of February' }]);
  });

  it('the decision of a run is replaced by its id, and every other change meanwhile is told apart (q1121-9)', async () => {
    const decided = owedMonth('2026-01', { state: 'DECIDED_NOT_PAID', amount: 500_000, decision_id: 'd1' });
    const now = (owed: MockMonths['owed']) => ({ owed_months: owed, answered_months: [] }) as unknown as Parameters<typeof standsNow>[0];
    expect(standsNow(now([decided]), '2026-01', null)).toEqual({ kind: 'RUN_PAYS', amount: 500_000 });
    expect(standsNow(now([owedMonth('2026-01')]), '2026-01', 'd1')).toEqual({ kind: 'TAKEN_BACK' });
    expect(standsNow(now([]), '2026-01', 'd1')).toEqual({ kind: 'NOT_OPEN' });
    expect(standsNow(now([decided]), '2026-01', 'd1')).toEqual({ kind: 'UNREAD' });
    const w = world([owedMonth('2026-01')]);
    const { user } = w.show();
    const dialog = await open(user, 'Say how it was settled January 2026');
    w.months().owed = [decided];
    await user.selectOptions(dialog.getByLabelText(/Answer/), 'PAID_OUTSIDE');
    await user.type(dialog.getByLabelText(/Reason/), 'By bank transfer');
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(await dialog.findByText(/meanwhile it was decided that a payroll run pays this month/)).toBeInTheDocument();
    expect(dialog.getByText('The amount the run is to pay:')).toHaveTextContent('5,000.00');
    await user.click(dialog.getByRole('button', { name: 'Cancel' }));
    const again = await open(user, 'Say how it was settled January 2026');
    await user.selectOptions(again.getByLabelText(/Answer/), 'PAID_OUTSIDE');
    await user.type(again.getByLabelText(/Reason/), 'By bank transfer');
    await user.click(again.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('The answer was saved.')).toBeInTheDocument();
  });

  it('while the months are not known, deleting an addition and cancelling say what may open again (q1121-8)', async () => {
    const w = world([owedMonth('2026-01')]);
    const entry = await w.addition(450_000);
    let broken = false;
    w.extra.push(http.get('*/v1/eos/settlements/:id', () => (broken ? HttpResponse.error() : undefined)));
    const { user } = w.show();
    await card();
    await user.click(screen.getByRole('button', { name: new RegExp(`^Delete ${entry.name_en}`) }));
    expect(await screen.findByRole('dialog')).not.toHaveTextContent(/could not be read/);
    await user.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Cancel' }));
    broken = true;
    await user.click(screen.getByRole('button', { name: 'Recalculate' }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Recalculate' }));
    await screen.findByText(/couldn't be read again after the last change/);
    await user.click(screen.getByRole('button', { name: new RegExp(`^Delete ${entry.name_en}`) }));
    expect(await screen.findByRole('dialog')).toHaveTextContent('if this addition pays one of them, that month is then unpaid again');
    await user.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Cancel' }));
    await user.click(screen.getByRole('button', { name: 'Cancel draft' }));
    expect(await screen.findByRole('dialog')).toHaveTextContent('if an addition here pays one of them, that month is then unpaid again');
  });

  it('another change of the draft keeps the months: they are read again after it, and said to be unknown when that fails (q1121-1)', async () => {
    const w = world([owedMonth('2026-01')]);
    let broken = false;
    w.extra.push(http.get('*/v1/eos/settlements/:id', () => (broken ? HttpResponse.error() : undefined)));
    const { user } = w.show();
    await card();
    const recalculate = async () => {
      await user.click(screen.getByRole('button', { name: 'Recalculate' }));
      await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Recalculate' }));
    };
    await recalculate();
    expect(await screen.findByText("Recalculated with today's data.")).toBeInTheDocument();
    expect(await within(await card()).findByRole('button', { name: 'Say how it was settled January 2026' })).toBeInTheDocument();
    broken = true;
    await recalculate();
    expect(await screen.findByText(/couldn't be read again after the last change/)).toBeInTheDocument();
    expect(await card()).toHaveTextContent("this page can't show what is still open");
    broken = false;
    await user.click(screen.getByRole('button', { name: 'Try again' }));
    expect(await within(await card()).findByRole('button', { name: 'Say how it was settled January 2026' })).toBeInTheDocument();
    expect(screen.queryByText(/couldn't be read again/)).toBeNull();
  });

  it('says what an open month stops by where the settlement stands, and why an approved one is a draft again (q1121-4, -5)', async () => {
    const w = world([owedMonth('2026-01')]);
    w.extra.push(http.get('*/v1/approvals/requests/:id', ({ params }) => HttpResponse.json({ request: { id: params.id, status: 'APPROVED' }, steps: [], history: [{ event: 'APPROVE', comment: null, occurred_at: '2026-04-02T07:00:00Z', actor: null }] })));
    w.settlement.approval_request_id = 'b1000000-0000-4000-8000-000000000001';
    const first = w.show();
    expect(await card()).toHaveTextContent('The settlement is not sent before it is known how the month was settled.');
    expect(await screen.findByText(/was approved, but the settlement was not confirmed and is a draft again\. The employee now has an earlier month/)).toBeInTheDocument();
    first.unmount();
    // Another reason stands there too: then it is not known that the month did it.
    w.settlement.warnings = [...w.settlement.warnings, 'LOANS_CHANGED'];
    const second = w.show();
    await card();
    await waitFor(() => expect(screen.queryByText(/is a draft again/)).toBeNull());
    second.unmount();
    w.settlement.status = 'PENDING_APPROVAL';
    const third = w.show();
    expect(await card()).toHaveTextContent('The settlement is not approved before it is known');
    third.unmount();
    w.settlement.status = 'CONFIRMED';
    w.show();
    expect(await card()).toHaveTextContent('The payment of the settlement is not recorded before it is known');
  });

  it('a run that is not locked yet is not answered, and it stops the payment', async () => {
    const w = world([owedMonth('2026-02', { state: 'RUN_NOT_LOCKED', amount: 500_000, run_id: 'a7000000-0000-4000-8000-000000000002' })]);
    w.settlement.status = 'CONFIRMED';
    const { user } = w.show();
    expect(await card()).toHaveTextContent('that run is not locked yet');
    expect(within(await card()).queryByRole('button')).toBeNull();
    // Without the right to payroll runs there is no way to the run.
    expect(within(await card()).queryByRole('link')).toBeNull();
    await user.click(await screen.findByRole('button', { name: 'Record payment' }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.type(dialog.getByLabelText(/Payment date/), '2026-04-01');
    await user.selectOptions(dialog.getByLabelText(/Payment method/), 'BANK_TRANSFER');
    await user.type(dialog.getByLabelText(/Reference number/), 'TRF-1');
    await user.click(dialog.getByRole('button', { name: 'Save the payment record' }));
    expect(await dialog.findByText(/is not locked yet\. Lock it first/)).toBeInTheDocument();
    expect(w.settlement.payment ?? null).toBeNull();
  });

  it('who only reads sees the months and no button; without any there is no card', async () => {
    const w = world([owedMonth('2026-01')]);
    const first = w.show([P.employeeRead, P.eosRead]);
    expect(within(await card()).queryByRole('button')).toBeNull();
    first.unmount();
    w.months().owed = [];
    w.show();
    await screen.findByRole('article');
    expect(screen.queryByRole('region', { name: 'Earlier months' })).toBeNull();
  });

  it('the approver reads which month stops him, and it is in Arabic too', async () => {
    const failure = (code: string) => ({ kind: 'failed', code: 'CONFLICT', details: [{ field: 'owed_months.2026-01', code }] }) as unknown as Parameters<typeof refusalOf>[0];
    expect(refusalOf(failure('EARLIER_MONTH_UNDECIDED'), 'you')?.key).toBe('approvals:cannotApprove.why.EARLIER_MONTH_UNDECIDED');
    expect(refusalOf(failure('EARLIER_MONTH_NOT_PAID'), 'you')?.key).toBe('approvals:cannotApprove.why.EARLIER_MONTH_NOT_PAID');
    world([owedMonth('2026-01')]).show(HR, 'ar');
    expect(await screen.findByRole('region', { name: 'أشهر سابقة' })).toHaveTextContent('يناير 2026');
  });
});
