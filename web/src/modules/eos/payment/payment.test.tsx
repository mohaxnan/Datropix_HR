import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { describe, expect, it, vi } from 'vitest';
import { addDays, todayCivilDate } from '@datropix/date-utils';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createEosDb, createEosHandlers, decideSettlement, giveMockExit } from '@/mocks/eosHandlers';
import { createLoansDb } from '@/mocks/loansHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { formatSar } from '@/modules/payroll/payrollModel';
import { renderScreen } from '@/test/fakeApi';
import { eosApi } from '../eosApi';
import { EosSettlementPage } from '../EosSettlementPage';
import type { Settlement, SettlementPaymentInput, SettlementPaymentReversalInput } from '../eosTypes';

vi.setConfig({ testTimeout: 20_000 });

const MANAGE = grantedPermissions([PERMISSION.employeeRead, PERMISSION.eosRead, PERMISSION.eosManage]);
const READ = grantedPermissions([PERMISSION.employeeRead, PERMISSION.eosRead]);
const TODAY = todayCivilDate();
const PAY = '*/v1/eos/settlements/:id/payment';
const REVERSE = '*/v1/eos/settlements/:id/payment/reversal';
const ONE = '*/v1/eos/settlements/:id';

/** A confirmed settlement of an exit case, with a server that can be made to lose its answers. */
async function confirmed({ lastDay = addDays(TODAY, -3), locale = 'en' as 'ar' | 'en', permissions = MANAGE } = {}) {
  const people = createPeopleDb({ count: 8 });
  const loans = createLoansDb({ people });
  loans.today = TODAY;
  loans.loans.length = 0;
  const db = createEosDb({ loans });
  const extra: RequestHandler[] = [];
  const server = createMockApiClient([...createPeopleHandlers(people), ...createEosHandlers(db)]);
  const employee = people.employees[0]!;
  await eosApi.create(server, { employee_id: employee.id, termination_type: 'CONTRACT_END', last_working_day: lastDay });
  const settlement = db.settlements[0]!;
  giveMockExit(db, settlement, { initiated_by: 'EMPLOYER', notice_owed_by: null, required: 0, given: 0 });
  await eosApi.submit(server, settlement.id);
  decideSettlement(db, settlement.id, 'APPROVED');
  expect(settlement.status).toBe('CONFIRMED');
  const sent: SettlementPaymentInput[] = [];
  const open = () => {
    const client = createMockApiClient([
      ...extra,
      http.get('*/v1/leave/me', () => HttpResponse.json({ employee_id: db.me })),
      http.post(PAY, async ({ request }) => {
        const body = (await request.clone().json()) as SettlementPaymentInput;
        sent.push(body);
        return undefined;
      }),
      ...createPeopleHandlers(people),
      ...createEosHandlers(db),
    ]);
    return renderScreen(<EosSettlementPage id={settlement.id} />, { client, permissions, locale });
  };
  return { db, settlement, server, extra, sent, open, employee };
}

type User = ReturnType<typeof renderScreen>['user'];
async function fill(user: User, reference = 'TRF-1') {
  await user.click(await screen.findByRole('button', { name: 'Record payment' }));
  const dialog = await screen.findByRole('dialog');
  await user.type(within(dialog).getByLabelText(/Payment date/), TODAY);
  await user.selectOptions(within(dialog).getByLabelText(/Payment method/), 'BANK_TRANSFER');
  await user.type(within(dialog).getByLabelText(/Reference number/), reference);
  return dialog;
}
const press = (user: User, name: string) => user.click(screen.getByRole('button', { name }));
const section = () => screen.findByRole('region', { name: 'Payment of the dues' });

describe('the payment of a settlement (T-0290 W4)', () => {
  it('records the payment, shows it with a badge, and undoes a wrong record with a reason', async () => {
    const { settlement, open, sent } = await confirmed();
    const { user } = open();
    expect(await section()).toHaveTextContent(formatSar(settlement.net_amount));
    expect(screen.getByText('No payment recorded')).toBeInTheDocument();
    await fill(user);
    await press(user, 'Save the payment record');
    expect(await screen.findByText('The payment was recorded.')).toBeInTheDocument();
    expect(sent[0]).toMatchObject({ paid_on: TODAY, method: 'BANK_TRANSFER', reference: 'TRF-1', method_reason: null, payee_note: null });
    expect(screen.getByText(/^Paid on /)).toBeInTheDocument();
    expect(await section()).toHaveTextContent('TRF-1');
    expect(screen.queryByRole('button', { name: 'Record payment' })).toBeNull();

    await press(user, 'Undo the payment record');
    const dialog = await screen.findByRole('dialog', { name: 'Undo the payment record?' });
    await user.type(within(dialog).getByLabelText(/Reason/), 'short');
    await press(user, 'Undo the record');
    expect(await screen.findByText('Write a reason of 10 to 300 characters.')).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText(/Reason/), ' reason, now longer');
    await press(user, 'Undo the record');
    expect(await screen.findByText(/This settlement now has no recorded payment/)).toBeInTheDocument();
    expect(await section()).toHaveTextContent('1 undone payment record');
    expect(await section()).toHaveTextContent('short reason, now longer');
    expect(screen.getByRole('button', { name: 'Record payment' })).toBeInTheDocument();
    expect(settlement.payment_reversals).toHaveLength(1);
  });

  it('checks the form in Arabic, and cash is refused without the exemption', async () => {
    const { open, settlement } = await confirmed({ locale: 'ar' });
    const { user } = open();
    await user.click(await screen.findByRole('button', { name: 'سجّل الصرف' }));
    await press(user, 'احفظ سجل الصرف');
    expect(await screen.findAllByText('هذا الحقل مطلوب.')).toHaveLength(2);
    await user.type(screen.getByLabelText(/تاريخ الصرف/), addDays(TODAY, -10));
    expect(screen.getByText(/هذا التاريخ قبل آخر يوم عمل للموظف/)).toBeInTheDocument();
    await user.selectOptions(screen.getByLabelText(/طريقة الصرف/), 'CASH');
    await user.type(screen.getByLabelText(/لماذا لم يُصرف عن طريق البنك/), 'لا حساب بنكي للموظف');
    await press(user, 'احفظ سجل الصرف');
    expect(await screen.findByText(/لا يمكن تسجيل الصرف نقدًا/)).toBeInTheDocument();
    expect(settlement.payment ?? null).toBeNull();
  });

  it('a lost answer: the recorded payment is found, and nothing is sent again', async () => {
    const { open, extra, server, settlement } = await confirmed();
    let posts = 0;
    extra.push(
      http.post(PAY, async ({ request }) => {
        posts += 1;
        await eosApi.recordPayment(server, settlement.id, (await request.json()) as SettlementPaymentInput);
        return HttpResponse.error();
      }),
    );
    const { user } = open();
    await fill(user);
    await press(user, 'Save the payment record');
    expect(await screen.findByText('The payment was recorded.')).toBeInTheDocument();
    expect(posts).toBe(1);
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('a lost answer with nothing recorded: the next try has the same key; changed words after a late arrival are told apart', async () => {
    const { open, extra, server, settlement } = await confirmed();
    const tries: SettlementPaymentInput[] = [];
    extra.push(
      http.post(PAY, async ({ request }) => {
        tries.push((await request.clone().json()) as SettlementPaymentInput);
        if (tries.length === 1) return HttpResponse.error();
        // The first one arrives after all, just before the second.
        await eosApi.recordPayment(server, settlement.id, tries[0]!);
        return undefined;
      }),
    );
    const { user } = open();
    const dialog = await fill(user);
    await press(user, 'Save the payment record');
    expect(await screen.findByText(/when we checked, the payment was not recorded/)).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText(/Reference number/), '9');
    await press(user, 'Save the payment record');
    expect(await screen.findByText(/its details are not all as in your last form/)).toBeInTheDocument();
    expect(tries.map((one) => one.reference)).toEqual(['TRF-1', 'TRF-19']);
    expect(tries[1]!.idempotency_key).toBe(tries[0]!.idempotency_key);
    expect(settlement.payment?.reference).toBe('TRF-1');
    expect(await section()).toHaveTextContent('TRF-1');
  });

  it('while nothing can be read, pressing only looks; closing reads the page anew and never says unpaid', async () => {
    const { open, extra, settlement, server } = await confirmed();
    let posts = 0;
    let down = false;
    extra.push(
      http.post(PAY, async ({ request }) => {
        posts += 1;
        down = true;
        await eosApi.recordPayment(server, settlement.id, (await request.json()) as SettlementPaymentInput);
        return HttpResponse.error();
      }),
      http.get(ONE, () => (down ? HttpResponse.error() : undefined)),
      http.get(`${ONE}/document`, () => (down ? HttpResponse.error() : undefined)),
    );
    const { user } = open();
    await fill(user);
    await press(user, 'Save the payment record');
    expect(await screen.findByText(/we don't know whether the payment was recorded/)).toBeInTheDocument();
    expect(screen.getByLabelText(/Reference number/)).toBeDisabled();
    await press(user, 'Check whether it was recorded');
    await waitFor(() => expect(screen.getByRole('button', { name: 'Check whether it was recorded' })).toBeEnabled());
    expect(posts).toBe(1);
    await press(user, 'Cancel');
    await waitFor(() => expect(screen.queryByText('No payment recorded')).toBeNull());
    expect(screen.queryByRole('button', { name: 'Record payment' })).toBeNull();
    down = false;
    await user.click(await screen.findByRole('button', { name: /try again/i }));
    expect(await screen.findByText(/^Paid on /)).toBeInTheDocument();
  });

  it('a payment somebody else recorded meanwhile is shown, and this one is not sent again', async () => {
    const { open, server, settlement } = await confirmed();
    const { user } = open();
    await fill(user);
    await eosApi.recordPayment(server, settlement.id, { paid_on: TODAY, method: 'BANK_TRANSFER', reference: 'OTHER', idempotency_key: '11111111-1111-4111-8111-111111111111' });
    await press(user, 'Save the payment record');
    expect(await screen.findByText(/a payment of this settlement is already recorded/)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Save the payment record' })).toBeDisabled();
    await press(user, 'Cancel');
    expect(await section()).toHaveTextContent('OTHER');
  });

  it('refused, and the settlement cannot be read: closing reads the page anew and never offers the payment (q1065-1)', async () => {
    const { open, extra, server, settlement } = await confirmed();
    let down = false;
    extra.push(http.get(ONE, () => (down ? HttpResponse.error() : undefined)), http.get(`${ONE}/document`, () => (down ? HttpResponse.error() : undefined)));
    const { user } = open();
    await fill(user);
    await eosApi.recordPayment(server, settlement.id, { paid_on: TODAY, method: 'BANK_TRANSFER', reference: 'OTHER', idempotency_key: '11111111-1111-4111-8111-111111111111' });
    down = true;
    await press(user, 'Save the payment record');
    expect(await screen.findByText(/a payment of this settlement is already recorded/)).toBeInTheDocument();
    await press(user, 'Cancel');
    await waitFor(() => expect(screen.queryByText('No payment recorded')).toBeNull());
    expect(screen.queryByRole('button', { name: 'Record payment' })).toBeNull();
  });

  it('undone by somebody else meanwhile: the word about the earlier record does not stay (q1065-2)', async () => {
    const { open, server, settlement } = await confirmed();
    const { user } = open();
    await fill(user);
    await press(user, 'Save the payment record');
    expect(await screen.findByText('The payment was recorded.')).toBeInTheDocument();
    await press(user, 'Undo the payment record');
    await user.type(await screen.findByLabelText(/Reason/), 'The wrong day was typed');
    await eosApi.reversePayment(server, settlement.id, { payment_id: settlement.payment!.id, reason: 'Somebody else did it', idempotency_key: '22222222-2222-4222-8222-222222222222' });
    await press(user, 'Undo the record');
    expect(await screen.findByText(/this payment record was already undone/)).toBeInTheDocument();
    await press(user, 'Keep the record');
    expect(await screen.findByText('No payment recorded')).toBeInTheDocument();
    expect(screen.queryByText('The payment was recorded.')).toBeNull();
  });

  it('cash refused: who may change the settings gets the way to the exemption, nobody else (q1065-5)', async () => {
    for (const [permissions, links] of [[grantedPermissions([PERMISSION.eosRead, PERMISSION.eosManage, PERMISSION.settingsUpdate]), 1], [MANAGE, 0]] as const) {
      const { open } = await confirmed({ permissions });
      const { user, unmount } = open();
      const dialog = await fill(user);
      await user.selectOptions(within(dialog).getByLabelText(/Payment method/), 'CASH');
      await user.type(within(dialog).getByLabelText(/Why it was not paid/), 'He has no bank account');
      await press(user, 'Save the payment record');
      expect(await screen.findByText(/Cash cannot be recorded/)).toBeInTheDocument();
      expect(screen.queryAllByRole('link', { name: 'Open the exemption setting' })).toHaveLength(links);
      unmount();
    }
  });

  it('a lost answer of undoing is looked up', async () => {
    const { open, extra, server, settlement } = await confirmed();
    await eosApi.recordPayment(server, settlement.id, { paid_on: TODAY, method: 'BANK_TRANSFER', reference: 'TRF-1', idempotency_key: '11111111-1111-4111-8111-111111111111' });
    extra.push(
      http.post(REVERSE, async ({ request }) => {
        await eosApi.reversePayment(server, settlement.id, (await request.json()) as SettlementPaymentReversalInput);
        return HttpResponse.error();
      }),
    );
    const { user } = open();
    await user.click(await screen.findByRole('button', { name: 'Undo the payment record' }));
    await user.type(await screen.findByLabelText(/Reason/), 'The wrong day was typed');
    await press(user, 'Undo the record');
    expect(await screen.findByText(/This settlement now has no recorded payment/)).toBeInTheDocument();
    expect(settlement.payment_reversals).toHaveLength(1);
  });

  it('nobody is offered the payment of his own settlement, nor is who only reads', async () => {
    const mine = await confirmed();
    mine.db.me = mine.employee.id;
    const { unmount } = mine.open();
    expect(await screen.findByText(/This is your own settlement/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Record payment' })).toBeNull();
    unmount();
    const reader = await confirmed({ permissions: READ });
    reader.open();
    expect(await section()).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Record payment' })).toBeNull();
  });

  it('says the last day to pay, and that it has passed', async () => {
    const { open } = await confirmed({ lastDay: addDays(TODAY, -9), locale: 'ar' });
    open();
    expect(await screen.findByText('مضى موعد الصرف ولم يُسجَّل')).toBeInTheDocument();
    expect(screen.getByText('مضى عليه يومان ولم يُسجَّل الصرف')).toBeInTheDocument();
    expect(screen.getByText('آخر يوم لصرف المستحقات (المادة 88)')).toBeInTheDocument();
  });

  it('nothing to pay: no action and no deadline', async () => {
    const { open, settlement } = await confirmed({ lastDay: addDays(TODAY, -9) });
    settlement.net_amount = -5_00;
    open();
    expect(await screen.findByText('This settlement has no amount to pay to the employee.')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Record payment' })).toBeNull();
    expect(screen.queryByText(/Last day to pay/)).toBeNull();
  });
});

describe('a settlement that came back from its approval (T-0290 W4)', () => {
  const actor = { id: 'a', employee_code: 'E-9', full_name_ar: 'سارة المعتمدة', full_name_en: 'Sara Approver' };
  async function back(answer: (id: string) => Response) {
    const people = createPeopleDb({ count: 8 });
    const db = createEosDb({ loans: createLoansDb({ people }) });
    const handlers = [...createPeopleHandlers(people), ...createEosHandlers(db)];
    const server = createMockApiClient(handlers);
    const settlement = (await eosApi.create(server, { employee_id: people.employees[0]!.id, termination_type: 'RESIGNATION', last_working_day: '2026-06-30' })).data as Settlement;
    await eosApi.submit(server, settlement.id);
    decideSettlement(db, settlement.id, 'REJECTED');
    const client = createMockApiClient([http.get('*/v1/approvals/requests/:id', ({ params }) => answer(String(params.id))), ...handlers]);
    renderScreen(<EosSettlementPage id={settlement.id} />, { client, permissions: MANAGE, locale: 'en' });
    await screen.findByRole('button', { name: 'Send for approval' });
  }
  const detail = (id: string, history: object[]) => HttpResponse.json({ request: { id, status: 'REJECTED' }, steps: [], history });

  it('shows who rejected it and in which words', async () => {
    await back((id) => detail(id, [{ event: 'SUBMIT', comment: null, occurred_at: '2026-12-01T07:00:00Z', actor: null }, { event: 'REJECT', comment: 'The leave balance is wrong', occurred_at: '2026-12-02T07:00:00Z', actor }]));
    expect(await screen.findByText(/^Sara Approver rejected this settlement on /)).toBeInTheDocument();
    expect(screen.getByText('The leave balance is wrong')).toBeInTheDocument();
  });

  it('without the right to read the request it says only that it came back', async () => {
    await back(() => HttpResponse.json({ error: { code: 'NOT_FOUND', message: 'x', request_id: 'r', details: [] } }, { status: 404 }));
    expect(await screen.findByText(/went back to draft/)).toBeInTheDocument();
    expect(screen.queryByText(/rejected this settlement/)).toBeNull();
  });

  it('an approved request says nothing of the kind', async () => {
    await back((id) => detail(id, [{ event: 'APPROVE', comment: 'fine', occurred_at: '2026-12-02T07:00:00Z', actor }]));
    expect(screen.queryByText(/this settlement on/)).toBeNull();
    expect(screen.queryByText('fine')).toBeNull();
  });
});
