import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { decideChange } from '@/mocks/loansRules';
import { EVERY, at, setup as setupRun } from '@/modules/payroll/run/loans/loanTestKit';
import { renderScreen } from '@/test/fakeApi';
import { posts } from '@/test/lostAnswers';
import { EmployeeLoans } from './file/EmployeeLoans';
import { LoanPage } from './LoanPage';
import { LoansPage } from './LoansPages';
import { loansApi } from './loansApi';
import type { ForgiveInput } from './loanTypes';
import { FORGIVES, HR, mockApi } from './loans.testApi';

vi.setConfig({ testTimeout: 30_000 });

const MAY = [...EVERY, PERMISSION.loansForgive];
const REASON = 'The family lost its home.';
const LOOK = 'Check whether it was recorded';
type Kit = Awaited<ReturnType<typeof setupRun>>;

/** The long loan (12,000.00; six of 24 installments are repaid, and the run of this month holds the seventh) on its page. */
async function setup({ codes = MAY, prepare, extra = [], lost }: { codes?: readonly string[]; prepare?: (api: Kit) => void; extra?: RequestHandler[]; lost?: (request: Request) => boolean } = {}) {
  const sent: ForgiveInput[] = [];
  const watch = http.post('*/v1/loans/:id/forgive', async ({ request }) => {
    sent.push((await request.clone().json()) as ForgiveInput);
    return undefined;
  });
  const api = await setupRun({ extra: () => [watch, ...extra], lost });
  prepare?.(api);
  const show = () => renderScreen(<LoanPage id={api.long.id} />, { client: api.client, permissions: grantedPermissions([...codes]), locale: 'en' });
  const page = show();
  return { ...api, ...page, show, sent };
}
async function dialogOf({ user }: Awaited<ReturnType<typeof setup>>) {
  await user.click(await screen.findByRole('button', { name: 'Forgive the rest' }));
  const dialog = within(await screen.findByRole('dialog', { name: 'Forgive what is left of the loan' }));
  await dialog.findByText('Forgiven now');
  return { dialog, press: () => user.click(dialog.getByRole('button', { name: 'Forgive it for good' })), write: (text = REASON) => user.type(dialog.getByLabelText(/^Reason/), text) };
}
const line = (dialog: ReturnType<typeof within>, label: string) => dialog.getByText(label).parentElement!.textContent;
const fact = (label: string) => screen.getAllByText(label).find((node) => node.tagName === 'DT')!.parentElement!.textContent;
const sendRun = ({ run }: Kit) => void (run.status = 'REVIEWED');

describe('forgiving what is left of a loan (T-0279 S4)', () => {
  it('says what it takes, asks for the reason, and closes the loan as forgiven, never as repaid', async () => {
    const api = await setup();
    const { dialog, press, write } = await dialogOf(api);
    expect(line(dialog, 'Outstanding')).toContain('9,000.00');
    expect(line(dialog, 'Forgiven now')).toContain('9,000.00');
    expect(dialog.queryByText('Stays, and is deducted from the salary')).toBeNull();
    expect(dialog.getByText('This cannot be undone.')).toBeInTheDocument();
    expect(dialog.getByText(/The employee sees it in the loan history/)).toBeInTheDocument();
    expect(dialog.getByText(/It leaves that run, and the run must be calculated again/)).toBeInTheDocument();
    await press();
    expect(dialog.getByText('This field is required.')).toBeInTheDocument();
    expect(api.sent).toHaveLength(0);
    await write();
    await press();
    expect(await screen.findByText(/^9,000\.00 SAR was forgiven and the loan is closed\. .*calculate that run again\.$/)).toBeInTheDocument();
    expect(api.sent).toEqual([{ reason: REASON, schedule_version: 1, idempotency_key: expect.any(String) as string }]);
    expect(api.run.needs_recalculation).toBe(true);
    expect(fact('Forgiven')).toContain('9,000.00');
    expect(fact('Repaid')).toMatch(/3,000\.00.*25% repaid/);
    expect(fact('Stage')).toContain('by forgiving what was left');
    expect(fact('Closed on')).toBeTruthy();
    expect(screen.queryByText(/fully repaid/i)).toBeNull();
    expect(await screen.findByText(/^What was left was forgiven: 9,000\.00 SAR, 18 installments from/)).toBeInTheDocument();
    expect(screen.getByText('The loan was closed. A part or all of it was forgiven.')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Forgive the rest' })).toBeNull();
  });

  it('leaves what a sent run holds: it says so before and after, and on the loan', async () => {
    const api = await setup({ prepare: sendRun });
    const { dialog, press, write } = await dialogOf(api);
    await waitFor(() => expect(line(dialog, 'Forgiven now')).toContain('8,500.00'));
    expect(line(dialog, 'Stays, and is deducted from the salary')).toContain('500.00');
    await write();
    await press();
    expect(await screen.findByText('8,500.00 SAR was forgiven. 500.00 SAR stays in a payroll run and is deducted from the salary.')).toBeInTheDocument();
    expect(screen.getByText(/^8,500\.00 SAR of this loan was forgiven\. 500\.00 SAR is still owed: the payroll run that held it then deducts it\.$/)).toBeInTheDocument();
    expect(api.long.stage).toBe('REPAYING');
  });

  it('a run opened again after its bank file went out keeps its installment too', async () => {
    const api = await setup({ prepare: ({ run }) => void (run.wps_exported_at = '2027-01-01T08:00:00Z') });
    const { dialog } = await dialogOf(api);
    await waitFor(() => expect(line(dialog, 'Stays, and is deducted from the salary')).toContain('500.00'));
  });

  it('what that run gives back can be forgiven too', async () => {
    const api = await setup({ prepare: sendRun });
    await loansApi.forgive(api.client, api.long.id, { reason: REASON, schedule_version: 1 });
    api.run.status = 'CALCULATED';
    api.payroll.loans!.free(api.run.id);
    api.unmount();
    api.show();
    expect(await screen.findByText(/500\.00 SAR is still owed: a payroll run held it then, and does not any more\. It can be forgiven too\.$/)).toBeInTheDocument();
    const { press, write } = await dialogOf(api);
    await write();
    await press();
    expect(await screen.findByText(/^500\.00 SAR was forgiven and the loan is closed\.$/)).toBeInTheDocument();
    expect(api.long.forgiven).toBe(900_000);
  });

  it('of several runs only one gave its installment back: only that part is said to be free (q1050-3)', async () => {
    const api = await setup({ prepare: (kit) => { sendRun(kit); kit.long.installments[7]!.payroll_run_id = kit.run.id; } });
    await loansApi.forgive(api.client, api.long.id, { reason: REASON, schedule_version: 1 });
    api.long.installments[7]!.payroll_run_id = null;
    api.unmount();
    api.show();
    expect(await screen.findByText(/^8,000\.00 SAR of this loan was forgiven\. 1,000\.00 SAR is still owed: 500\.00 SAR is deducted by the payroll run that held it then, and 500\.00 SAR is no longer in one\. The 500\.00 SAR can be forgiven too\.$/)).toBeInTheDocument();
  });

  it('a run that could not be read is not one he may not see, and is read again (q1050-2)', async () => {
    let down = true;
    const api = await setup({ extra: [http.get('*/v1/payroll/runs/:runId', () => (down ? HttpResponse.json({ error: { code: 'SERVICE_UNAVAILABLE', message: 'x' } }, { status: 503 }) : undefined))] });
    const { dialog } = await dialogOf(api);
    expect(line(dialog, 'In a payroll run that could not be read')).toContain('500.00');
    expect(dialog.queryByText('In a payroll run you may not see')).toBeNull();
    down = false;
    await api.user.click(dialog.getByRole('button', { name: 'Read it again' }));
    await waitFor(() => expect(line(dialog, 'Forgiven now')).toContain('9,000.00'));
    expect(dialog.queryByText('In a payroll run that could not be read')).toBeNull();
  });

  it('when sent runs hold all that is left it is not offered (q1050-6)', async () => {
    let asked = 0;
    const api = await setup({
      prepare: (kit) => { sendRun(kit); for (const row of kit.long.installments) if (row.status === 'SCHEDULED') row.payroll_run_id = kit.run.id; },
      extra: [http.get('*/v1/payroll/runs/:runId', () => { asked += 1; return undefined; })],
    });
    await waitFor(() => expect(asked).toBeGreaterThan(0));
    await screen.findByText('The loan was requested', { exact: false });
    expect(screen.queryByRole('button', { name: 'Forgive the rest' })).toBeNull();
    // A run that was only calculated lets them go.
    api.run.status = 'CALCULATED';
    api.unmount();
    api.show();
    expect(await screen.findByRole('button', { name: 'Forgive the rest' })).toBeInTheDocument();
  });

  it('who may not see the runs reads that he cannot know it beforehand', async () => {
    const api = await setup({ codes: [PERMISSION.employeeRead, PERMISSION.loansRead, PERMISSION.loansForgive] });
    const { dialog } = await dialogOf(api);
    expect(line(dialog, 'In a payroll run you may not see')).toContain('500.00');
    expect(line(dialog, 'Forgiven now')).toContain('8,500.00');
    expect(dialog.getByText(/You see the final amount once it is saved/)).toBeInTheDocument();
    // It is no everyday button, even when it is the only one.
    expect(screen.getByText('Forgive the rest').closest('button')!.className).toContain('border');
  });

  it('is not offered without its right, nor on one\'s own loan', async () => {
    const without = await setup({ codes: EVERY });
    await screen.findByRole('button', { name: 'Early settlement' });
    expect(screen.queryByRole('button', { name: 'Forgive the rest' })).toBeNull();
    without.unmount();
    await setup({ prepare: ({ loans, long }) => void (loans.meEmployeeId = long.employee_id) });
    await screen.findByText(/^This is your own loan/);
    expect(screen.queryByRole('button', { name: 'Forgive the rest' })).toBeNull();
  });

  it('waits for an approved early payment, and says what to do with it', async () => {
    const api = await setup();
    const signedIn = api.loans.meEmployeeId;
    api.loans.meEmployeeId = api.long.employee_id;
    await loansApi.requestChange(api.client, api.long.id, { kind: 'SETTLE' });
    api.loans.meEmployeeId = signedIn;
    decideChange(api.loans, api.loans.changes[0]!.id, true);
    // The page does not know of it yet: the server refuses.
    const { dialog, press, write } = await dialogOf(api);
    await write();
    await press();
    expect(await dialog.findByText(/^The employee has an approved early-payment request.*Record the payment or close the request first\.$/)).toBeInTheDocument();
    await waitFor(() => expect(dialog.getByRole('button', { name: 'Forgive it for good' })).toBeDisabled());
    expect(dialog.queryByText(/so the payment was not recorded/)).toBeNull();
    expect(dialog.getAllByText(/^The employee has an approved/)).toHaveLength(1);
  });
});

describe('a forgiving whose answer never came', () => {
  it('is looked up, and was done once', async () => {
    const api = await setup({ lost: posts('/forgive') });
    const { press, write } = await dialogOf(api);
    await write();
    await press();
    expect(await screen.findByText(/^9,000\.00 SAR was forgiven and the loan is closed/)).toBeInTheDocument();
    expect(api.loans.events.get(api.long.id)!.filter(({ kind }) => kind === 'FORGIVEN')).toHaveLength(1);
  });

  it('left without knowing, the next dialog only looks', async () => {
    let blind = false;
    const api = await setup({ lost: (request) => posts('/forgive')(request) && (blind = true), extra: [http.get('*/v1/loans/:id', () => (blind ? HttpResponse.error() : undefined))] });
    const { dialog, press, write } = await dialogOf(api);
    await write();
    await press();
    await dialog.findByRole('button', { name: LOOK });
    await api.user.click(dialog.getByRole('button', { name: 'Do not forgive' }));
    await api.user.click(await screen.findByRole('button', { name: 'Forgive the rest' }));
    const again = within(await screen.findByRole('dialog', { name: 'Forgive what is left of the loan' }));
    blind = false;
    await api.user.click(again.getByRole('button', { name: LOOK }));
    expect(await screen.findByText(/^9,000\.00 SAR was forgiven and the loan is closed/)).toBeInTheDocument();
    expect(api.sent).toHaveLength(1);
  });

  /** Forgiven, and neither the answer nor the loan can be read; `back` ends that. */
  async function inDoubt() {
    let blind = false;
    const api = await setup({ lost: (request) => posts('/forgive')(request) && (blind = true), extra: [http.get('*/v1/loans/:id', () => (blind ? HttpResponse.error() : undefined))] });
    const { dialog, press, write } = await dialogOf(api);
    await write();
    await press();
    await dialog.findByRole('button', { name: LOOK });
    return { api, dialog, write, back: () => void (blind = false) };
  }

  it('another reason is written before it is looked up: the first counts, and that is said before and after (q1050-1)', async () => {
    const { api, dialog, write, back } = await inDoubt();
    expect(dialog.getByText(/^If what you sent first was recorded, its reason stays/)).toBeInTheDocument();
    await write(' And more.');
    back();
    await api.user.click(dialog.getByRole('button', { name: LOOK }));
    expect(await screen.findByText(/The recorded reason is not the one you wrote here, and yours was not saved\..*calculate that run again\.$/)).toBeInTheDocument();
  });

  it('closed without an answer, the loan itself says that it was forgiven and which run to calculate again, until it is read (q1050-4)', async () => {
    const { api, dialog, back } = await inDoubt();
    back();
    await api.user.click(dialog.getByRole('button', { name: 'Do not forgive' }));
    expect(await screen.findByText(/^9,000\.00 SAR of this loan is forgiven: by what you sent first, or by somebody else meanwhile\..*calculate that run again\.$/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Forgive the rest' })).toBeNull();
    await api.user.click(screen.getByRole('button', { name: 'Understood' }));
    expect(screen.queryByText(/SAR of this loan is forgiven/)).toBeNull();
    api.unmount();
    api.show();
    await screen.findByText(/^What was left was forgiven/);
    expect(screen.queryByText(/SAR of this loan is forgiven/)).toBeNull();
  });

  it('goes again with its key; with another reason after it arrived late, the first reason stands and that is said', async () => {
    let down = true;
    const api = await setup({ extra: [http.post('*/v1/loans/:id/forgive', () => (down ? HttpResponse.error() : undefined))] });
    const { dialog, press, write } = await dialogOf(api);
    await write();
    await press();
    await dialog.findByText(/we checked that nothing was recorded/);
    down = false;
    await loansApi.forgive(api.client, api.long.id, api.sent[0]!);
    await write(' And more.');
    await press();
    const said = await screen.findByText(/^9,000\.00 SAR of this loan is forgiven: by what you sent first, or by somebody else meanwhile\. The recorded reason is not the one you wrote here, and yours was not saved\./);
    expect(said.closest('[class*="warning"]')).not.toBeNull();
    expect(new Set(api.sent.map(({ idempotency_key }) => idempotency_key)).size).toBe(1);
    expect(api.loans.events.get(api.long.id)!.filter(({ kind }) => kind === 'FORGIVEN').map(({ reason }) => reason)).toEqual([REASON]);
  });
});

it('several installments of one month are counted, not called one (q1050-5)', async () => {
  const api = await setup({ prepare: ({ long }) => { const left = long.installments.filter(({ status }) => status === 'SCHEDULED'); for (const row of left) row.due_month = left[0]!.due_month; } });
  await loansApi.forgive(api.client, api.long.id, { reason: REASON, schedule_version: 1 });
  api.unmount();
  api.show();
  expect(await screen.findByText(/^What was left was forgiven: 9,000\.00 SAR, 18 installments of /)).toBeInTheDocument();
});

describe('a forgiven loan beside the others', () => {
  const forgiven = async () => {
    const api = mockApi([], HR);
    await loansApi.forgive(api.client, api.db.loans[0]!.id, { reason: REASON, schedule_version: 1 });
    return api;
  };

  it('the list has it as its own stage, its amount beside what was repaid, and the total apart', async () => {
    const api = await forgiven();
    const { user } = renderScreen(<LoansPage />, { client: api.client, permissions: FORGIVES, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Forgiven' }));
    const table = within(await screen.findByRole('table'));
    await waitFor(() => expect(table.getAllByRole('row')).toHaveLength(4));
    const [, row, , total] = table.getAllByRole('row');
    expect(row).toHaveTextContent(/50% repaid.*Forgiven 6,000\.00/);
    expect(total).toHaveTextContent(/Total forgiven.*Not paid.*6,000\.00/);
  });

  it('the employee reads the amount, the day and the reason, and not who did it', async () => {
    const api = await forgiven();
    api.db.meEmployeeId = api.db.loans[0]!.employee_id;
    renderScreen(<LoanPage id={api.db.loans[0]!.id} />, { client: api.client, permissions: grantedPermissions([PERMISSION.loansRequest]), locale: 'en' });
    expect(await screen.findByText(/^What was left was forgiven: 6,000\.00 SAR/)).toBeInTheDocument();
    expect(screen.getByText(/The family lost its home\./)).toBeInTheDocument();
    expect(document.body.textContent).not.toMatch(/(stage|via|timeline|forgiven|state)\.[a-zA-Z_]+|FORGIVEN/);
  });

  it('in his file it is done from the drawer, by who holds only this right too', async () => {
    const api = await setupRun();
    const person = api.people.employees[2]!;
    const { user } = renderScreen(<EmployeeLoans person={{ ...person, active: true }} />, { client: api.client, permissions: grantedPermissions([PERMISSION.employeeRead, PERMISSION.loansRead, PERMISSION.loansForgive]), locale: 'en' });
    await screen.findByRole('table', { name: /^Loans of/ });
    expect(screen.queryByText(/do not have the right to manage loans/)).toBeNull();
    const row = document.querySelector<HTMLElement>(`tr[data-loan="${api.long.id}"]`)!;
    await user.click(within(row).getByRole('button'));
    await user.click(await screen.findByRole('button', { name: 'Forgive the rest' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'Forgive what is left of the loan' }));
    await user.type(dialog.getByLabelText(/^Reason/), REASON);
    await user.click(dialog.getByRole('button', { name: 'Forgive it for good' }));
    await waitFor(() => expect(screen.getAllByRole('status').map((node) => node.textContent).join()).toMatch(/9,000\.00.*was forgiven and the loan is closed/));
    expect(row).toHaveTextContent(/3,000\.00.*Forgiven 9,000\.00/);
    await user.click(screen.getByRole('tab', { name: 'Schedule' }));
    expect(document.querySelector(`tr[data-month="${at(3)}"]`)).toHaveTextContent(/Forgiven/);
  });
});
