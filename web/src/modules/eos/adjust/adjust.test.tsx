import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createEosDb, createEosHandlers, giveMockExit } from '@/mocks/eosHandlers';
import { createFilesDb, createFilesHandlers } from '@/mocks/filesHandlers';
import { createLoansDb } from '@/mocks/loansHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { formatSar } from '@/modules/payroll/payrollModel';
import { renderScreen } from '@/test/fakeApi';
import { eosApi } from '../eosApi';
import { EosSettlementPage } from '../EosSettlementPage';
import type { Settlement, SettlementAmountInput, SettlementEntryInput } from '../eosTypes';
import { added, amountStands, belowBy, checkAmount, checkEntry, isEntry } from './adjustModel';

vi.setConfig({ testTimeout: 30_000 });

const MANAGE = grantedPermissions([PERMISSION.employeeRead, PERMISSION.eosRead, PERMISSION.eosManage]);
const READ = grantedPermissions([PERMISSION.employeeRead, PERMISSION.eosRead]);
const ONE = '*/v1/eos/settlements/:id';
const KEY = '11111111-1111-4111-8111-111111111111';
const LATER = '22222222-2222-4222-8222-222222222222';

/** A draft settlement, with a server that can be made to lose its answers. */
async function draft({ locale = 'en' as 'ar' | 'en', permissions = MANAGE } = {}) {
  const people = createPeopleDb({ count: 8 });
  const loans = createLoansDb({ people });
  loans.loans.length = 0;
  const db = createEosDb({ loans });
  const files = createFilesDb();
  db.files = files;
  const extra: RequestHandler[] = [];
  const server = createMockApiClient([...createPeopleHandlers(people), ...createEosHandlers(db)]);
  const employee = people.employees[0]!;
  await eosApi.create(server, { employee_id: employee.id, termination_type: 'CONTRACT_END', last_working_day: '2026-06-30' });
  const settlement = db.settlements[0]!;
  const open = () =>
    renderScreen(<EosSettlementPage id={settlement.id} />, {
      client: createMockApiClient([...extra, http.get('*/v1/leave/me', () => HttpResponse.json({ employee_id: db.me })), ...createFilesHandlers(files), ...createPeopleHandlers(people), ...createEosHandlers(db)]),
      permissions,
      locale,
    });
  return { db, files, settlement, server, extra, open, employee };
}
type User = ReturnType<typeof renderScreen>['user'];
const press = (user: User, name: string | RegExp) => user.click(screen.getByRole('button', { name }));
const region = (name: string) => screen.findByRole('region', { name });
/** The amounts of the printed settlement, by their label. */
const row = (label: RegExp | string) => within(screen.getByRole('article')).getByText(label).closest('div')!;

async function fillAddition(user: User, amount = '1,500') {
  await user.click(await screen.findByRole('button', { name: 'Add an amount for the employee' }));
  const dialog = await screen.findByRole('dialog');
  await user.type(within(dialog).getByRole('combobox', { name: /^Name/ }), 'bonus');
  await user.click((await within(dialog).findAllByRole('option', { name: /bonus/i }))[0]!);
  await user.type(within(dialog).getByLabelText(/^Amount/), amount);
  return dialog;
}

describe('the award and the leave balance, set by hand (T-0290 S-G)', () => {
  it('below the calculated amount: says by how much, asks, sends what was seen, and the printed rows add up', async () => {
    const { open, settlement: s, extra } = await draft();
    const sent: SettlementAmountInput[] = [];
    extra.push(http.put(`${ONE}/amounts`, async ({ request }) => void sent.push((await request.clone().json()) as SettlementAmountInput)));
    const before = s.award_amount;
    const net = s.net_amount;
    const { user } = open();
    await user.click(await screen.findByRole('button', { name: 'Edit amount End-of-service award' }));
    const dialog = await screen.findByRole('dialog', { name: 'Edit the award' });
    await user.type(within(dialog).getByLabelText(/Amount to pay/), String(before / 100 - 100));
    await user.type(within(dialog).getByLabelText(/^Reason/), 'paid in advance');
    expect(within(dialog).getByText(/This is SAR 100.00 below the calculated amount/)).toBeInTheDocument();
    await press(user, 'Save amount');
    expect(await within(dialog).findByText('Confirm that you know the difference.')).toBeInTheDocument();
    expect(sent).toHaveLength(0);
    await user.click(within(dialog).getByRole('checkbox'));
    await press(user, 'Save amount');
    expect(await screen.findByText('The amount was saved and the net recalculated.')).toBeInTheDocument();
    expect(sent).toEqual([{ part: 'AWARD', amount: before - 10_000, reason: 'paid in advance', seen_calculated: before, expected_edit_id: null, accept_below_calculated: true }]);
    expect(s.net_amount).toBe(net - 10_000);
    expect(row('Calculated award')).toHaveTextContent(formatSar(before));
    expect(row('Difference set by hand')).toHaveTextContent('-100.00');
    expect(row('Award paid')).toHaveTextContent(formatSar(before - 10_000));
    // The reason is for the readers here, not for the paper.
    expect(screen.getByRole('article')).not.toHaveTextContent('paid in advance');
    expect(await region('Award and leave balance')).toHaveTextContent('paid in advance');

    await press(user, 'Edit history');
    const history = await screen.findByRole('dialog', { name: 'Edit history' });
    const rows = await within(history).findAllByRole('listitem');
    expect(rows[0]).toHaveTextContent('Calculated by the system');
    expect(rows[1]).toHaveTextContent('Set by hand');
    expect(rows[1]).toHaveTextContent('paid in advance');
  });

  it('back to the calculated amount, in Arabic', async () => {
    const { open, settlement: s, server } = await draft({ locale: 'ar' });
    await eosApi.setAmount(server, s.id, { part: 'LEAVE', amount: s.leave_encashment + 5_000, reason: 'أيام لم تُسجّل', seen_calculated: s.leave_encashment, expected_edit_id: null, accept_below_calculated: false });
    const { user } = open();
    await user.click(await screen.findByRole('button', { name: 'عدّل المبلغ بدل رصيد الإجازة' }));
    await user.click(await screen.findByRole('radio', { name: 'المبلغ المحسوب' }));
    expect(screen.queryByLabelText(/المبلغ الذي يُصرف/)).toBeNull();
    await user.type(screen.getByLabelText(/السبب/), 'سُجّلت الأيام في الرصيد');
    await press(user, 'احفظ المبلغ');
    expect(await screen.findByText('حُفظ المبلغ وأُعيد حساب الصافي.')).toBeInTheDocument();
    expect(s.leave_edit).toBeNull();
  });

  it('an answer that was lost: says so, sends exactly the same again, and one edit is stored', async () => {
    const { open, settlement: s, server, extra, db } = await draft();
    let tries = 0;
    extra.push(
      http.put(`${ONE}/amounts`, async ({ request }) => {
        if (++tries > 1) return undefined;
        await eosApi.setAmount(server, s.id, (await request.json()) as SettlementAmountInput);
        return HttpResponse.error();
      }),
    );
    const { user } = open();
    await user.click(await screen.findByRole('button', { name: 'Edit amount End-of-service award' }));
    await user.type(await screen.findByLabelText(/Amount to pay/), '999,999');
    await user.type(screen.getByLabelText(/^Reason/), 'agreed in writing');
    await press(user, 'Save amount');
    expect(await screen.findByText(/we don't know whether what you sent was saved/)).toBeInTheDocument();
    expect(screen.getByLabelText(/Amount to pay/)).toBeDisabled();
    await press(user, 'Send again');
    expect(await screen.findByText('The amount was saved and the net recalculated.')).toBeInTheDocument();
    expect(db.byHand.get(s.id)!.edits).toHaveLength(2);
  });

  it('the calculated amount moved: nothing is saved, and sending is refused until it is looked at again', async () => {
    const { open, settlement: s, server, db, employee } = await draft();
    await eosApi.setAmount(server, s.id, { part: 'LEAVE', amount: s.leave_encashment + 5_000, reason: 'days not recorded', seen_calculated: s.leave_encashment, expected_edit_id: null, accept_below_calculated: false });
    const { user } = open();
    await screen.findByText('days not recorded');
    db.pay.set(employee.id, [{ code: 'PHONE', name_ar: 'هاتف', name_en: 'Phone', amount: 30_000, entered: 30_000 }]);
    await user.click(screen.getByRole('button', { name: 'Edit amount Leave balance pay' }));
    await user.type(await screen.findByLabelText(/^Reason/), 'days not recorded at all');
    await press(user, 'Save amount');
    expect(await screen.findByText(/the calculated amount changed since the last calculation/)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Save amount' })).toBeDisabled();
    await press(user, 'Cancel');
    await press(user, 'Send for approval');
    await user.click(await screen.findByRole('button', { name: 'Yes, send for approval' }));
    expect(await screen.findByText(/Recalculate, save the amount again or go back to the calculated one/)).toBeInTheDocument();
    expect(s.status).toBe('DRAFT');
    await press(user, 'Recalculate');
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: /Recalculate/ }));
    expect(await screen.findByText(/The calculated amount changed after this edit/)).toBeInTheDocument();
  });

  it('after that refusal it is calculated again in the same window; what was typed stays and is saved (q1092-5)', async () => {
    const { open, settlement: s, db, employee } = await draft();
    const was = s.leave_encashment;
    const { user } = open();
    await user.click(await screen.findByRole('button', { name: 'Edit amount Leave balance pay' }));
    const dialog = await screen.findByRole('dialog');
    await user.type(within(dialog).getByLabelText(/Amount to pay/), String(was / 100 - 50));
    await user.type(within(dialog).getByLabelText(/^Reason/), 'days taken and not recorded');
    await user.click(within(dialog).getByRole('checkbox'));
    db.pay.set(employee.id, [{ code: 'PHONE', name_ar: 'هاتف', name_en: 'Phone', amount: 30_000, entered: 30_000 }]);
    await press(user, 'Save amount');
    await user.click(await within(dialog).findByRole('button', { name: 'Recalculate' }));
    expect(await within(dialog).findByText(/Check what you typed against the amount calculated now/)).toBeInTheDocument();
    expect(within(dialog).getByLabelText(/Amount to pay/)).toHaveFocus();
    expect(s.leave_edit ?? null).toBeNull();
    expect(s.leave_calculated).toBeGreaterThan(was);
    expect(dialog).toHaveTextContent(formatSar(s.leave_calculated!));
    expect(within(dialog).getByLabelText(/^Reason/)).toHaveValue('days taken and not recorded');
    // The difference is another one now: it is said, and accepted again.
    expect(within(dialog).getByText(new RegExp(`This is SAR ${formatSar(s.leave_calculated! - was + 5_000)} below`))).toBeInTheDocument();
    expect(within(dialog).getByRole('checkbox')).not.toBeChecked();
    await user.click(within(dialog).getByRole('checkbox'));
    await press(user, 'Save amount');
    expect(await screen.findByText('The amount was saved and the net recalculated.')).toBeInTheDocument();
    expect(s.leave_encashment).toBe(was - 5_000);
  });

  it('somebody else set an amount meanwhile: his is shown, and only then replaced (q1092-6)', async () => {
    const { open, settlement: s, server } = await draft();
    const { user } = open();
    await user.click(await screen.findByRole('button', { name: 'Edit amount End-of-service award' }));
    const dialog = await screen.findByRole('dialog');
    await user.type(within(dialog).getByLabelText(/Amount to pay/), '999,999');
    await user.type(within(dialog).getByLabelText(/^Reason/), 'agreed in writing');
    await eosApi.setAmount(server, s.id, { part: 'AWARD', amount: s.award_amount + 700, reason: 'the other one', seen_calculated: s.award_calculated!, expected_edit_id: null, accept_below_calculated: false });
    await press(user, 'Save amount');
    const warning = (await within(dialog).findByText(/somebody else changed this amount after you opened/)).closest('[role=alert]')!;
    expect(warning).toHaveTextContent(formatSar(s.award_amount));
    expect(warning).toHaveTextContent('the other one');
    expect(s.award_edit!.reason).toBe('the other one');
    expect(within(dialog).getByRole('button', { name: 'Save amount' })).toBeDisabled();
    await press(user, 'Go on editing');
    await waitFor(() => expect(within(dialog).getByLabelText(/Amount to pay/)).toHaveFocus());
    expect(within(dialog).getByLabelText(/Amount to pay/)).toHaveValue('999,999');
    await press(user, 'Save amount');
    expect(await screen.findByText('The amount was saved and the net recalculated.')).toBeInTheDocument();
    expect(s.award_edit).toMatchObject({ amount: 99_999_900, reason: 'agreed in writing' });
  });

  it.each([
    ['en', /^Dues calculated under the Saudi Labour Law/, /^The calculated amounts follow the Saudi Labour Law .*set by hand.*were set by the company/],
    ['ar', /^حُسبت المستحقات وفق نظام العمل/, /^المبالغ المحسوبة وفق نظام العمل السعودي .*بتعديل يدوي.*حددتها الشركة/],
  ] as const)('the paper never says that an amount set by hand follows the law (q1092-1, %s)', async (locale, byLaw, byHand) => {
    const { open, settlement: s, server } = await draft({ locale });
    const first = open();
    expect(await screen.findByText(byLaw)).toBeInTheDocument();
    expect(screen.queryByText(byHand)).toBeNull();
    first.unmount();
    await eosApi.setAmount(server, s.id, { part: 'AWARD', amount: 10_001, reason: 'agreed in writing', seen_calculated: s.award_amount, expected_edit_id: null, accept_below_calculated: true });
    open();
    expect(await screen.findByText(byHand)).toBeInTheDocument();
    expect(screen.queryByText(byLaw)).toBeNull();
  });

  it('sent without an edit in force: whoever reads it still opens the history (q1092-4)', async () => {
    const { open, settlement: s, server } = await draft({ permissions: READ });
    const calculated = s.award_amount;
    await eosApi.setAmount(server, s.id, { part: 'AWARD', amount: calculated + 100, reason: 'typed by mistake', seen_calculated: calculated, expected_edit_id: null, accept_below_calculated: false });
    await eosApi.setAmount(server, s.id, { part: 'AWARD', amount: null, reason: 'back as it was', seen_calculated: calculated, expected_edit_id: s.award_edit!.id, accept_below_calculated: false });
    s.status = 'PENDING_APPROVAL';
    const { user } = open();
    await user.click(await screen.findByRole('button', { name: 'Edit history' }));
    expect(await within(await screen.findByRole('dialog')).findByText('typed by mistake')).toBeInTheDocument();
  });
});

describe('additions and deductions (T-0290 S-G)', () => {
  it('adds one from the list; it stands in the printed settlement and in the net', async () => {
    const { open, settlement: s } = await draft();
    const net = s.net_amount;
    const { user } = open();
    const dialog = await fillAddition(user);
    await user.type(within(dialog).getByLabelText(/^Note/), 'project finished');
    await press(user, 'Save');
    expect(await screen.findByText('The item was added and the net recalculated.')).toBeInTheDocument();
    expect(s.net_amount).toBe(net + 150_000);
    expect(screen.getByRole('article')).toHaveTextContent('project finished');
    expect(await region('Additions')).toHaveTextContent('1,500.00');
  });

  it('a name that is not in the list is not sent, and a wrong amount says how it is written', async () => {
    const { open, settlement: s } = await draft();
    const { user } = open();
    await user.click(await screen.findByRole('button', { name: 'Add a deduction' }));
    await user.type(await screen.findByRole('combobox', { name: /^Name/ }), 'zzz');
    await user.type(screen.getByLabelText(/^Amount/), '12,50');
    expect(await screen.findByText('No name in the list has these letters.')).toBeInTheDocument();
    await press(user, 'Save');
    expect(await screen.findByText('Choose a name from the list.')).toBeInTheDocument();
    expect(screen.getByText('Enter the amount in digits, for example 1,250.50.')).toBeInTheDocument();
    expect(s.entries).toHaveLength(0);
  });

  it('an answer that was lost: the same key and content go again, and it stands there once', async () => {
    const { open, settlement: s, server, extra } = await draft();
    const sent: SettlementEntryInput[] = [];
    extra.push(
      http.post(`${ONE}/entries`, async ({ request }) => {
        const body = (await request.clone().json()) as SettlementEntryInput;
        sent.push(body);
        if (sent.length > 1) return undefined;
        await eosApi.addEntry(server, s.id, body);
        return HttpResponse.error();
      }),
    );
    const { user } = open();
    await fillAddition(user);
    await press(user, 'Save');
    expect(await screen.findByText(/we don't know whether what you sent was saved/)).toBeInTheDocument();
    await press(user, 'Send again');
    expect(await screen.findByText('The item was added and the net recalculated.')).toBeInTheDocument();
    expect(sent[1]).toEqual(sent[0]);
    expect(s.entries).toHaveLength(1);
  });

  it('closing after a lost answer reads the page anew', async () => {
    const { open, settlement: s, server, extra } = await draft();
    extra.push(
      http.post(`${ONE}/entries`, async ({ request }) => {
        await eosApi.addEntry(server, s.id, (await request.json()) as SettlementEntryInput);
        return HttpResponse.error();
      }),
    );
    const { user } = open();
    await fillAddition(user);
    await press(user, 'Save');
    await screen.findByText(/we don't know whether what you sent was saved/);
    await press(user, 'Cancel');
    await waitFor(async () => expect(await region('Additions')).toHaveTextContent('1,500.00'));
  });

  it('a change and a deletion whose answer was lost are found in the settlement', async () => {
    const { open, settlement: s, server, extra, db } = await draft();
    await eosApi.addEntry(server, s.id, { kind: 'DEDUCTION', code: 'DED_READY_PENALTY', amount: 5_000, note: null, idempotency_key: KEY });
    const entry = s.entries![0]!;
    const lost = new Set(['PUT', 'DELETE']);
    extra.push(
      http.all(`${ONE}/entries/:entry`, async ({ request }) => {
        if (!lost.delete(request.method)) return undefined;
        if (request.method === 'PUT') await eosApi.changeEntry(server, s.id, entry.id, await request.json() as never);
        else await eosApi.deleteEntry(server, s.id, entry.id, 2);
        return HttpResponse.error();
      }),
    );
    const { user } = open();
    await user.click(await screen.findByRole('button', { name: new RegExp(`^Edit ${entry.name_en}`) }));
    const amount = await screen.findByLabelText(/^Amount/);
    await user.clear(amount);
    await user.type(amount, '70');
    await press(user, 'Save');
    await screen.findByText(/we don't know/);
    await press(user, 'Send again');
    expect(await screen.findByText('The item was saved and the net recalculated.')).toBeInTheDocument();
    expect(db.byHand.get(s.id)!.entries[0]).toMatchObject({ amount: 7_000, version: 2 });

    await press(user, new RegExp(`^Delete ${entry.name_en}`));
    await user.click(await screen.findByRole('button', { name: 'Yes, delete' }));
    await screen.findByText(/we don't know/);
    await press(user, 'Send again');
    expect(await screen.findByText('The item was deleted and the net recalculated.')).toBeInTheDocument();
    expect(db.byHand.get(s.id)!.entries).toHaveLength(0);
  });

  it('somebody else changed it: nothing is saved over his change, and the page shows it', async () => {
    const { open, settlement: s, server, db } = await draft();
    await eosApi.addEntry(server, s.id, { kind: 'ADDITION', code: 'BONUS', amount: 5_000, note: null, idempotency_key: KEY });
    const { user } = open();
    await user.click(await screen.findByRole('button', { name: /^Edit Bonus/ }));
    await eosApi.changeEntry(server, s.id, s.entries![0]!.id, { amount: 9_000, note: null, expected_version: 1 });
    await press(user, 'Save');
    expect(await screen.findByText(/somebody else changed this item/)).toBeInTheDocument();
    await press(user, 'Cancel');
    expect(await region('Additions')).toHaveTextContent('90.00');
    expect(db.byHand.get(s.id)!.entries[0]!.amount).toBe(9_000);
  });

  it('the file goes after the entry is stored, and the row counts it', async () => {
    const { open, settlement: s, files } = await draft();
    const { user } = open();
    const dialog = await fillAddition(user);
    await within(dialog).findByText(/Everybody who may read end-of-service settlements/);
    fireEvent.change(await within(dialog).findByTestId('attachments-file'), { target: { files: [new File(['%PDF-1.7 synthetic'], 'letter.pdf', { type: 'application/pdf' })] } });
    await within(dialog).findByText('Uploads after saving');
    await press(user, 'Save');
    expect(await screen.findByText('The item was added and the net recalculated.')).toBeInTheDocument();
    expect(files.files[0]!.record).toMatchObject({ owner_type: 'eos_settlement_entry', owner_id: s.entries![0]!.id });
    expect(await screen.findByRole('button', { name: /^Files: 1/ })).toBeInTheDocument();
  });

  it('what was ticked in the exit lines and not saved stays when an addition is saved', async () => {
    const { open, settlement, db } = await draft();
    giveMockExit(db, settlement, { initiated_by: 'EMPLOYEE', notice_owed_by: 'EMPLOYEE', required: 30, given: 10 });
    const { user } = open();
    const tick = await screen.findByRole('checkbox');
    await user.click(tick);
    await fillAddition(user);
    await press(user, 'Save');
    await screen.findByText('The item was added and the net recalculated.');
    expect(screen.getByRole('checkbox')).toBeChecked();
  });
});

describe('remarks (T-0290 S-G)', () => {
  it('adds, changes and deletes one; it is not on the paper', async () => {
    const { open, db, settlement: s } = await draft();
    const { user } = open();
    await user.click(await screen.findByRole('button', { name: 'Add a remark' }));
    await press(user, 'Save');
    expect(await screen.findByText('This field is required.')).toBeInTheDocument();
    await user.type(screen.getByRole('textbox', { name: /^Remark/ }), 'checked with him');
    await press(user, 'Save');
    expect(await screen.findByText('The remark was added.')).toBeInTheDocument();
    expect(screen.getByRole('article')).not.toHaveTextContent('checked with him');
    await press(user, 'Edit Remark 1');
    await user.type(await screen.findByRole('textbox', { name: /^Remark/ }), ' twice');
    await press(user, 'Save');
    expect(await screen.findByText('The remark was saved.')).toBeInTheDocument();
    expect(db.byHand.get(s.id)!.remarks[0]!.body).toBe('checked with him twice');
    await press(user, 'Delete Remark 1');
    await user.click(await screen.findByRole('button', { name: 'Yes, delete' }));
    expect(await screen.findByText('The remark was deleted.')).toBeInTheDocument();
    expect(screen.getByText('No remarks.')).toBeInTheDocument();
  });
});

describe('who sees and does what', () => {
  it('a reader sees what was done and cannot change it; what is empty is not shown', async () => {
    const { open, server, settlement: s } = await draft({ permissions: READ });
    await eosApi.addRemark(server, s.id, { body: 'checked with him', idempotency_key: KEY });
    await eosApi.addRemark(server, s.id, { body: 'and again', idempotency_key: LATER });
    open();
    expect(await region('Remarks')).toHaveTextContent('checked with him');
    expect(screen.getByRole('region', { name: 'Award and leave balance' })).toHaveTextContent('As calculated by the system');
    expect(screen.queryByRole('region', { name: 'Additions and deductions' })).toBeNull();
    for (const name of [/^Edit(?! history)/, /^Delete/, /^Add/, 'Send for approval']) expect(screen.queryByRole('button', { name })).toBeNull();
  });

  it('his own settlement: nothing is offered, and it says why', async () => {
    const { open, db, employee } = await draft();
    db.me = employee.id;
    open();
    expect(await screen.findByText(/This is your own settlement: somebody else prepares and sends it/)).toBeInTheDocument();
    for (const name of [/^Edit(?! history)/, /^Add/, 'Recalculate', 'Cancel draft', 'Send for approval']) expect(screen.queryByRole('button', { name })).toBeNull();
  });

  it('nobody is left who may approve it: says so, with the request', async () => {
    const { open, settlement: s } = await draft();
    Object.assign(s, { status: 'PENDING_APPROVAL', approval_request_id: LATER, warnings: ['NO_FREE_APPROVER'] });
    open();
    const warning = (await screen.findByText(/Everybody this settlement waits for had a hand in its amounts/)).closest('li')!;
    expect(within(warning).getByRole('link', { name: 'Open the approval request' })).toHaveAttribute('href', `/requests/${LATER}`);
  });
});

describe('adjustModel', () => {
  const values = { back: false, amount: '', reason: 'long enough', accept: false };
  it('reads amounts in any digits; 0 is an amount, and the calculated one typed again is no edit', () => {
    expect(checkAmount({ ...values, amount: '٠', accept: true }, 500, false)).toEqual({ errors: {}, amount: 0 });
    expect(checkAmount({ ...values, amount: '5.00' }, 500, false).errors).toEqual({ amount: 'adjust.error.same' });
    expect(checkAmount({ ...values, amount: '5.00' }, 500, true)).toEqual({ errors: {}, amount: null });
    expect(checkAmount({ ...values, back: true, reason: ' short ' }, 500, true).errors).toEqual({ reason: 'adjust.error.reason' });
    expect(checkAmount({ ...values, amount: '1000000000.01' }, 500, false).errors.amount).toBe('adjust.error.range');
    expect(belowBy({ ...values, amount: '3' }, 500)).toBe(200);
    expect(belowBy({ ...values, amount: 'x' }, 500)).toBe(0);
  });
  it('an addition needs an amount above 0 and a name of the list', () => {
    expect(checkEntry({ name: '', code: '', amount: '0', note: 'x'.repeat(501) }).errors).toEqual({ code: 'form.required', amount: 'adjust.error.range', note: 'form.tooLong' });
  });
  it('finds what was added, never what was there before or somebody else put in', () => {
    const entry = { id: 'a', kind: 'ADDITION' as const, code: 'BONUS', amount: 5, note: null, created_at: '2026-01-01' } as NonNullable<Settlement['entries']>[number];
    const same = isEntry('ADDITION', entry);
    expect(added([entry], [entry], same)).toBeNull();
    expect(added([entry, { ...entry, id: 'b', amount: 6 }], [entry], same)).toBeNull();
    expect(added([entry, { ...entry, id: 'b' }], [entry], same)?.id).toBe('b');
  });
  it('an outdated edit is not the one that was just sent', () => {
    const edit = { amount: 5, made_for: 4, outdated: true, below_calculated: 0, reason: 'r', edited_at: '', edited_by: null };
    expect(amountStands({ award_edit: edit } as unknown as Settlement, 'AWARD', { amount: 5, reason: 'r' })).toBe(false);
  });
});

describe('approved trips and tickets, and how an addition is paid (T-0290, 0181)', () => {
  const TRIP = { trip_id: 'd0000000-0000-4000-8000-000000000001', first_day: '2026-06-02', last_day: '2026-06-04', amount: 60_000 };
  const TICKET = { ticket_request_id: 'd0000000-0000-4000-8000-000000000002', year: 2026, amount: 240_000 };
  const title = 'Approved trips and tickets paid nowhere else';
  async function unpaid() {
    const w = await draft();
    w.db.unpaid = new Map([[w.settlement.id, { trips: [TRIP], tickets: [TICKET] }]]);
    Object.assign(w.settlement, { unpaid_trips: { count: 1, amount: 60_000, by_hand: 0, trips: [TRIP] }, unpaid_tickets: { count: 1, amount: 240_000, by_hand: 0, tickets: [TICKET] } });
    return w;
  }

  it('the chosen ones become additions; the trip is paid by hand outside, so neither the net nor the receipt has it, until its way is changed', async () => {
    const { open, settlement: s, extra } = await unpaid();
    const sent: unknown[] = [];
    extra.push(http.post(`${ONE}/requests`, async ({ request }) => void sent.push(await request.clone().json())));
    extra.push(http.put(`${ONE}/entries/:entry`, async ({ request }) => void sent.push(await request.clone().json())));
    const net = s.net_amount;
    const { user } = open();
    const list = within(await region(title));
    expect(list.getByText(/^Flight tickets of 2026/)).toBeInTheDocument();
    await user.click(list.getByRole('button', { name: 'Add the chosen ones to the settlement' }));
    expect(await screen.findByText(/^The chosen ones were added.*Some or all of them are paid by hand outside it/)).toBeInTheDocument();
    expect(sent[0]).toEqual({ requests: [{ kind: 'BUSINESS_TRIP', request_id: TRIP.trip_id }, { kind: 'FLIGHT_TICKET', request_id: TICKET.ticket_request_id }] });
    expect(screen.queryByRole('region', { name: title })).toBeNull();
    expect(s.net_amount).toBe(net + 240_000);
    const paper = within(screen.getByRole('article'));
    expect(within(paper.getByRole('region', { name: 'Additions paid by hand outside this settlement' })).getByText('Business trip')).toBeInTheDocument();
    expect(paper.getByText(/It does not cover the additions that are paid by hand outside this settlement: Business trip \(600\.00 SAR\)\.$/)).toBeInTheDocument();

    await press(user, 'Edit Business trip');
    const dialog = within(await screen.findByRole('dialog'));
    expect(dialog.queryByLabelText(/^Amount/)).toBeNull();
    expect(dialog.getByRole('radio', { name: 'By hand, outside the settlement' })).toBeChecked();
    await user.click(dialog.getByRole('radio', { name: 'With this settlement' }));
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(s.net_amount).toBe(net + 300_000));
    expect(sent[1]).toEqual({ amount: 60_000, note: null, payment_way: 'IN_RUN', expected_version: 1 });
    await waitFor(() => expect(screen.queryByRole('region', { name: 'Additions paid by hand outside this settlement' })).toBeNull());
  });

  it('what an amount typed by hand may pay already is not ticked from the start; the other kind is', async () => {
    const { open, settlement: s } = await unpaid();
    s.unpaid_trips!.by_hand = 60_000;
    const { user } = open();
    const list = within(await region(title));
    expect(list.getByText(/The additions have an amount typed by hand/)).toBeInTheDocument();
    expect(list.getByRole('checkbox', { name: /^Business trip/ })).not.toBeChecked();
    expect(list.getByRole('checkbox', { name: /^Flight tickets/ })).toBeChecked();
    await user.click(list.getByRole('checkbox', { name: /^Business trip/ }));
    expect(list.getByRole('checkbox', { name: /^Business trip/ })).toBeChecked();
  });

  it('one is refused: why stands at its line, nothing was added, and the rest can be added without it', async () => {
    const { open, settlement: s, extra } = await unpaid();
    let refuses = true;
    extra.push(http.post(`${ONE}/requests`, () => (refuses ? HttpResponse.json({ error: { code: 'CONFLICT', message: 'x', request_id: null, details: [{ field: `requests.${TRIP.trip_id}`, code: 'IN_PAYROLL' }] } }, { status: 409 }) : undefined)));
    const { user } = open();
    const list = within(await region(title));
    await user.click(list.getByRole('button'));
    expect(await list.findByText('This request is in a run that was locked, so it may have been paid.')).toBeInTheDocument();
    expect(list.getByText(/^Nothing was added, because of what stands under the line concerned/)).toBeInTheDocument();
    expect(s.entries ?? []).toHaveLength(0);
    refuses = false;
    await user.click(list.getByRole('checkbox', { name: /^Business trip/ }));
    await user.click(list.getByRole('button'));
    expect(await screen.findByText('The chosen ones were added and the net recalculated.')).toBeInTheDocument();
    expect(s.entries!.map(({ code }) => code)).toEqual(['ADD_READY_FLIGHT_TICKET']);
  });

  it('a lost answer: added is said only when they are there', async () => {
    const { open, extra, settlement: s } = await unpaid();
    extra.push(http.post(`${ONE}/requests`, () => HttpResponse.error()));
    const { user } = open();
    const list = within(await region(title));
    await user.click(list.getByRole('button'));
    expect(await list.findByText('Nothing was added. Try again.')).toBeInTheDocument();
    expect(s.entries ?? []).toHaveLength(0);
  });

  it('an addition typed by hand asks how it is paid; a deduction does not', async () => {
    const { open, extra } = await draft();
    const sent: SettlementEntryInput[] = [];
    extra.push(http.post(`${ONE}/entries`, async ({ request }) => void sent.push((await request.clone().json()) as SettlementEntryInput)));
    const { user } = open();
    const dialog = within(await fillAddition(user));
    await user.click(dialog.getByRole('radio', { name: /^By hand, outside the settlement/ }));
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Paid by hand outside the settlement, so not in its net.')).toBeInTheDocument();
    expect(sent[0]).toMatchObject({ kind: 'ADDITION', amount: 150_000, payment_way: 'OUTSIDE_RUN' });
    await user.click(screen.getByRole('button', { name: 'Add a deduction' }));
    expect(within(await screen.findByRole('dialog')).queryByRole('radio')).toBeNull();
  });
});
