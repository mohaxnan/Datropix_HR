import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { holdInRun } from '@/mocks/loansHandlers';
import { monthOf, shiftMonth } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { posts } from '@/test/lostAnswers';
import { LoanPage } from './LoanPage';
import { loansApi } from './loansApi';
import type { SettleInput } from './loanTypes';
import { ALL, HR, mockApi } from './loans.testApi';

vi.setConfig({ testTimeout: 20_000 });

type Api = ReturnType<typeof mockApi>;
const REPAYING = 0;
const AWAITING_PAYOUT = 3;
const open = (api: Api, index: number, locale: 'ar' | 'en' = 'en', permissions = ALL) =>
  renderScreen(<LoanPage id={api.db.loans[index]!.id} />, { client: api.client, permissions, locale });
const button = (name: string) => screen.findByRole('button', { name });
const dialogOf = async (name: string) => within(await screen.findByRole('dialog', { name }));
const REASON = 'Employee asked in writing';

beforeEach(() => window.history.replaceState(null, '', '/'));

describe('HR cancels an approved loan before its payout', () => {
  it('asks for a reason and shows the cancelled loan', async () => {
    const api = mockApi([], HR);
    const { user } = open(api, AWAITING_PAYOUT);
    await user.click(await button('Cancel the loan'));
    const dialog = await dialogOf('Cancel an approved loan');
    await user.type(dialog.getByLabelText(/^Reason/), 'too short');
    // Two buttons that both say "cancel" would be read as one another.
    expect(dialog.getByRole('button', { name: 'Keep the loan' })).toBeInTheDocument();
    await user.click(dialog.getByRole('button', { name: 'Cancel this loan for good' }));
    expect(dialog.getByText('Write a reason of 10 to 300 characters.')).toBeInTheDocument();
    expect(api.db.loans[AWAITING_PAYOUT]!.stage).toBe('AWAITING_PAYOUT');
    await user.clear(dialog.getByLabelText(/^Reason/));
    await user.type(dialog.getByLabelText(/^Reason/), REASON);
    await user.click(dialog.getByRole('button', { name: 'Cancel this loan for good' }));
    expect(await screen.findByText('The loan is cancelled. No installment will be deducted.')).toBeInTheDocument();
    expect(api.db.loans[AWAITING_PAYOUT]!.stage).toBe('CANCELLED');
    expect(screen.queryByRole('button')).toBeNull();
  });

  it('is offered only at that stage and only with the manage permission', async () => {
    const { unmount } = open(mockApi([], HR), REPAYING);
    await button('Postpone installments');
    expect(screen.queryByRole('button', { name: 'Cancel the loan' })).toBeNull();
    unmount();
    open(mockApi([], HR), AWAITING_PAYOUT, 'en', grantedPermissions([PERMISSION.loansRead, PERMISSION.loansDisburse]));
    await button('Record payout');
    expect(screen.queryByRole('button', { name: 'Cancel the loan' })).toBeNull();
  });
});

describe('HR postpones installments', () => {
  it('moves the chosen ones to where the server puts them, and says where', async () => {
    const api = mockApi([], HR);
    const loan = api.db.loans[REPAYING]!;
    const last = loan.installments.at(-1)!.due_month;
    // The month after the last one is locked: only the server knows, so only its answer is shown.
    api.db.lockedMonths.add(shiftMonth(last, 1));
    const { user } = open(api, REPAYING);
    await user.click(await button('Postpone installments'));
    const dialog = await dialogOf('Postpone installments');
    expect(dialog.getAllByRole('checkbox')).toHaveLength(3);
    await user.click(dialog.getByRole('button', { name: 'Postpone the chosen installments' }));
    expect(dialog.getByText('Choose at least one installment.')).toBeInTheDocument();
    await user.click(dialog.getByRole('checkbox', { name: /^Installment 4/ }));
    await user.type(dialog.getByLabelText(/^Reason/), REASON);
    await user.click(dialog.getByRole('button', { name: 'Postpone the chosen installments' }));

    const moved = loan.installments.find((item) => item.seq === 4)!;
    expect(await screen.findByText(/^Postponed\. Installment 4 moved to .+\.$/)).toBeInTheDocument();
    expect(moved.due_month).toBe(shiftMonth(last, 2));
    const table = within(screen.getByRole('table', { name: 'Installment schedule' }));
    expect(table.getByText('Postponed')).toBeInTheDocument();
    expect(table.getByText(/^Was due in /)).toBeInTheDocument();
  });

  it('offers only installments that no payroll run holds', async () => {
    const api = mockApi([], HR);
    holdInRun(api.db, api.db.loans[REPAYING]!, 4);
    const { user } = open(api, REPAYING);
    await user.click(await button('Postpone installments'));
    const dialog = await dialogOf('Postpone installments');
    expect(dialog.getAllByRole('checkbox')).toHaveLength(2);
    expect(dialog.queryByRole('checkbox', { name: /^Installment 4/ })).toBeNull();
  });

  it('says why when the yearly limit is reached', async () => {
    const api = mockApi([], HR);
    const { user } = open(api, REPAYING, 'ar');
    await user.click(await button('أجّل أقساطًا'));
    const dialog = await dialogOf('تأجيل أقساط');
    for (const box of dialog.getAllByRole('checkbox')) await user.click(box);
    await user.type(dialog.getByLabelText(/^السبب/), 'طلب الموظف ذلك كتابيًا');
    await user.click(dialog.getByRole('button', { name: 'أجّل الأقساط المختارة' }));
    expect(await dialog.findByText('يتجاوز هذا التأجيل الحد السنوي لهذه السلفة في إعدادات السلف.')).toBeInTheDocument();
    expect(api.db.loans[REPAYING]!.schedule_version).toBe(1);
  });

  it.each([
    ['ar', 'أجّل أقساطًا', 'تأجيل أقساط', /^السبب/, 'أجّل الأقساط المختارة', /^أحد الأقساط المختارة تركه مسير أُرسل ولم يُقفل بعد، فلم تُؤجَّل الأقساط المختارة/],
    ['en', 'Postpone installments', 'Postpone installments', /^Reason/, 'Postpone the chosen installments', /^One of the chosen installments was left over by a payroll run which was sent and is not locked yet, so the chosen installments were not postponed/],
  ] as const)('says why an installment that a sent run left over is not postponed (MONTH_CLOSED, %s)', async (locale, press, title, reason, send, said) => {
    const closed = http.post('*/v1/loans/:id/postpone', () =>
      HttpResponse.json({ error: { code: 'CONFLICT', message: 'closed', request_id: 'r-1', details: [{ field: 'month', code: 'MONTH_CLOSED' }] } }, { status: 409 }),
    );
    const { user } = open(mockApi([closed], HR), REPAYING, locale);
    await user.click(await button(press));
    const dialog = await dialogOf(title);
    await user.click(dialog.getAllByRole('checkbox')[0]!);
    await user.type(dialog.getByLabelText(reason), REASON);
    await user.click(dialog.getByRole('button', { name: send }));
    expect(await dialog.findByText(said)).toBeInTheDocument();
  });

  it('shows the new schedule, and drops what is no longer free, when the loan changed meanwhile', async () => {
    const api = mockApi([], HR);
    const loan = api.db.loans[REPAYING]!;
    const { user } = open(api, REPAYING);
    await user.click(await button('Postpone installments'));
    const dialog = await dialogOf('Postpone installments');
    await user.click(dialog.getByRole('checkbox', { name: /^Installment 4/ }));
    await user.click(dialog.getByRole('checkbox', { name: /^Installment 5/ }));
    await user.type(dialog.getByLabelText(/^Reason/), REASON);
    loan.schedule_version += 1;
    holdInRun(api.db, loan, 4);
    await user.click(dialog.getByRole('button', { name: 'Postpone the chosen installments' }));
    expect(await dialog.findByText(/^The loan schedule changed after you opened it, so this change was not saved/)).toBeInTheDocument();
    expect(await dialog.findAllByRole('checkbox')).toHaveLength(2);
    await user.click(dialog.getByRole('button', { name: 'Postpone the chosen installments' }));
    expect(await screen.findByText(/^Postponed\. Installment 5 moved to/)).toBeInTheDocument();
    expect(loan.installments.find((item) => item.seq === 4)!.postponed_from_month).toBeNull();
  });
});

describe('HR reschedules what is left', () => {
  async function fill(api: Api) {
    const { user } = open(api, REPAYING);
    await user.click(await button('Reschedule'));
    const dialog = await dialogOf('Reschedule what is left');
    await user.click(dialog.getByRole('button', { name: 'Show the new plan' }));
    expect(dialog.getByText('This field is required.')).toBeInTheDocument();
    await user.type(dialog.getByLabelText(/^New number of installments/), '4');
    await user.click(dialog.getByRole('button', { name: 'Show the new plan' }));
    return { user, dialog };
  }

  it('shows the plan of the server before and after, then saves it with a reason', async () => {
    const api = mockApi([], HR);
    const loan = api.db.loans[REPAYING]!;
    const { user, dialog } = await fill(api);
    const after = within(await dialog.findByRole('table', { name: 'Installments after the change' }));
    expect(after.getAllByText('1,500.00')).toHaveLength(4 + 1); // four amounts and one balance
    expect(within(dialog.getByRole('table', { name: 'Installments now' })).getAllByText('2,000.00')).toHaveLength(3);
    expect(dialog.getByText(/^With all open loans, up to 15% of the monthly wage is deducted in a month\. .* above 10%/)).toBeInTheDocument();
    expect(loan.schedule_version).toBe(1);

    await user.click(dialog.getByRole('button', { name: 'Save the new plan' }));
    expect(dialog.getByText('This field is required.')).toBeInTheDocument();
    await user.type(dialog.getByLabelText(/^Reason/), REASON);
    await user.click(dialog.getByRole('button', { name: 'Save the new plan' }));
    expect(await screen.findByText('The new plan is saved. The schedule below shows it.')).toBeInTheDocument();
    expect(within(screen.getByRole('table', { name: 'Installment schedule' })).getAllByRole('row')).toHaveLength(1 + 3 + 4);
    expect(screen.getByText('Installments replaced by a new plan', { selector: 'summary' })).toBeInTheDocument();
    expect(loan.schedule_version).toBe(2);
  });

  it('puts the shown plan away when a value changes', async () => {
    const { user, dialog } = await fill(mockApi([], HR));
    await dialog.findByRole('button', { name: 'Save the new plan' });
    await user.type(dialog.getByLabelText(/^New number of installments/), '0');
    expect(dialog.queryByRole('table')).toBeNull();
    expect(dialog.getByRole('button', { name: 'Show the new plan' })).toBeInTheDocument();
  });

  it('does not offer to save a plan that the policy refuses', async () => {
    const api = mockApi([], HR);
    const { db } = api;
    db.people.employees.find((employee) => employee.id === db.loans[REPAYING]!.employee_id)!.end_date = `${shiftMonth(monthOf(db.today), 1)}-01`;
    const { dialog } = await fill(api);
    expect(await dialog.findByText(/^The last installment falls after the end of service date/)).toBeInTheDocument();
    expect(dialog.queryByRole('button', { name: 'Save the new plan' })).toBeNull();
  });

  it('puts a locked month under the month', async () => {
    const api = mockApi([], HR);
    api.db.lockedMonths.add(monthOf(api.db.today));
    const { dialog } = await fill(api);
    expect(await dialog.findByText(/^No installment can be placed in this month: its payroll, or that of a later month, was sent/)).toBeInTheDocument();
    expect(dialog.getByLabelText(/^First month of deduction/)).toBeInvalid();
  });
});

describe('who may change a loan that is being repaid', () => {
  it.each([
    ['without the manage permission', HR, grantedPermissions([PERMISSION.loansRead, PERMISSION.loansDisburse, PERMISSION.loansRequestOnBehalf])],
    ["on one's own loan", { meIndex: 0 }, ALL],
  ])('nothing is offered %s', async (_case, who, permissions) => {
    open(mockApi([], who), REPAYING, 'en', permissions);
    await screen.findByRole('table', { name: 'Installment schedule' });
    await screen.findByRole('link', { name: /^Back to/ });
    for (const name of ['Early settlement', 'Postpone installments', 'Reschedule']) expect(screen.queryByRole('button', { name })).toBeNull();
    if (permissions === ALL) expect(await screen.findByText(/^This is your own loan, so you cannot change it/)).toBeInTheDocument();
  });
});

describe('the answer of a change is lost (q1029-1)', () => {
  async function postpone(api: Api) {
    const { user } = open(api, REPAYING);
    await user.click(await button('Postpone installments'));
    const dialog = await dialogOf('Postpone installments');
    await user.click(dialog.getByRole('checkbox', { name: /^Installment 4/ }));
    await user.type(dialog.getByLabelText(/^Reason/), REASON);
    return { dialog, press: () => user.click(dialog.getByRole('button', { name: 'Postpone the chosen installments' })) };
  }

  it('the schedule is another one now: nothing can be sent again from the dialog', async () => {
    const api = mockApi([], { ...HR, lost: posts('/postpone') });
    const { dialog, press } = await postpone(api);
    await press();
    expect(await dialog.findByText(/the schedule of the loan changed after you sent/)).toBeInTheDocument();
    expect(dialog.getByRole('button', { name: 'Postpone the chosen installments' })).toBeDisabled();
    expect(api.db.loans[REPAYING]!.schedule_version).toBe(2);
  });

  it('the same schedule: it says that nothing was recorded, and the next press saves', async () => {
    let down = true;
    const api = mockApi([http.post('*/v1/loans/:id/postpone', () => (down ? HttpResponse.error() : undefined))], HR);
    const { dialog, press } = await postpone(api);
    await press();
    expect(await dialog.findByText(/we checked that nothing was recorded/)).toBeInTheDocument();
    down = false;
    await press();
    expect(await screen.findByText(/^Postponed\./)).toBeInTheDocument();
    expect(api.db.loans[REPAYING]!.schedule_version).toBe(2);
  });

  it("an early payment on the loan's own page is recorded once; its failed file is a warning that says where to add it (q1029-3)", async () => {
    const api = mockApi([], { ...HR, lost: posts('/settle') });
    const loan = api.db.loans[REPAYING]!;
    const { user } = open(api, REPAYING);
    await user.click(await button('Early settlement'));
    const dialog = await dialogOf('Settle the loan early');
    await waitFor(() => expect(dialog.getByLabelText(/^Payment date/)).toBeEnabled());
    await user.click(dialog.getByRole('radio', { name: 'A part of it' }));
    await user.type(dialog.getByLabelText(/^Amount in SAR/), '2000');
    await user.type(dialog.getByLabelText(/^Payment date/), api.db.today);
    await user.selectOptions(dialog.getByLabelText(/^Payment method/), 'CASH');
    await user.upload(dialog.getByLabelText(/^File of the payment/), new File(['%PDF-1.7 synthetic'], 'receipt.pdf', { type: 'application/pdf' }));
    await user.click(dialog.getByRole('button', { name: 'Record payment' }));
    // This server keeps no files.
    const said = await screen.findByText(/Add it in the employee's file: open the loan in the pay tab/);
    expect(said.closest('[class*="warning"]')).not.toBeNull();
    expect(said).toHaveTextContent(/the file was not uploaded/);
    expect(said).not.toHaveTextContent(/changed payment/);
    expect(api.db.settlements.get(loan.id)).toHaveLength(1);
  });

  it('left without knowing: after closing, and after leaving the page, it starts with looking, and the payment is there once', async () => {
    let blind = false;
    const api = mockApi([http.get('*/v1/loans/:id/settlements', () => (blind ? HttpResponse.error() : undefined))], { ...HR, lost: (request) => posts('/settle')(request) && (blind = true) });
    const loan = api.db.loans[REPAYING]!;
    const first = open(api, REPAYING);
    const { user } = first;
    const LOOK = 'Check whether it was recorded';
    await user.click(await button('Early settlement'));
    const dialog = await dialogOf('Settle the loan early');
    await waitFor(() => expect(dialog.getByLabelText(/^Payment date/)).toBeEnabled());
    await user.click(dialog.getByRole('radio', { name: 'A part of it' }));
    await user.type(dialog.getByLabelText(/^Amount in SAR/), '2000');
    await user.type(dialog.getByLabelText(/^Payment date/), api.db.today);
    await user.selectOptions(dialog.getByLabelText(/^Payment method/), 'CASH');
    await user.click(dialog.getByRole('button', { name: 'Record payment' }));
    await dialog.findByRole('button', { name: LOOK });
    await user.click(dialog.getByRole('button', { name: 'Cancel' }));
    await user.click(await button('Early settlement'));
    const again = await dialogOf('Settle the loan early');
    await user.click(again.getByRole('button', { name: LOOK }));
    expect(await again.findByRole('button', { name: LOOK })).toBeEnabled();
    first.unmount();
    blind = false;
    open(api, REPAYING);
    await user.click(await button('Early settlement'));
    await user.click((await dialogOf('Settle the loan early')).getByRole('button', { name: LOOK }));
    expect(await screen.findByText(/^A payment of 2,000\.00 SAR is recorded/)).toBeInTheDocument();
    expect(api.db.settlements.get(loan.id)).toHaveLength(1);
  });
});

describe('one key for one early payment, until its answer is known (q1040-1)', () => {
  const LOOK = 'Check whether it was recorded';
  /** A server that notes the keys; `hides`: what is recorded is not among the payments it shows; `down`: nothing arrives. */
  function listening(lost = false) {
    const seen = { bodies: [] as SettleInput[], files: 0, hides: false, down: false, lost };
    const api = mockApi(
      [
        http.post('*/v1/loans/:id/settle', async ({ request }) => {
          seen.bodies.push((await request.clone().json()) as SettleInput);
          return seen.down ? HttpResponse.error() : undefined;
        }),
        http.post('*/v1/files*', () => {
          seen.files += 1;
          return undefined;
        }),
        http.get('*/v1/loans/:id/settlements', () => (seen.hides ? HttpResponse.json({ items: [] }) : undefined)),
      ],
      { ...HR, lost: (request) => seen.lost && posts('/settle')(request) },
    );
    return { api, seen, user: open(api, REPAYING).user, keys: () => seen.bodies.map((body) => body.idempotency_key), recorded: () => api.db.settlements.get(api.db.loans[REPAYING]!.id) ?? [] };
  }

  async function fill({ api, user }: ReturnType<typeof listening>, amount = '2000') {
    await user.click(await button('Early settlement'));
    const dialog = await dialogOf('Settle the loan early');
    await waitFor(() => expect(dialog.getByLabelText(/^Payment date/)).toBeEnabled());
    await user.click(dialog.getByRole('radio', { name: 'A part of it' }));
    await user.type(dialog.getByLabelText(/^Amount in SAR/), amount);
    await user.type(dialog.getByLabelText(/^Payment date/), api.db.today);
    await user.selectOptions(dialog.getByLabelText(/^Payment method/), 'CASH');
    return { dialog, press: () => user.click(dialog.getByRole('button', { name: 'Record payment' })) };
  }

  it('two equal payments in a row are two', async () => {
    const at = listening();
    for (const count of [1, 2]) {
      await (await fill(at)).press();
      await waitFor(() => expect(at.recorded()).toHaveLength(count));
      await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    }
    expect(screen.getByText(/^A payment of 2,000\.00 SAR is recorded/)).toBeInTheDocument();
    expect(new Set(at.keys()).size).toBe(2);
  });

  it('what did not arrive goes again with its key, also from the next dialog, which says what it did not keep', async () => {
    const at = listening();
    at.seen.down = true;
    const { dialog, press } = await fill(at);
    await press();
    await dialog.findByText(/we checked that nothing was recorded/);
    await at.user.click(dialog.getByRole('button', { name: 'Cancel' }));
    await at.user.click(await button('Early settlement'));
    const again = await dialogOf('Settle the loan early');
    expect(again.getByText(/^The note and the file of that payment are not kept here/)).toBeInTheDocument();
    await at.user.click(again.getByRole('button', { name: LOOK }));
    await again.findByText(/we checked that nothing was recorded/);
    at.seen.down = false;
    await at.user.click(again.getByRole('button', { name: 'Record payment' }));
    expect(await screen.findByText(/^A payment of 2,000\.00 SAR is recorded/)).toBeInTheDocument();
    expect(at.keys()).toHaveLength(2);
    expect(new Set(at.keys()).size).toBe(1);
    expect(at.recorded()).toHaveLength(1);
  });

  it('a payment that was there after all is said to be there already, and is not recorded again', async () => {
    const at = listening(true);
    at.seen.hides = true;
    const { dialog, press } = await fill(at);
    await press();
    await dialog.findByText(/we checked that nothing was recorded/);
    at.seen.lost = false;
    await press();
    expect(await screen.findByText(/^This payment was already recorded the first time: 2,000\.00 SAR/)).toBeInTheDocument();
    expect(at.recorded()).toHaveLength(1);
  });

  it('another amount under the key of a payment that arrived late: the first one is shown, and nothing more is recorded', async () => {
    const at = listening();
    at.seen.down = true;
    const { dialog, press } = await fill(at);
    await press();
    await dialog.findByText(/we checked that nothing was recorded/);
    at.seen.down = false;
    await loansApi.settle(at.api.client, at.api.db.loans[REPAYING]!.id, at.seen.bodies[0]!);
    const amount = dialog.getByLabelText(/^Amount in SAR/);
    await at.user.clear(amount);
    await at.user.type(amount, '1500');
    await at.user.upload(dialog.getByLabelText(/^File of the payment/), new File(['%PDF-1.7 synthetic'], 'other.pdf', { type: 'application/pdf' }));
    await press();
    // What was changed is not saved, and its file is not put to the first payment (q1045-2, -3).
    const said = await screen.findByText(/^This payment was already recorded the first time: 2,000\.00 SAR.*What you changed after that was not saved\. The file you chose was not added/);
    expect(said.closest('[class*="warning"]')).not.toBeNull();
    expect(at.seen.files).toBe(0);
    expect(at.recorded()).toHaveLength(1);
  });

  it('changed while it is not known what became of the first: what is found is said to be the first', async () => {
    let blind = false;
    const api = mockApi([http.get('*/v1/loans/:id/settlements', () => (blind ? HttpResponse.error() : undefined))], { ...HR, lost: (request) => posts('/settle')(request) && (blind = true) });
    const { user } = open(api, REPAYING);
    await user.click(await button('Early settlement'));
    const dialog = await dialogOf('Settle the loan early');
    await waitFor(() => expect(dialog.getByLabelText(/^Payment date/)).toBeEnabled());
    await user.click(dialog.getByRole('radio', { name: 'A part of it' }));
    const amount = dialog.getByLabelText(/^Amount in SAR/);
    await user.type(amount, '2000');
    await user.type(dialog.getByLabelText(/^Payment date/), api.db.today);
    await user.selectOptions(dialog.getByLabelText(/^Payment method/), 'CASH');
    await user.click(dialog.getByRole('button', { name: 'Record payment' }));
    await dialog.findByRole('button', { name: LOOK });
    await user.clear(amount);
    await user.type(amount, '1500');
    blind = false;
    await user.click(dialog.getByRole('button', { name: LOOK }));
    expect(await screen.findByText(/^This payment was already recorded the first time: 2,000\.00 SAR.*What you changed after that was not saved\./)).toBeInTheDocument();
  });

  /** The payment is recorded, its answer is lost and the payments cannot be read; `back` ends that. */
  async function inDoubt() {
    const seen = { blind: false, files: 0 };
    const api = mockApi(
      [
        http.get('*/v1/loans/:id/settlements', () => (seen.blind ? HttpResponse.error() : undefined)),
        http.post('*/v1/files*', () => {
          seen.files += 1;
          return undefined;
        }),
      ],
      { ...HR, lost: (request) => posts('/settle')(request) && (seen.blind = true) },
    );
    const { user } = open(api, REPAYING);
    const start = async () => {
      await user.click(await button('Early settlement'));
      const dialog = await dialogOf('Settle the loan early');
      return { dialog, look: () => user.click(dialog.getByRole('button', { name: LOOK })), file: () => user.upload(dialog.getByLabelText(/^File of the payment/), new File(['%PDF-1.7 synthetic'], 'slip.pdf', { type: 'application/pdf' })) };
    };
    const first = await start();
    const { dialog } = first;
    await waitFor(() => expect(dialog.getByLabelText(/^Payment date/)).toBeEnabled());
    await user.click(dialog.getByRole('radio', { name: 'A part of it' }));
    await user.type(dialog.getByLabelText(/^Amount in SAR/), '2000');
    await user.type(dialog.getByLabelText(/^Payment date/), api.db.today);
    await user.selectOptions(dialog.getByLabelText(/^Payment method/), 'CASH');
    await user.type(dialog.getByLabelText(/^Note/), 'Paid at the desk');
    await user.click(dialog.getByRole('button', { name: 'Record payment' }));
    await dialog.findByRole('button', { name: LOOK });
    return { user, start, first, back: () => void (seen.blind = false), seen };
  }
  const NOT_SAVED = /What you changed after that was not saved\./;

  it.each(['effect', 'note'] as const)('only the %s is another one: that is said, and the chosen file goes to the payment (q1050-7)', async (change) => {
    const { user, first, back, seen } = await inDoubt();
    if (change === 'effect') await user.click(first.dialog.getByRole('radio', { name: 'The same number at a lower amount' }));
    else await user.clear(first.dialog.getByLabelText(/^Note/));
    await first.file();
    back();
    await first.look();
    const said = await screen.findByText(NOT_SAVED);
    expect(said).toHaveTextContent(/^This payment was already recorded the first time: 2,000\.00 SAR/);
    expect(said).not.toHaveTextContent(/you chose it for the changed payment/);
    expect(seen.files).toBe(1);
  });

  it('another amount: its file is held back, and may be added only if it belongs to the recorded payment (q1050-7)', async () => {
    const { user, first, back, seen } = await inDoubt();
    const amount = first.dialog.getByLabelText(/^Amount in SAR/);
    await user.clear(amount);
    await user.type(amount, '1500');
    await first.file();
    back();
    await first.look();
    const said = await screen.findByText(NOT_SAVED);
    expect(said).toHaveTextContent(/The file you chose was not added.*If it belongs to the recorded payment, add it in the employee's file/);
    expect(seen.files).toBe(0);
  });

  it('a reopened dialog does not know the note: left empty, nothing is said to be unsaved (q1050-7)', async () => {
    const { user, start, first, back } = await inDoubt();
    await user.click(first.dialog.getByRole('button', { name: 'Cancel' }));
    const again = await start();
    back();
    await again.look();
    expect(await screen.findByText(/^A payment of 2,000\.00 SAR is recorded/)).toBeInTheDocument();
    expect(screen.queryByText(NOT_SAVED)).toBeNull();
  });

  it('another amount, and the first payment cannot be found: nothing more can be sent from here', async () => {
    const at = listening(true);
    at.seen.hides = true;
    const { dialog, press } = await fill(at);
    await press();
    await dialog.findByText(/we checked that nothing was recorded/);
    at.seen.lost = false;
    const amount = dialog.getByLabelText(/^Amount in SAR/);
    await at.user.clear(amount);
    await at.user.type(amount, '1500');
    await press();
    expect(await dialog.findByText(/^What you sent first was recorded, and this was not sent/)).toBeInTheDocument();
    expect(dialog.getByRole('button', { name: 'Record payment' })).toBeDisabled();
    expect(at.recorded()).toHaveLength(1);
  });
});
