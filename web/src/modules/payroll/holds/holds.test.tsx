import { todayCivilDate } from '@datropix/date-utils';
import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { holdsOf } from '@/mocks/salaryHoldsMock';
import { monthOf, shiftMonth } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { PayslipPage } from '../PayslipPage';
import { payrollApi } from '../payrollApi';
import { formatSar } from '../payrollModel';
import { holdsApi } from './holdsApi';
import type { SalaryHoldInput } from './holdsModel';
import { SalaryHoldsSection } from './SalaryHolds';

// Court-order salary holds in the employee's Pay tab (T-0244 S7), against the mock of holds.rs.
vi.setConfig({ testTimeout: 30_000 });

const READ = [PERMISSION.employeeRead, PERMISSION.payrollRunRead];
const ALL = grantedPermissions([...READ, PERMISSION.payrollRunManage]);
const MONTH = monthOf(todayCivilDate());
const REASON = 'Order of the enforcement court';
const monthLabel = (month: string) =>
  new Intl.DateTimeFormat('en-GB-u-ca-gregory', { month: 'long', year: 'numeric', timeZone: 'UTC' }).format(new Date(`${month}-01T00:00:00Z`));

function setup({ extra = [] as RequestHandler[] } = {}) {
  const people = createPeopleDb({ count: 4 });
  const db = createPayrollDb({ people });
  const run = db.runs.find((one) => one.month === MONTH)!;
  // Not the first one: he is the signed-in user.
  const person = people.employees.filter((one) => one.legal_entity_id === run.legal_entity_id && one.status === 'ACTIVE' && one.id !== people.employees[0]!.id)[0]!;
  const client = createMockApiClient([...extra, ...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  const slip = () => db.payslips.get(run.id)!.find((one) => one.employee_id === person.id)!;
  const held = () => slip().lines.find((line) => line.code === 'SALARY_HELD')?.amount ?? 0;
  const order = (part: Partial<SalaryHoldInput> = {}) =>
    holdsApi.hold(client, person.id, { reason_code: 'COURT_ORDER', document_reference: '44/1447', debt_kind: 'OTHER', from_month: MONTH, share_bp: 2500, reason: REASON, ...part });
  const show = (permissions = ALL, employeeId = person.id) =>
    renderScreen(<SalaryHoldsSection employeeId={employeeId} name="Sara" />, { client, permissions, locale: 'en' });
  return { db, run, person, client, slip, held, order, show, calculate: () => payrollApi.calculate(client, run.id) };
}

async function fillHold(dialog: HTMLElement, user: ReturnType<typeof renderScreen>['user']) {
  await user.type(within(dialog).getByLabelText(/^Number of the court document/), '44/1447');
  await user.click(within(dialog).getByRole('radio', { name: /^Another debt/ }));
  await user.type(within(dialog).getByLabelText(/^Share of the wage due/), '25');
  await user.type(within(dialog).getByLabelText(/^Reason/), REASON);
}

async function openRelease(api: ReturnType<typeof setup>) {
  const view = api.show();
  await view.user.click(await screen.findByRole('button', { name: 'End the hold' }));
  return { ...view, dialog: await screen.findByRole('dialog', { name: 'End the salary hold' }) };
}

beforeEach(() => window.history.replaceState(null, '', '/'));

describe('holding a salary on a court order', () => {
  it('records the order, and the run keeps back only its part within the cap of the debt kind', async () => {
    const api = setup();
    const { user } = api.show();
    expect(await screen.findByText('No salary hold is recorded.')).toBeVisible();
    await user.click(screen.getByRole('button', { name: 'Hold salary by court order' }));
    const dialog = await screen.findByRole('dialog', { name: 'Court-order hold on the salary of Sara' });
    // The cap of each debt kind is said beside it.
    expect(within(dialog).getByText('Maintenance: the hold takes at most half of the wage.')).toBeVisible();
    expect(within(dialog).getByText('Any other debt: the hold takes at most a third of the wage.')).toBeVisible();
    expect(within(dialog).getByLabelText(/^First month held/)).toHaveValue(MONTH);
    await fillHold(dialog, user);
    await user.click(within(dialog).getByRole('button', { name: 'Hold the salary' }));

    expect(await screen.findByText('The salary hold is recorded. Calculate the open runs again.')).toBeVisible();
    expect(await screen.findByText('Court document 44/1447')).toBeVisible();
    expect(screen.getByText(/^Another debt ·/)).toHaveTextContent('Another debt · 25% of the wage due');
    expect(screen.getByText(`Held from ${monthLabel(MONTH)}`)).toBeVisible();
    // One open hold at a time: the button goes until it is released.
    expect(screen.queryByRole('button', { name: 'Hold salary by court order' })).toBeNull();
    expect(holdsOf(api.db).holds[0]).toMatchObject({ document_reference: '44/1447', debt_kind: 'OTHER', share_bp: 2500, month_amount: null, from_month: MONTH });

    await api.calculate();
    expect(api.held()).toBe(Math.floor((api.slip().gross_amount * 2500) / 10_000));
    expect(api.slip().warnings).not.toContain('SALARY_HOLD_LIMITED');
  });

  it('names every missing field before anything is sent', async () => {
    const api = setup();
    const { user } = api.show();
    await user.click(await screen.findByRole('button', { name: 'Hold salary by court order' }));
    const dialog = await screen.findByRole('dialog');
    await user.click(within(dialog).getByRole('button', { name: 'Hold the salary' }));
    expect(await within(dialog).findByText('Choose the kind of debt.')).toBeVisible();
    expect(within(dialog).getByLabelText(/^Number of the court document/)).toHaveAttribute('aria-invalid', 'true');
    expect(within(dialog).getByLabelText(/^Share of the wage due/)).toHaveAttribute('aria-invalid', 'true');
    expect(within(dialog).getByLabelText(/^Reason/)).toHaveAttribute('aria-invalid', 'true');
    // Exactly one of a share and an amount: the other field is not there.
    await user.click(within(dialog).getByRole('radio', { name: 'An amount in SAR' }));
    expect(within(dialog).queryByLabelText(/^Share of the wage due/)).toBeNull();
    expect(within(dialog).getByLabelText(/^Amount a month/)).toBeVisible();
    expect(holdsOf(api.db).holds).toHaveLength(0);
  });

  it('a month whose run was sent already is refused under the month', async () => {
    const api = setup();
    const { user } = api.show();
    await user.click(await screen.findByRole('button', { name: 'Hold salary by court order' }));
    const dialog = await screen.findByRole('dialog');
    await fillHold(dialog, user);
    // The month before is locked (the mock's previous run).
    fireEvent.change(within(dialog).getByLabelText(/^First month held/), { target: { value: shiftMonth(MONTH, -1) } });
    await user.click(within(dialog).getByRole('button', { name: 'Hold the salary' }));
    expect(await within(dialog).findByText(/was sent for approval already\. Hold the salary from a later month\./)).toBeVisible();
    expect(holdsOf(api.db).holds).toHaveLength(0);
  });

  it('says it when somebody held the salary meanwhile, and refuses his own salary', async () => {
    const api = setup();
    const { user, unmount } = api.show();
    await user.click(await screen.findByRole('button', { name: 'Hold salary by court order' }));
    let dialog = await screen.findByRole('dialog');
    await fillHold(dialog, user);
    await api.order();
    await user.click(within(dialog).getByRole('button', { name: 'Hold the salary' }));
    expect(await within(dialog).findByRole('alert')).toHaveTextContent(/salary is held already\. End that hold first/);
    unmount();

    const me = api.db.people.employees[0]!;
    const mine = api.show(ALL, me.id);
    await mine.user.click(await screen.findByRole('button', { name: 'Hold salary by court order' }));
    dialog = await screen.findByRole('dialog');
    await fillHold(dialog, mine.user);
    await mine.user.click(within(dialog).getByRole('button', { name: 'Hold the salary' }));
    expect(await within(dialog).findByRole('alert')).toHaveTextContent('This is your own salary. Somebody else records a hold on it.');
  });

  it('a reader without the payroll right to change sees the holds but cannot add or release one', async () => {
    const api = setup();
    await api.order();
    api.show(grantedPermissions(READ));
    expect(await screen.findByText('Court document 44/1447')).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Hold salary by court order' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'End the hold' })).toBeNull();
  });

  it('nothing at all for a reader the server refuses', async () => {
    const api = setup({
      extra: [
        http.get('*/v1/payroll/employees/:employeeId/salary-holds', () =>
          HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: 'r-1', details: [] } }, { status: 403 }),
        ),
      ],
    });
    api.show();
    expect(screen.getByRole('heading', { name: 'Court-order salary holds' })).toBeVisible();
    await waitFor(() => expect(screen.queryByRole('heading', { name: 'Court-order salary holds' })).toBeNull());
  });

  it('the payslip says when the order asks for more than the law leaves room for', async () => {
    const api = setup();
    await api.order({ debt_kind: 'NAFAQA', share_bp: null, month_amount: 100_000_000 });
    await api.calculate();
    expect(api.slip().warnings).toContain('SALARY_HOLD_LIMITED');
    expect(api.held()).toBeLessThanOrEqual(Math.floor(api.slip().gross_amount / 2));
    renderScreen(<PayslipPage runId={api.run.id} employeeId={api.person.id} />, { client: api.client, permissions: ALL, locale: 'en' });
    expect(await screen.findByText(/asks for more than fits this month.*half for maintenance, a third for another debt/)).toBeVisible();
    // What the hold kept back, under the net (u811-17).
    const held = document.querySelector('[data-payslip-held]');
    expect(held).toHaveTextContent('Kept back by a court order (included in the deductions above)');
    expect(held).toHaveTextContent(formatSar(api.held()));
    expect(api.slip().held_amount).toBe(api.held());
  });
});

describe('releasing a hold', () => {
  it('stopping is the default: earlier months keep what they held, open months are calculated again', async () => {
    const api = setup();
    await api.order();
    await api.calculate();
    const kept = api.held();
    expect(kept).toBeGreaterThan(0);
    const { user, dialog } = await openRelease(api);
    expect(within(dialog).getByRole('radio', { name: /^Stop the hold from the next unsent month/ })).toBeChecked();
    expect(within(dialog).getByText(/What sent or locked months held stays held for the court or the creditor/)).toBeVisible();
    // No cancel reference for a plain release.
    expect(within(dialog).queryByLabelText(/^Number of the cancelling court document/)).toBeNull();
    const again = await within(dialog).findByRole('list', { name: 'Calculated again without the hold' });
    expect(again).toHaveTextContent(monthLabel(MONTH));
    expect(again).toHaveTextContent(formatSar(kept));
    // The server's preview: no month of his was sent since the hold began, so nothing stays held.
    expect(within(dialog).getByText(`No run of his has been sent since the hold began. From ${monthLabel(MONTH)} on, no run keeps anything back.`)).toBeVisible();
    expect(within(dialog).queryByRole('list', { name: 'Stays held for the court or the creditor' })).toBeNull();
    // Read only: the preview marks nothing.
    expect(api.run.needs_recalculation).toBeFalsy();

    await user.type(within(dialog).getByLabelText(/^Reason for ending the hold/), 'The court lifted the order');
    await user.click(within(dialog).getByRole('button', { name: 'Stop the hold' }));
    expect(await within(dialog).findByText('The hold is stopped. What sent months held stays for the court or the creditor, and nothing of it is given back.')).toBeVisible();
    const runs = within(dialog).getByRole('list', { name: 'Runs to calculate again' });
    expect(runs).toHaveTextContent(monthLabel(MONTH));
    expect(runs).toHaveTextContent(formatSar(kept));
    expect(within(dialog).queryByRole('list', { name: 'To be paid in his next run' })).toBeNull();
    expect(holdsOf(api.db).releases).toEqual([{ reason: 'The court lifted the order', give_back: false }]);
    expect(api.run.needs_recalculation).toBe(true);

    await user.click(within(dialog).getByRole('button', { name: 'Done' }));
    expect(await screen.findByText('The hold has ended. What sent months held stays for the court or the creditor.')).toBeVisible();
    expect(await screen.findByText(/^Stopped on .*, before any month was sent\.$/)).toBeVisible();
    expect(screen.getByRole('button', { name: 'Hold salary by court order' })).toBeVisible();
  });

  it('a cancelled order needs the cancelling document, shows what will be given back and what was', async () => {
    const modes: Array<string | null> = [];
    const api = setup({
      extra: [
        http.get('*/v1/payroll/employees/:employeeId/salary-holds/:holdId/release-preview', ({ request }) => {
          modes.push(new URL(request.url).searchParams.get('mode'));
          return undefined;
        }),
      ],
    });
    await api.order();
    await api.calculate();
    const kept = api.held();
    Object.assign(api.run, { status: 'LOCKED', locked_at: '2026-12-02T07:00:00Z' });
    const { user, dialog } = await openRelease(api);
    await user.click(within(dialog).getByRole('radio', { name: /^The order was cancelled: give back what was held/ }));
    const back = await within(dialog).findByRole('list', { name: 'Will be given back' });
    expect(back).toHaveTextContent(monthLabel(MONTH));
    expect(back).toHaveTextContent(formatSar(kept));
    // No open run follows the locked month yet.
    expect(within(dialog).getByText('Paid back once, in his next run when it is created.')).toBeVisible();
    expect([...new Set(modes)]).toEqual(['STOP', 'GIVE_BACK']);

    await user.type(within(dialog).getByLabelText(/^Reason for ending the hold/), 'The appeal court annulled it');
    await user.click(within(dialog).getByRole('button', { name: 'End and give back' }));
    const reference = within(dialog).getByLabelText(/^Number of the cancelling court document/);
    expect(reference).toHaveAttribute('aria-invalid', 'true');
    expect(holdsOf(api.db).releases).toHaveLength(0);

    await user.type(reference, '9/1448');
    await user.click(within(dialog).getByRole('button', { name: 'End and give back' }));
    expect(await within(dialog).findByText('The hold has ended. What locked months held is now a correction that his next run pays.')).toBeVisible();
    const given = within(dialog).getByRole('list', { name: 'To be paid in his next run' });
    expect(given).toHaveTextContent(monthLabel(MONTH));
    expect(given).toHaveTextContent(formatSar(kept));
    expect(holdsOf(api.db).releases).toEqual([{ reason: 'The appeal court annulled it', give_back: true, cancel_reference: '9/1448' }]);
    expect(holdsOf(api.db).holds[0]).toMatchObject({ cancel_reference: '9/1448', to_month: null });
  });

  it('a held month sent but not locked stops a give-back, with the sentence', async () => {
    const api = setup();
    await api.order();
    await api.calculate();
    Object.assign(api.run, { status: 'APPROVED' });
    const { user, dialog } = await openRelease(api);
    await user.click(within(dialog).getByRole('radio', { name: /^The order was cancelled/ }));
    expect(await within(dialog).findByText(new RegExp(`^The run of ${monthLabel(MONTH)} was sent for approval and is not locked yet, so nothing can be given back now\\. Lock that run or reopen it`))).toBeVisible();
    // Only the warning: not also "nothing will be given back" (u838-4).
    expect(within(dialog).queryByText(/^No locked month held anything/)).toBeNull();
    await user.type(within(dialog).getByLabelText(/^Number of the cancelling court document/), '9/1448');
    await user.type(within(dialog).getByLabelText(/^Reason for ending the hold/), 'The appeal court annulled it');
    // The release would be refused (HELD_RUN_SENT): it is not offered.
    expect(within(dialog).getByRole('button', { name: 'End and give back' })).toBeDisabled();
    expect(holdsOf(api.db).releases).toHaveLength(0);
    // Stopping is still possible.
    await user.click(within(dialog).getByRole('radio', { name: /^Stop the hold/ }));
    expect(await within(dialog).findByRole('button', { name: 'Stop the hold' })).toBeEnabled();
    expect(holdsOf(api.db).holds[0]!.released_at).toBeNull();
  });

  it('a held payslip with no corrections left stops a give-back, with its own sentence (#842)', async () => {
    const runId = '91000000-0000-4000-8000-000000000001';
    const api = setup({
      extra: [
        http.get('*/v1/payroll/employees/:employeeId/salary-holds/:holdId/release-preview', ({ request, params }) =>
          new URL(request.url).searchParams.get('mode') === 'GIVE_BACK'
            ? HttpResponse.json({
                hold_id: params.holdId,
                mode: 'GIVE_BACK',
                blocked_by: { code: 'TOO_MANY_CORRECTIONS', month: MONTH, run_id: runId, amount: 120_000 },
                given_back: [],
                given_back_total: 0,
                kept: [],
                recalculate: [],
                paid_in: null,
                stops_from: MONTH,
                to_month: null,
              })
            : undefined,
        ),
      ],
    });
    await api.order();
    await api.calculate();
    Object.assign(api.run, { status: 'LOCKED', locked_at: '2026-12-02T07:00:00Z' });
    const { user, dialog } = await openRelease(api);
    await user.click(within(dialog).getByRole('radio', { name: /^The order was cancelled/ }));
    expect(
      await within(dialog).findByText(new RegExp(`^The payslip of ${monthLabel(MONTH)} has the most corrections a payslip may have and takes no more.*Contact support to resolve it, and do not pay the amount to the employee outside the system meanwhile, or it may be paid twice\\.`)),
    ).toBeVisible();
    // Not the sentence of a run that waits for its lock.
    expect(within(dialog).queryByText(/was sent for approval and is not locked yet/)).toBeNull();
    await user.type(within(dialog).getByLabelText(/^Number of the cancelling court document/), '9/1448');
    await user.type(within(dialog).getByLabelText(/^Reason for ending the hold/), 'The appeal court annulled it');
    expect(within(dialog).getByRole('button', { name: 'End and give back' })).toBeDisabled();
    expect(holdsOf(api.db).releases).toHaveLength(0);
  });

  it('a release the server refuses for too many corrections says what to do instead', async () => {
    const api = setup({
      extra: [
        http.post('*/v1/payroll/employees/:employeeId/salary-holds/:holdId/release', () =>
          HttpResponse.json(
            { error: { code: 'CONFLICT', message: 'x', request_id: 'r-1', details: [{ field: 'status', code: 'TOO_MANY_CORRECTIONS' }] } },
            { status: 409 },
          ),
        ),
      ],
    });
    await api.order();
    const { user, dialog } = await openRelease(api);
    await user.type(within(dialog).getByLabelText(/^Reason for ending the hold/), 'The court lifted the order');
    await user.click(await within(dialog).findByRole('button', { name: 'Stop the hold' }));
    expect(await within(dialog).findByRole('alert')).toHaveTextContent(/takes no more, so nothing that was held can be given back now\. Contact support to resolve it, and do not pay the amount outside the system meanwhile, or it may be paid twice\./);
  });

  it('names the run that pays the given-back months, when one is open', async () => {
    const api = setup();
    await api.order();
    await api.calculate();
    const kept = api.held();
    Object.assign(api.run, { status: 'LOCKED', locked_at: '2026-12-02T07:00:00Z' });
    const next = shiftMonth(MONTH, 1);
    api.db.runs.push({ ...api.run, id: '91000000-0000-4000-8000-000000009999', month: next, status: 'DRAFT', locked_at: null });
    const { user, dialog } = await openRelease(api);
    await user.click(within(dialog).getByRole('radio', { name: /^The order was cancelled/ }));
    expect(await within(dialog).findByText(`Paid back once in the run of ${monthLabel(next)}, when that run is calculated.`)).toBeVisible();
    expect(within(dialog).getByRole('list', { name: 'Will be given back' })).toHaveTextContent(formatSar(kept));
  });

  it('stopping after a sent month keeps that month for the court and stops from the month after it', async () => {
    const api = setup();
    await api.order();
    await api.calculate();
    const kept = api.held();
    Object.assign(api.run, { status: 'APPROVED' });
    const { dialog } = await openRelease(api);
    expect(await within(dialog).findByText(`The hold stays up to ${monthLabel(MONTH)}, the last month whose run was sent. From ${monthLabel(shiftMonth(MONTH, 1))} on, no run keeps anything back.`)).toBeVisible();
    const stays = within(dialog).getByRole('list', { name: 'Stays held for the court or the creditor' });
    expect(stays).toHaveTextContent(monthLabel(MONTH));
    expect(stays).toHaveTextContent(formatSar(kept));
    expect(within(dialog).queryByRole('list', { name: 'Calculated again without the hold' })).toBeNull();
  });

  it('a preview that cannot be read says so and is read again on request; ending still works', async () => {
    let fail = true;
    const api = setup({
      extra: [
        http.get('*/v1/payroll/employees/:employeeId/salary-holds/:holdId/release-preview', () =>
          fail ? HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: 'r-1', details: [] } }, { status: 500 }) : undefined,
        ),
      ],
    });
    await api.order();
    await api.calculate();
    const { user, dialog } = await openRelease(api);
    expect(await within(dialog).findByText(/^What ending the hold would do could not be read\./)).toBeVisible();
    expect(within(dialog).getByRole('button', { name: 'Stop the hold' })).toBeEnabled();
    fail = false;
    await user.click(within(dialog).getByRole('button', { name: 'Try again' }));
    expect(await within(dialog).findByRole('list', { name: 'Calculated again without the hold' })).toHaveTextContent(monthLabel(MONTH));
  });

  it('a preview the server refuses says why and does not offer the release (u838-5)', async () => {
    const api = setup({
      extra: [
        http.get('*/v1/payroll/employees/:employeeId/salary-holds/:holdId/release-preview', () =>
          HttpResponse.json({ error: { code: 'CONFLICT', message: 'x', request_id: 'r-1', details: [{ field: 'status', code: 'ALREADY_RELEASED' }] } }, { status: 409 }),
        ),
      ],
    });
    await api.order();
    const { dialog } = await openRelease(api);
    expect(await within(dialog).findByText('This hold has ended already. Load the page again to see how.')).toBeVisible();
    expect(within(dialog).getByRole('button', { name: 'Stop the hold' })).toBeDisabled();
  });

  it('released meanwhile by somebody else: says so', async () => {
    const api = setup();
    const created = await api.order();
    const { user, dialog } = await openRelease(api);
    await holdsApi.release(api.client, api.person.id, created.data!.id, { reason: 'Released elsewhere first', give_back: false });
    await user.type(within(dialog).getByLabelText(/^Reason for ending the hold/), 'The court lifted the order');
    await user.click(within(dialog).getByRole('button', { name: 'Stop the hold' }));
    expect(await within(dialog).findByRole('alert')).toHaveTextContent('This hold has ended already. Load the page again to see how.');
  });
});
