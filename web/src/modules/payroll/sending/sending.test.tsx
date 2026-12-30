import { todayCivilDate } from '@datropix/date-utils';
import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type { UserEvent } from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { addPayGroup, placeInGroup, runGroupFields } from '@/mocks/payGroupsMock';
import { approveRun, createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { createAttendanceMock } from '@/mocks/runAttendanceMock';
import { monthOf, shiftMonth } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import type { ApprovalRequest } from '@/modules/approvals/approvalsTypes';
import { PayrollApprovalDetails } from '../PayrollApprovalDetails';
import { PayrollRunPage } from '../PayrollRunPage';
import { payrollApi } from '../payrollApi';
import type { RunEntryInput } from '../payrollTypes';
import { CourtDecisionsSection } from './CourtDecisions';
import { SendingStopsLine, useSendingStops } from './SendingStops';
import { restOf } from './sendingModel';
import { closePanel, openNotes, openAttendance } from '../run/runPageTestKit';

// The run cannot be sent while the law does not allow what it does to somebody (T-0229).
vi.setConfig({ testTimeout: 40_000 });

const READ = [PERMISSION.employeeRead, PERMISSION.payrollRunRead, PERMISSION.payrollRunLock, PERMISSION.eosManage];
const ALL = grantedPermissions([...READ, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts]);
const MONTH = monthOf(todayCivilDate());
const today = todayCivilDate();

async function setup({ extra = [] }: { extra?: RequestHandler[] } = {}) {
  const people = createPeopleDb({ count: 8 });
  const db = createPayrollDb({ people });
  const run = db.runs.find((candidate) => candidate.month === MONTH)!;
  // Not the first one: he is the signed-in user.
  const person = people.employees.filter((one) => one.legal_entity_id === run.legal_entity_id && one.status === 'ACTIVE' && one.id !== people.employees[0]!.id)[0]!;
  const client = createMockApiClient([...extra, ...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  await payrollApi.calculate(client, run.id);
  const slip = () => db.payslips.get(run.id)!.find((one) => one.employee_id === person.id)!;
  const api = {
    db, run, client, person, slip,
    calculate: () => payrollApi.calculate(client, run.id),
    /** A typed deduction that takes `over` halalas more than half, whatever else is deducted. */
    async tooMuch(over = 10_000, code = 'PHONE_BILL') {
      const amount = Math.floor(slip().gross_amount / 2) - slip().deduction_amount + over;
      await payrollApi.addEntry(client, run.id, { employee_id: person.id, kind: 'DEDUCTION', code, amount, note: 'n' });
      await api.calculate();
      return amount;
    },
    typed: () => db.entries.filter((one) => one.employee_id === person.id),
    show: (permissions = ALL) => renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions, locale: 'en' }),
  };
  return api;
}

const STOPPED = 'The run cannot be sent for approval yet.';
const STOPS = { name: 'Who stops the run from being sent' };
/** The panel with the people who stop the run, opened from its line. The first look of a slow machine gets more time. */
const stops = async (user: UserEvent) => {
  if (!screen.queryByRole('dialog', STOPS)) {
    await screen.findByText(STOPPED, {}, { timeout: 10_000 });
    await user.click(screen.getByRole('button', { name: 'Show employees' }));
  }
  return screen.findByRole('dialog', STOPS);
};
const nothingStops = () => waitFor(() => expect(screen.queryByText(STOPPED)).toBeNull());
/** The panel of what was left half-way, opened from its line. */
const unfinished = async (user: UserEvent) => {
  await user.click(await screen.findByRole('button', { name: 'Finish or take back' }, { timeout: 10_000 }));
  return screen.findByRole('dialog', { name: 'Unfinished splits and moves' });
};
const sendButton = () => screen.findByRole('button', { name: 'Send run for approval' });

beforeEach(() => window.history.replaceState(null, '', '/'));

describe('more than half of the wage', () => {
  it('names him, how much is too much, and does not ask to send', async () => {
    const api = await setup();
    await api.tooMuch(12_345);
    const { user } = api.show();
    expect(await screen.findByText(/^1 employee stops the run from being sent/, {}, { timeout: 10_000 })).toBeVisible();
    const panel = await stops(user);
    expect(within(panel).getByText(api.person.full_name_en!)).toBeVisible();
    expect(within(panel).getByText('123.45')).toBeVisible();
    await closePanel(user);
    await user.click(await sendButton());
    const refused = (await screen.findByText('The run was not sent for approval.')).closest('[role="alert"]');
    await waitFor(() => expect(refused).toHaveFocus());
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(api.run.status).toBe('CALCULATED');
  });

  it('"was not sent" is said only after a refusal, and goes with its reason', async () => {
    const api = await setup();
    await api.tooMuch();
    const NOT_SENT = 'The run was not sent for approval.';
    const { user } = api.show();
    // First look: it cannot be sent yet, but nobody tried.
    expect(await screen.findByText(STOPPED, {}, { timeout: 10_000 })).toBeVisible();
    expect(screen.queryByText(NOT_SENT)).toBeNull();
    await user.click(await sendButton());
    expect(await screen.findByText(NOT_SENT)).toBeVisible();
    // Repaired elsewhere: the next press asks again, finds nobody, and goes on to the question.
    const typed = api.typed()[0]!;
    api.db.entries.splice(api.db.entries.indexOf(typed), 1);
    await api.calculate();
    await user.click(await sendButton());
    await screen.findByRole('dialog');
    await user.keyboard('{Escape}');
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(screen.queryByText(NOT_SENT)).toBeNull();
  });

  it('a new reason after the old one is gone was not refused yet', async () => {
    const api = await setup();
    await api.tooMuch();
    const found = (await payrollApi.sendingStops(api.client, api.run.id)).data!;
    let items = found.items;
    const client = createMockApiClient([http.get('*/v1/payroll/runs/:run/sending-stops', () => HttpResponse.json({ ...found, items }))]);
    const Probe = () => {
      const loaded = useSendingStops(api.run);
      return (
        <>
          <SendingStopsLine stops={loaded} run={api.run} onOpen={() => {}} />
          <button type="button" onClick={() => loaded.refuse('send', api.run.calculated_at)}>refuse</button>
          <button type="button" onClick={() => void loaded.refresh()}>read</button>
        </>
      );
    };
    const { user } = renderScreen(<Probe />, { client, permissions: ALL, locale: 'en' });
    await screen.findByText(STOPPED);
    await user.click(screen.getByRole('button', { name: 'refuse' }));
    expect(screen.getByText('The run was not sent for approval.')).toBeVisible();
    items = [];
    await user.click(screen.getByRole('button', { name: 'read' }));
    await waitFor(() => expect(screen.queryByText('The run was not sent for approval.')).toBeNull());
    items = found.items;
    await user.click(screen.getByRole('button', { name: 'read' }));
    expect(await screen.findByText(STOPPED)).toBeVisible();
    expect(screen.queryByText('The run was not sent for approval.')).toBeNull();
  });

  it('a part stays, the rest goes to the next month; then the run can be sent', async () => {
    const api = await setup();
    const amount = await api.tooMuch(10_000);
    const { user } = api.show();
    await user.click(within(await stops(user)).getByRole('button', { name: /^Split or move/ }));
    const dialog = await screen.findByRole('dialog', { name: /^Split or move/ });
    expect(within(dialog).getByLabelText(/What stays in this month/)).toHaveValue(((amount - 10_000) / 100).toFixed(2));
    // No later month yet: it is created by its own button, not by saving.
    expect(within(dialog).queryByRole('button', { name: 'Split the entry' })).toBeNull();
    await user.click(await within(dialog).findByRole('button', { name: /^Create/ }));
    await user.click(await within(dialog).findByRole('button', { name: 'Split the entry' }));
    expect(await screen.findByText(/was split, and the rest is in/)).toBeVisible();
    const next = api.db.runs.find((one) => one.month === shiftMonth(MONTH, 1) && one.legal_entity_id === api.run.legal_entity_id)!;
    expect(api.typed().map((one) => [one.run_id, one.amount])).toEqual([
      [api.run.id, amount - 10_000],
      [next.id, 10_000],
    ]);
    expect(within(await stops(user)).getByText(/Recalculate the run to see who is left/)).toBeVisible();
    await closePanel(user);
    await user.click(screen.getAllByRole('button', { name: /[Rr]ecalculate/ })[0]!);
    await nothingStops();
    await user.click(await sendButton());
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Yes, send for approval' }));
    await waitFor(() => expect(api.run.status).toBe('REVIEWED'));
  });

  it('the next month is created for the group of this run, not for the main one (q988-1)', async () => {
    const api = await setup();
    await api.tooMuch(10_000);
    const group = addPayGroup(api.db, { legal_entity_id: api.run.legal_entity_id, name_ar: 'عمال المصنع', name_en: 'Factory workers' });
    // The run and everybody it pays belong to the other group.
    Object.assign(api.run, runGroupFields(api.db, api.run.legal_entity_id, group));
    for (const { employee_id: id } of api.db.payslips.get(api.run.id)!) placeInGroup(api.db, id, group, MONTH);
    const { user } = api.show();
    await user.click(within(await stops(user)).getByRole('button', { name: /^Split or move/ }));
    const dialog = within(await screen.findByRole('dialog', { name: /^Split or move/ }));
    await user.click(await dialog.findByRole('button', { name: /^Create/ }));
    await user.click(await dialog.findByRole('button', { name: 'Split the entry' }));
    expect(await screen.findByText(/was split, and the rest is in/)).toBeVisible();
    const made = api.db.runs.filter((one) => one.month === shiftMonth(MONTH, 1) && one.legal_entity_id === api.run.legal_entity_id);
    expect(made.map((one) => one.pay_group_id)).toEqual([group.id]);
  });

  it('a group with a month never run says which month comes first, and creates nothing', async () => {
    const api = await setup();
    await api.tooMuch(10_000);
    const group = addPayGroup(api.db, { legal_entity_id: api.run.legal_entity_id, name_ar: 'عمال المصنع' });
    Object.assign(api.run, runGroupFields(api.db, api.run.legal_entity_id, group));
    placeInGroup(api.db, api.person.id, group, shiftMonth(MONTH, -2));
    const { user } = api.show();
    await user.click(within(await stops(user)).getByRole('button', { name: /^Split or move/ }));
    const dialog = within(await screen.findByRole('dialog', { name: /^Split or move/ }));
    const before = api.db.runs.length;
    await user.click(await dialog.findByRole('button', { name: /^Create/ }));
    expect(await dialog.findByRole('alert')).toHaveTextContent(/^The run was not created: the group has employees in .+ without a run of that month\./);
    expect(api.db.runs).toHaveLength(before);
  });

  it('a refused new run says that the run was not created, nothing about amounts', async () => {
    const api = await setup({ extra: [http.post('*/v1/payroll/pay-groups/:id/runs', () => HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: 'r', details: [] } }, { status: 403 }))] });
    await api.tooMuch(10_000);
    const { user } = api.show();
    await user.click(within(await stops(user)).getByRole('button', { name: /^Split or move/ }));
    const dialog = within(await screen.findByRole('dialog', { name: /^Split or move/ }));
    await user.click(await dialog.findByRole('button', { name: /^Create/ }));
    expect(await dialog.findByText('The run was not created: you may not create a run for this group.')).toBeVisible();
  });

  it('the second step fails: it says so, and finishing does not enter the rest twice', async () => {
    let broken = true;
    const api = await setup({ extra: [http.patch('*/v1/payroll/runs/:run/entries/:entry', () => (broken ? HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: 'r', details: [] } }, { status: 500 }) : undefined))] });
    const amount = await api.tooMuch();
    await payrollApi.createRun(api.client, { legal_entity_id: api.run.legal_entity_id, month: shiftMonth(MONTH, 1) });
    const { user } = api.show();
    await user.click(within(await stops(user)).getByRole('button', { name: /^Split or move/ }));
    const dialog = await screen.findByRole('dialog', { name: /^Split or move/ });
    await user.click(await within(dialog).findByRole('button', { name: 'Split the entry' }));
    expect(await within(dialog).findByText(/the entry here is still whole/)).toBeVisible();
    expect(api.typed().map((one) => one.amount)).toEqual([amount, 10_000]);
    broken = false;
    await user.click(within(dialog).getByRole('button', { name: 'Finish' }));
    await waitFor(() => expect(api.typed().map((one) => one.amount)).toEqual([amount - 10_000, 10_000]));
  });

  it('the first step saved but its answer lost: after closing, the page finds it and finishes it once (q546-1)', async () => {
    let lose = false;
    const lost = http.post('*/v1/payroll/runs/:run/entries', async ({ request, params }) => {
      if (!lose || params.run === api.run.id) return undefined;
      lose = false;
      // Saved on the server; the answer never arrives.
      await payrollApi.addEntry(api.client, String(params.run), (await request.json()) as RunEntryInput);
      return HttpResponse.error();
    });
    // The handler runs only after the page is shown, when `api` is set.
    const api = await setup({ extra: [lost] });
    const amount = await api.tooMuch();
    await payrollApi.createRun(api.client, { legal_entity_id: api.run.legal_entity_id, month: shiftMonth(MONTH, 1) });
    const { user } = api.show();
    await user.click(within(await stops(user)).getByRole('button', { name: /^Split or move/ }));
    const dialog = await screen.findByRole('dialog', { name: /^Split or move/ });
    lose = true;
    await user.click(await within(dialog).findByRole('button', { name: 'Split the entry' }));
    expect(await within(dialog).findByRole('alert')).toBeVisible();
    await user.click(within(dialog).getByRole('button', { name: 'Cancel' }));
    // Both months hold it now; the page says so although the dialog never knew.
    await screen.findByText('A split or move was not finished', {}, { timeout: 10_000 });
    expect(within(await stops(user)).queryByRole('button', { name: /^Split or move/ })).toBeNull();
    await closePanel(user);
    const half = await unfinished(user);
    expect(within(half).getByText(/100\.00 SAR was entered in .*, and the entry here is still/)).toBeVisible();
    await user.click(within(half).getByRole('button', { name: /^Finish or take back/ }));
    const resume = await screen.findByRole('dialog', { name: /^Split or move/ });
    expect(within(resume).getByRole('radio', { name: /^Finish: .* stays here$/ })).toBeChecked();
    await user.click(within(resume).getByRole('button', { name: 'Finish' }));
    await waitFor(() => expect(api.typed().map((one) => one.amount)).toEqual([amount - 10_000, 10_000]));
    expect(await screen.findByText(/was split, and the rest is in/)).toBeVisible();
    // The entry here names where its rest went: nothing is left half-way.
    await waitFor(() => expect(screen.queryByText(/, and the entry here is still/)).toBeNull());
  });

  it('a rest whose own split is not finished cannot be split or moved again: the earlier month is named, nothing is entered', async () => {
    const api = await setup();
    const amount = await api.tooMuch();
    const here = api.typed()[0]!;
    // This month's entry was not lowered: the whole amount is here and again, as its "rest", in the next month.
    const next = (await payrollApi.createRun(api.client, { legal_entity_id: api.run.legal_entity_id, month: shiftMonth(MONTH, 1) })).data!;
    await payrollApi.createRun(api.client, { legal_entity_id: api.run.legal_entity_id, month: shiftMonth(MONTH, 2) });
    await payrollApi.addEntry(api.client, next.id, restOf(here, 0, `from ${MONTH}`));
    await payrollApi.calculate(api.client, next.id);
    const before = api.typed().map((one) => [one.run_id, one.amount]);
    const { user } = renderScreen(<PayrollRunPage runId={next.id} />, { client: api.client, permissions: ALL, locale: 'en' });
    await user.click(within(await stops(user)).getByRole('button', { name: /^Split or move/ }));
    const dialog = await screen.findByRole('dialog', { name: /^Split or move/ });
    await user.click(await within(dialog).findByRole('button', { name: /^(Split|Move) the entry$/ }));
    expect(await within(dialog).findByText(/is the rest of a split or move from .* that was not finished/)).toBeVisible();
    expect(api.typed().map((one) => [one.run_id, one.amount])).toEqual(before);
    expect(before).toEqual([[api.run.id, amount], [next.id, amount]]);
  });

  it('found again when the page is opened later, and the rest can be taken back instead', async () => {
    const api = await setup();
    const amount = await api.tooMuch();
    const next = (await payrollApi.createRun(api.client, { legal_entity_id: api.run.legal_entity_id, month: shiftMonth(MONTH, 1) })).data!;
    const here = api.typed()[0]!;
    await payrollApi.addEntry(api.client, next.id, { ...restOf(here, amount - 10_000, `from ${MONTH}`) });
    const { user } = api.show();
    const half = await unfinished(user);
    await user.click(within(half).getByRole('button', { name: /^Finish or take back/ }));
    const resume = await screen.findByRole('dialog', { name: /^Split or move/ });
    await user.click(within(resume).getByRole('radio', { name: /^Take back what was entered in/ }));
    await user.click(within(resume).getByRole('button', { name: 'Take the rest back' }));
    await waitFor(() => expect(api.typed().map((one) => [one.run_id, one.amount])).toEqual([[api.run.id, amount]]));
    expect(await screen.findByText(/The rest was deleted from .*; “.*” stays whole here\./)).toBeVisible();
  });

  it('"Finish" after somebody changed the entry: refused, the new amount shown, finished only when asked again (q546-2)', async () => {
    let broken = true;
    const api = await setup({ extra: [http.patch('*/v1/payroll/runs/:run/entries/:entry', () => (broken ? HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: 'r', details: [] } }, { status: 500 }) : undefined))] });
    const amount = await api.tooMuch();
    await payrollApi.createRun(api.client, { legal_entity_id: api.run.legal_entity_id, month: shiftMonth(MONTH, 1) });
    const { user } = api.show();
    await user.click(within(await stops(user)).getByRole('button', { name: /^Split or move/ }));
    const dialog = await screen.findByRole('dialog', { name: /^Split or move/ });
    await user.click(await within(dialog).findByRole('button', { name: 'Split the entry' }));
    expect(await within(dialog).findByText(/the entry here is still whole/)).toBeVisible();
    broken = false;
    // Somebody else lowers the entry here meanwhile.
    const here = api.typed()[0]!;
    await payrollApi.updateEntry(api.client, api.run.id, here.id, { amount: 50_000, expected_version: here.version ?? 0 });
    await user.click(within(dialog).getByRole('button', { name: 'Finish' }));
    expect(await within(dialog).findByText(/Somebody changed this entry meanwhile; it is now 500\.00 SAR\. Nothing was saved\./, undefined, { timeout: 10_000 })).toBeVisible();
    expect(api.typed().map((one) => one.amount)).toEqual([50_000, 10_000]);
    await user.click(within(dialog).getByRole('button', { name: 'Use the new amount' }));
    expect(within(dialog).getByText(/Press “Finish” to make it 400\.00 SAR\./)).toBeVisible();
    await user.click(within(dialog).getByRole('button', { name: 'Finish' }));
    await waitFor(() => expect(api.typed().map((one) => one.amount)).toEqual([40_000, 10_000]));
    expect(amount).toBeGreaterThan(50_000);
  });

  it('a court decision lifts the limit for him', async () => {
    const api = await setup();
    await api.tooMuch();
    const { user } = api.show();
    await user.click(within(await stops(user)).getByRole('button', { name: /^Record a court decision/ }));
    const dialog = await screen.findByRole('dialog', { name: /court decision/i });
    await user.click(within(dialog).getByRole('radio', { name: 'A share of the wage due' }));
    await user.type(within(dialog).getByLabelText(/^Number of the decision/), '44/1');
    await user.type(within(dialog).getByLabelText(/^Date of the decision/), today);
    await user.type(within(dialog).getByLabelText(/^Share of the wage due/), '75');
    await user.click(within(dialog).getByRole('button', { name: 'Record the decision' }));
    expect(await screen.findByText('The decision is recorded.')).toBeVisible();
    await nothingStops();
    expect(api.db.law.decisions[0]).toMatchObject({ share_bp: 7500, month_amount: null });
    // Nobody is stopped, and whoever sends or approves it still reads from whom more than half is taken.
    await closePanel(user);
    const notes = await openNotes(user);
    expect(await notes.findByText(/by a recorded court decision$/)).toBeVisible();
    expect(notes.getByText(/Date of the decision: /)).toBeVisible();
    await closePanel(user);
    await user.click(await sendButton());
    expect(within(await screen.findByRole('dialog')).getByText(/by a recorded court decision$/)).toBeVisible();
  });

  it('who may not change the run reads it without buttons', async () => {
    const api = await setup();
    await api.tooMuch();
    const { user } = api.show(grantedPermissions(READ));
    const region = await stops(user);
    expect(within(region).getAllByRole('button')).toEqual([within(region).getByRole('button', { name: 'Close' })]);
    expect(within(region).getByText(/Somebody who may change the amounts in the run table repairs these/)).toBeVisible();
  });
});

describe('the lock', () => {
  it('a decision ended after the approval: not locked, open again, and who', async () => {
    const api = await setup();
    await payrollApi.addCourtDecision(api.client, api.person.id, { reference: '1', decided_on: today, share_bp: 9000 });
    await api.tooMuch();
    await payrollApi.review(api.client, api.run.id);
    approveRun(api.db, api.run.id);
    await payrollApi.endCourtDecision(api.client, api.db.law.decisions[0]!.id);
    const { user } = api.show();
    await user.click(await screen.findByRole('button', { name: 'Lock run' }));
    const asked = within(await screen.findByRole('dialog'));
    expect(await asked.findByText(/The decision was ended after the run was sent/)).toBeVisible();
    await user.click(asked.getByRole('button', { name: 'Yes, lock the run' }));
    await screen.findByText(/^The run was not locked/);
    await user.click(screen.getByRole('button', { name: 'Show employees' }));
    const region = await screen.findByRole('dialog', { name: /^The run was not locked/ });
    expect(await within(region).findByText(/no court decision in force allows it any more/)).toBeVisible();
    expect(api.run.status).toBe('CALCULATED');
  });
});

describe('whoever approves the run', () => {
  it('reads how many are above half by a court decision, and who; without access to pay the count alone', async () => {
    const api = await setup();
    await payrollApi.addCourtDecision(api.client, api.person.id, { reference: '44/1', decided_on: today, share_bp: 9000 });
    await api.tooMuch(10_000);
    await payrollApi.review(api.client, api.run.id);
    const { month, employee_count, gross_total, deduction_total, net_total } = api.run;
    const request = {
      id: api.run.approval_request_id,
      entity_ref: api.run.id,
      request_type_code: 'payroll_run',
      status: 'PENDING',
      facts: { month, employee_count, gross_total, deduction_total, net_total, above_half_count: 1, above_half_total: 10_000 },
    } as unknown as ApprovalRequest;
    const first = renderScreen(<PayrollApprovalDetails request={request} />, { client: api.client, permissions: ALL, locale: 'en' });
    expect(await screen.findByText('Total above the half')).toBeVisible();
    const name = await screen.findByText(api.person.full_name_en!);
    expect(name.closest('li')).toHaveTextContent(/above it 100\.00/);
    // The number of the judgment is for payroll staff only.
    expect(screen.queryByText(/44\/1/)).toBeNull();
    first.unmount();
    const counted = { month, employee_count, above_half_count: 1 };
    renderScreen(<PayrollApprovalDetails request={{ ...request, facts: counted } as unknown as ApprovalRequest} />, { client: api.client, permissions: grantedPermissions([]), locale: 'en' });
    expect((await screen.findByText('Employees deducted above half by a court decision')).nextElementSibling).toHaveTextContent('1');
    expect(screen.queryByText('Total above the half')).toBeNull();
    expect(screen.queryByText(api.person.full_name_en!)).toBeNull();
  });
});

describe('written consent', () => {
  it('money overpaid before: the date of his consent to exactly this amount', async () => {
    const api = await setup();
    await payrollApi.addEntry(api.client, api.run.id, { employee_id: api.person.id, kind: 'DEDUCTION', code: 'PRIOR_OVERPAYMENT', amount: 5_000, note: 'n' });
    await api.calculate();
    const { user } = api.show();
    await user.click(within(await stops(user)).getByRole('button', { name: /^Record the consent date/ }));
    const dialog = await screen.findByRole('dialog', { name: /consent/i });
    expect(within(dialog).getByText('50.00')).toBeVisible();
    await user.click(within(dialog).getByRole('button', { name: 'Save the date' }));
    expect(api.typed()[0]!.consent_on).toBeUndefined();
    await user.type(within(dialog).getByLabelText(/^Date of his written consent/), today);
    await user.click(within(dialog).getByRole('button', { name: 'Save the date' }));
    await nothingStops();
    expect(api.typed()[0]).toMatchObject({ amount: 5_000, consent_on: today });
  });

  it('an attendance difference waits and stops nothing; with the date it is taken by the next calculation', async () => {
    const api = await setup();
    api.db.attendance = createAttendanceMock({ source: 'CONFIRMED_SHEET', sheet: () => ({ version_no: 1, confirmed_at: '2026-12-02T08:00:00Z', confirmed_by: null }) });
    api.db.attendance.differences.set(api.person.id, [{ month: shiftMonth(MONTH, -1), amount: -20_000 }]);
    await api.calculate();
    const { user } = api.show();
    // Named before sending too: it changes what is paid.
    await user.click(await sendButton());
    expect(await within(await screen.findByRole('dialog')).findByText(/1 attendance difference against an employee is not taken/)).toBeVisible();
    await closePanel(user);
    const attendance = await openAttendance(user);
    expect(await attendance.findByText(/1 attendance difference against an employee is not taken/)).toBeVisible();
    expect(attendance.getByText(/This does not stop the run from being sent/)).toBeVisible();
    expect(screen.queryByText(STOPPED)).toBeNull();
    await user.click(screen.getByRole('button', { name: /^Record the consent date/ }));
    const dialog = await screen.findByRole('dialog', { name: /consent/i });
    await user.type(within(dialog).getByLabelText(/^Date of his written consent/), today);
    await user.click(within(dialog).getByRole('button', { name: 'Save the date' }));
    expect(await screen.findByText('The consent date is recorded. Recalculate the run.')).toBeVisible();
    expect([...api.db.law.consents]).toEqual([[`${api.person.id}|${shiftMonth(MONTH, -1)}|-20000`, today]]);
    await api.calculate();
    expect(api.slip().lines.some((line) => line.code.startsWith('ATTENDANCE_DIFFERENCE') && line.amount === 20_000)).toBe(true);
  });
});

describe('a contract that ended', () => {
  it('renew or his last day; for a non-Saudi Art. 37 is named and nothing is advised', async () => {
    const api = await setup();
    api.db.law.ended.set(api.person.id, { on: '2026-10-31', article_37: true });
    const { user } = api.show();
    const region = await stops(user);
    expect(within(region).getByText(/His last contract ended on/)).toBeVisible();
    expect(within(region).getByRole('link', { name: 'Open the contracts' })).toHaveAttribute('href', `/people/employees/${api.person.id}?tab=contract`);
    expect(within(region).getByRole('link', { name: 'Open end of service' })).toHaveAttribute('href', `/eos/new?employee=${api.person.id}`);
    expect(within(region).getByText(/Art\. 37.*the decision is yours/)).toBeVisible();
  });
});

describe('court decisions in the employee file', () => {
  it('lists them, ends one after saying what follows, and refuses a second one in force', async () => {
    const api = await setup();
    const { user } = renderScreen(<CourtDecisionsSection employeeId={api.person.id} name="X" />, { client: api.client, permissions: ALL, locale: 'en' });
    expect(await screen.findByText('No decision is recorded.')).toBeVisible();
    await user.click(screen.getByRole('button', { name: 'Record a court decision' }));
    const dialog = await screen.findByRole('dialog');
    await user.type(within(dialog).getByLabelText(/^Number of the decision/), '7');
    await user.type(within(dialog).getByLabelText(/^Date of the decision/), today);
    await user.type(within(dialog).getByLabelText(/^Amount a month/), '3000');
    // Somebody else was faster.
    await payrollApi.addCourtDecision(api.client, api.person.id, { reference: '6', decided_on: today, month_amount: 100 });
    await user.click(within(dialog).getByRole('button', { name: 'Record the decision' }));
    expect(await within(dialog).findByRole('alert')).toHaveTextContent(/has a decision in force\. End it first/);
    await user.click(within(dialog).getByRole('button', { name: 'Cancel' }));
    expect(api.db.law.decisions).toHaveLength(1);
  });

  it('ending it goes back to half in every run that is not locked', async () => {
    const api = await setup();
    await payrollApi.addCourtDecision(api.client, api.person.id, { reference: '6', decided_on: today, month_amount: 300_000 });
    const { user } = renderScreen(<CourtDecisionsSection employeeId={api.person.id} name="X" />, { client: api.client, permissions: ALL, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'End the decision' }));
    const dialog = await screen.findByRole('dialog');
    expect(within(dialog).getByText(/also an approved one/)).toBeVisible();
    await user.click(within(dialog).getByRole('button', { name: 'Yes, end it' }));
    expect(await screen.findByText('The decision has ended.')).toBeVisible();
    expect(await screen.findByText(/^Ended on/)).toBeVisible();
  });

  it('his own salary: somebody else records it', async () => {
    const api = await setup();
    const me = api.db.people.employees[0]!;
    const { user } = renderScreen(<CourtDecisionsSection employeeId={me.id} name="X" />, { client: api.client, permissions: ALL, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Record a court decision' }));
    const dialog = await screen.findByRole('dialog');
    await user.type(within(dialog).getByLabelText(/^Number of the decision/), '7');
    await user.type(within(dialog).getByLabelText(/^Date of the decision/), today);
    await user.type(within(dialog).getByLabelText(/^Amount a month/), '3000');
    await user.click(within(dialog).getByRole('button', { name: 'Record the decision' }));
    expect(await within(dialog).findByRole('alert')).toHaveTextContent(/This is your own salary/);
  });
});
