import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { addDays, todayCivilDate } from '@datropix/date-utils';
import type { Schemas } from '@datropix/api-client';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createEosDb, createEosHandlers } from '@/mocks/eosHandlers';
import { addMockExitCase, confirmMockExitCase, createExitCasesDb, createExitCasesHandlers } from '@/mocks/exitCasesMock';
import { createExitPlansDb, createExitPlansHandlers } from '@/mocks/exitPlansMock';
import { createLoansDb } from '@/mocks/loansHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { createTaskRulesDb } from '@/mocks/taskRulesMock';
import { createTasksDb } from '@/mocks/tasksHandlers';
import { renderScreen } from '@/test/fakeApi';
import { exitApi } from './exitApi';
import { ExitCasesPage } from './ExitCasesPage';
import { ExitCasesLink } from './ExitCasesLink';
import { type ExitCase, type ExitCaseInput, type ExitCasePatch, leavesThisWeek } from './exitModel';
import { ExitRoutePage } from './ExitRoutePage';

vi.setConfig({ testTimeout: 20_000 });

const P = PERMISSION;
const BASE = [P.employeeRead, P.eosExitRead, P.eosExitManage];
const FULL = [...BASE, P.eosRead];
const TODAY = todayCivilDate();
const ONE = '*/v1/eos/exit-cases/:id';

function world() {
  const people = createPeopleDb({ count: 10 });
  const loans = createLoansDb({ people });
  loans.today = TODAY;
  const eos = createEosDb({ loans });
  const plans = createExitPlansDb({ people });
  const db = createExitCasesDb({ plans, eos, rules: createTaskRulesDb(), tasks: createTasksDb({ people }) });
  const staff = people.employees.filter(({ status }) => status === 'ACTIVE');
  const handlers = [...createPeopleHandlers(people), ...createEosHandlers(eos), ...createExitCasesHandlers(db), ...createExitPlansHandlers(plans)];
  const server = createMockApiClient(handlers);
  const extra: RequestHandler[] = [];
  const open = (n: number, patch: Partial<ExitCaseInput> = {}) =>
    addMockExitCase(db, { employee_id: staff[n]!.id, initiated_by: 'EMPLOYEE', legal_reason: 'RESIGNATION', resignation_submitted_on: TODAY, notice_date: TODAY, last_working_day: addDays(TODAY, 10), ...patch });
  /** A confirmed case whose last day to pay has passed. */
  const late = (n: number) => {
    const one = open(n, { resignation_submitted_on: addDays(TODAY, -60), notice_date: addDays(TODAY, -60), last_working_day: addDays(TODAY, -40) });
    confirmMockExitCase(db, one);
    return one;
  };
  const settlementOf = (one: ExitCase) => eos.settlements.find(({ id }) => id === one.settlement_id)!;
  const show = (path: string, { permissions = FULL as string[], locale = 'en' as 'ar' | 'en' } = {}) => {
    window.history.replaceState(null, '', path);
    const client = createMockApiClient([...extra, http.get('*/v1/leave/me', () => HttpResponse.json({ employee_id: db.me, requestable_types: [] })), ...handlers]);
    return renderScreen(path === '/eos/exits' ? <ExitCasesPage /> : <ExitRoutePage />, { client, permissions: grantedPermissions(permissions), locale });
  };
  return { db, people, staff, server, extra, open, late, settlementOf, show };
}
type User = ReturnType<typeof renderScreen>['user'];
const press = (user: User, name: string | RegExp) => user.click(screen.getByRole('button', { name }));
const card = (name: string) => screen.findByRole('checkbox', { name });
const rows = () => screen.getAllByRole('row').slice(1);
const payment = { id: 'p1', paid_on: TODAY, method: 'BANK_TRANSFER', amount: 1 } as unknown as Schemas['SettlementPayment'];
const resignation = (employee: string, patch: Partial<Schemas['ResignationRequest']> = {}): Schemas['ResignationRequest'] => ({
  id: '7e340000-0000-4000-8000-000000000001', employee_id: employee, status: 'APPROVED', requested_on: TODAY, last_working_day: addDays(TODAY, 30), reason_code: 'STUDY', reason_note: 'A master degree', notice_given_days: 30, notice_required_days: 30, notice_shortfall_days: 0, open_days: null, accepted_on: TODAY, decided_at: null, created_at: `${TODAY}T08:00:00Z`, approval_request_id: null, exit_case_id: null, case_problem: null, withdrawal_recorded_on: null, ...patch,
});

beforeEach(() => window.history.replaceState(null, '', '/'));

describe('the list of exit cases (T-0290 W7)', () => {
  it('counts all of them, the nearest last day first, and the cards narrow the list together', async () => {
    const w = world();
    const draft = w.open(0);
    const late = w.late(1);
    const gone = w.open(2, { last_working_day: addDays(TODAY, 40) });
    Object.assign(gone, { status: 'CANCELLED', cancel_reason: 'ENTERED_IN_ERROR' });
    const { user } = w.show('/eos/exits');
    const waiting = await card('Waiting to be confirmed 1');
    expect(rows().map((row) => within(row).getAllByRole('link')[0]!.getAttribute('href'))).toEqual([late, draft, gone].map(({ id }) => `/eos/exits/${id}`));
    expect(rows()[0]).toHaveTextContent('Late');
    await user.click(waiting);
    expect(rows()).toHaveLength(1);
    await user.click(await card('Cancelled 1'));
    expect(rows()).toHaveLength(2);
    expect(await card('Completed 0')).not.toBeChecked();
    await user.click(await card('Cancelled 1'));
    await user.click(waiting);
    expect(rows()).toHaveLength(3);
  });

  it('this week runs from Sunday to Saturday and takes only open cases', () => {
    const on = (last_working_day: string, status = 'DRAFT') => leavesThisWeek({ last_working_day, status } as ExitCase, '2027-01-05');
    expect([on('2027-01-02'), on('2027-01-03'), on('2027-01-09'), on('2027-01-10'), on('2027-01-05', 'CANCELLED')]).toEqual([false, true, true, false, false]);
  });

  it('finds by name or number, and the filters behind the button apply together', async () => {
    const w = world();
    w.open(0);
    const late = w.late(1);
    const { user } = w.show('/eos/exits');
    const search = await screen.findByRole('searchbox', { name: 'Search by employee name or number' });
    await user.type(search, w.staff[1]!.employee_code);
    expect(rows()).toHaveLength(1);
    expect(screen.getByText('Cases matching: 1 of 2')).toHaveAttribute('role', 'status');
    await user.clear(search);
    await press(user, 'Filters');
    const panel = within(await screen.findByRole('dialog'));
    await user.click(panel.getByRole('checkbox', { name: 'The last day to pay has passed' }));
    await user.selectOptions(panel.getByLabelText('Settlement status'), 'DRAFT');
    await user.click(panel.getByRole('button', { name: 'Apply' }));
    expect(rows()).toHaveLength(1);
    expect(within(rows()[0]!).getAllByRole('link')[0]).toHaveAttribute('href', `/eos/exits/${late.id}`);
    expect(screen.getByRole('button', { name: 'Filters (2)' })).toBeInTheDocument();
    await press(user, 'Clear the filters');
    expect(rows()).toHaveLength(2);
  });

  it('paid is not late; whether it is paid, and the amount, are not claimed where they cannot be seen', async () => {
    const w = world();
    const one = w.late(0);
    Object.assign(w.settlementOf(one), { status: 'CONFIRMED', payment });
    const first = w.show('/eos/exits');
    await card('In progress 1');
    expect(screen.queryByText('Late')).toBeNull();
    expect(screen.getByRole('columnheader', { name: /Settlement amount/ })).toBeInTheDocument();
    expect(rows()[0]).toHaveTextContent('80%');
    expect(screen.queryByText(/Not known/)).toBeNull();
    first.unmount();
    const second = w.show('/eos/exits', { permissions: BASE });
    expect(await screen.findByText('Check the payment')).toBeInTheDocument();
    expect(screen.queryByText('Late')).toBeNull();
    expect(screen.queryByRole('columnheader', { name: /Settlement amount/ })).toBeNull();
    // The payment stays a stage, and is said to be unknown (q1074-5).
    expect(rows()[0]).toHaveTextContent('60%');
    expect(rows()[0]).toHaveTextContent('Not known: Record the payment');
    w.staff[0]!.status = 'INACTIVE' as never;
    second.unmount();
    // All the rest is done and the settlements cannot be read: still not 100%.
    let broken = true;
    w.extra.push(http.get('*/v1/eos/settlements', () => (broken ? HttpResponse.error() : undefined)));
    const third = w.show('/eos/exits');
    expect(await screen.findByText(/amounts and payments could not be loaded/)).toBeInTheDocument();
    expect(rows()[0]).toHaveTextContent('80%');
    expect(rows()[0]).toHaveTextContent('Not known: Record the payment');
    broken = false;
    third.unmount();
    Object.assign(w.settlementOf(one), { payment: null });
    w.show('/eos/exits');
    expect(await screen.findByText('Late')).toBeInTheDocument();
  });

  it('a case confirmed between two pages is still there, once (q1074-3); no half list when a page fails', async () => {
    const w = world();
    const cases = [w.open(0), w.open(1)];
    let broken = false;
    w.extra.push(
      http.get('*/v1/eos/exit-cases', async ({ request }) => {
        const at = Number(new URL(request.url).searchParams.get('cursor') ?? 0);
        if (at === 1 && broken) return HttpResponse.error();
        const status = new URL(request.url).searchParams.get('status') as 'DRAFT' | null;
        const whole = (await exitApi.list(w.server, status ? { status } : {})).data!;
        if (at === 0) for (const one of cases) if (one.status === 'DRAFT') confirmMockExitCase(w.db, one);
        return HttpResponse.json({ items: whole.items.slice(at, at + 1), page: { has_more: at === 0, next_cursor: at === 0 ? '1' : null } });
      }),
    );
    const first = w.show('/eos/exits');
    await card('In progress 1');
    expect(rows()).toHaveLength(2);
    first.unmount();
    broken = true;
    w.show('/eos/exits');
    expect(await screen.findByRole('button', { name: /try again/i })).toBeInTheDocument();
    expect(screen.queryByRole('checkbox')).toBeNull();
  });

  it('without the rights: no page, no button to open a case, no way to the plans', async () => {
    const w = world();
    w.open(0);
    const first = w.show('/eos/exits', { permissions: [P.employeeRead] });
    expect(screen.queryByText('Offboarding')).toBeNull();
    first.unmount();
    const second = w.show('/eos/exits', { permissions: [P.employeeRead, P.eosExitRead] });
    await card('Waiting to be confirmed 1');
    expect(screen.queryByRole('link', { name: 'Start an exit' })).toBeNull();
    expect(screen.queryByRole('link', { name: 'Plans' })).toBeNull();
    second.unmount();
    w.show('/eos/exits', { permissions: [...FULL, P.taskRuleManage] });
    expect(screen.getByRole('link', { name: 'Plans' })).toHaveAttribute('href', '/tasks/exit-plans');
    expect(screen.getByRole('link', { name: 'Add a plan' })).toHaveAttribute('href', '/tasks/exit-plans');
  });

  it('who has no settlements page finds the list from the other pages (q1074-4)', () => {
    const show = (permissions: string[]) => renderScreen(<ExitCasesLink missing />, { client: createMockApiClient([]), permissions: grantedPermissions(permissions), locale: 'en' });
    const first = show([P.eosExitRead]);
    expect(screen.getByRole('link', { name: 'Exit cases' })).toHaveAttribute('href', '/eos/exits');
    first.unmount();
    for (const permissions of [[P.eosExitRead, P.eosRead], [P.eosRead], [P.eosExitManage]]) {
      const shown = show(permissions);
      expect(screen.queryByRole('link')).toBeNull();
      shown.unmount();
    }
  });

  it('resignation requests stand there only when there is something to say', async () => {
    const w = world();
    const first = w.show('/eos/exits');
    await screen.findByText('No cases yet');
    expect(screen.queryByText('Resignation requests from employees')).toBeNull();
    first.unmount();
    const one = w.open(0);
    w.db.resignations.push(resignation(w.staff[0]!.id, { exit_case_id: one.id }), resignation(w.staff[1]!.id, { id: '7e340000-0000-4000-8000-000000000002', status: 'PENDING', accepted_on: null, open_days: 3 }));
    w.show('/eos/exits');
    const table = await screen.findByRole('region', { name: 'Resignation requests from employees' });
    expect(within(table).getByRole('link', { name: 'Open that case' })).toHaveAttribute('href', `/eos/exits/${one.id}`);
    expect(table).toHaveTextContent('Since it was sent: 3 days');
  });
});

describe('changing an exit case (T-0290 W7)', () => {
  const edit = (one: ExitCase) => `/eos/exits/${one.id}/edit`;
  const setDay = async (user: User, day: string) => {
    const field = await screen.findByLabelText(/Last working day/);
    await user.clear(field);
    await user.type(field, day);
  };

  it('sends only what changed, and the history says from what to what', async () => {
    const w = world();
    const one = w.open(0, { internal_reason: 'Private' });
    const sent: ExitCasePatch[] = [];
    w.extra.push(
      http.patch(ONE, async ({ request }) => {
        sent.push((await request.clone().json()) as ExitCasePatch);
        return undefined;
      }),
    );
    const { user } = w.show(edit(one));
    await setDay(user, addDays(TODAY, 20));
    await press(user, 'Save the changes');
    expect(await screen.findByText('The changes were saved.')).toBeInTheDocument();
    expect(sent).toEqual([{ last_working_day: addDays(TODAY, 20), version: 1 }]);
    await press(user, 'History');
    expect(within(await screen.findByRole('dialog', { name: 'History' })).getByText(/^Last working day: from/)).toBeInTheDocument();
  });

  it('a new reason clears what it does not take', async () => {
    const w = world();
    const one = w.open(0);
    const { user } = w.show(edit(one));
    await user.click(await screen.findByRole('radio', { name: 'The employer' }));
    await press(user, 'Save the changes');
    expect(await screen.findByText('This field is required.')).toBeInTheDocument();
    await user.click(screen.getByRole('radio', { name: 'Termination with notice for a valid reason' }));
    await press(user, 'Save the changes');
    expect(await screen.findByText('The changes were saved.')).toBeInTheDocument();
    expect(one).toMatchObject({ legal_reason: 'EMPLOYER_WITH_NOTICE', initiated_by: 'EMPLOYER', resignation_submitted_on: null });
  });

  it('a lost answer: saved is found out, and not saved is said', async () => {
    const w = world();
    const one = w.open(0);
    let arrives = false;
    w.extra.push(
      http.patch(ONE, async ({ request }) => {
        if (arrives) await exitApi.update(w.server, one.id, (await request.json()) as ExitCasePatch);
        return HttpResponse.error();
      }),
    );
    const { user } = w.show(edit(one));
    await setDay(user, addDays(TODAY, 20));
    await press(user, 'Save the changes');
    expect(await screen.findByText(/the changes were not saved/)).toBeInTheDocument();
    arrives = true;
    await press(user, 'Save the changes');
    expect(await screen.findByText('The changes were saved.')).toBeInTheDocument();
    expect(one.version).toBe(2);
  });

  it('saved, but neither the answer nor the lookup came; then another change: one message, and it does not say "not saved" (q1074-1)', async () => {
    const w = world();
    const one = w.open(0);
    let lost = true;
    w.extra.push(
      http.patch(ONE, async ({ request }) => {
        if (!lost) return undefined;
        await exitApi.update(w.server, one.id, (await request.json()) as ExitCasePatch);
        return HttpResponse.error();
      }),
      http.get(ONE, () => (lost && one.version > 1 ? HttpResponse.error() : undefined)),
    );
    const { user } = w.show(edit(one));
    await setDay(user, addDays(TODAY, 20));
    await press(user, 'Save the changes');
    expect(await screen.findByText(/we don't know whether the changes were saved/)).toBeInTheDocument();
    lost = false;
    await setDay(user, addDays(TODAY, 25));
    await press(user, 'Save the changes');
    expect(await screen.findByText(/it may be your earlier save/)).toBeInTheDocument();
    expect(screen.getAllByRole('alert')).toHaveLength(1);
    expect(screen.queryByText(/Your changes were not saved/)).toBeNull();
    expect(one).toMatchObject({ version: 2, last_working_day: addDays(TODAY, 20) });
  });

  it('changed by somebody else meanwhile: nothing is overwritten and nothing is called saved', async () => {
    const w = world();
    const one = w.open(0);
    const { user } = w.show(edit(one));
    await setDay(user, addDays(TODAY, 20));
    Object.assign(one, { version: 2, rehire_eligible: false });
    await press(user, 'Save the changes');
    expect(await screen.findByText(/Your changes were not saved: the case changed/)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Save the changes' })).toBeDisabled();
    expect(one.last_working_day).toBe(addDays(TODAY, 10));
  });

  it('who takes over stays named when he has left', async () => {
    const w = world();
    const one = w.open(0, { takeover_employee_id: w.staff[1]!.id });
    w.staff[1]!.status = 'TERMINATED' as never;
    w.show(edit(one));
    const field = await screen.findByLabelText(/Who takes over the work/);
    await waitFor(() => expect(field).toHaveValue(w.staff[1]!.id));
    await waitFor(() => expect(within(field).getByRole('option', { selected: true })).toHaveTextContent(w.staff[1]!.full_name_en));
  });

  it('his own case, a closed one and one without the right are not changed', async () => {
    const w = world();
    const one = w.open(0);
    w.db.me = w.staff[0]!.id;
    const first = w.show(edit(one));
    expect(await screen.findByText("This is your own file")).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Save the changes' })).toBeNull();
    first.unmount();
    w.db.me = null;
    const second = w.show(edit(one), { permissions: [P.employeeRead, P.eosExitRead] });
    expect(screen.queryByRole('button', { name: 'Save the changes' })).toBeNull();
    second.unmount();
    one.status = 'CANCELLED';
    w.show(edit(one));
    expect(await screen.findByText('Only an open case can be changed.')).toBeInTheDocument();
  });
});

describe('cancelling an exit case (T-0290 W7)', () => {
  const begin = async (w: ReturnType<typeof world>, one: ExitCase) => {
    const shown = w.show(`/eos/exits/${one.id}`);
    await shown.user.click(await screen.findByRole('button', { name: 'Cancel the case' }));
    return { ...shown, dialog: within(await screen.findByRole('dialog')) };
  };

  it('a draft: with a reason, and the settlement draft goes with a confirmed one', async () => {
    const w = world();
    const one = w.open(0);
    confirmMockExitCase(w.db, one);
    const { user, dialog } = await begin(w, one);
    expect(dialog.queryByRole('option', { name: 'The employee withdrew the resignation' })).toBeNull();
    await user.click(dialog.getByRole('button', { name: 'Cancel the case' }));
    expect(await dialog.findByText('This field is required.')).toBeInTheDocument();
    await user.selectOptions(dialog.getByLabelText(/Reason for cancelling/), 'DECIDED_OTHERWISE');
    await user.click(dialog.getByRole('button', { name: 'Cancel the case' }));
    expect(await screen.findByText('The case was cancelled.')).toBeInTheDocument();
    expect(w.settlementOf(one).status).toBe('CANCELLED');
    expect(screen.queryByRole('link', { name: 'Edit' })).toBeNull();
  });

  it('an approved resignation is cancelled only as withdrawn, with a note', async () => {
    const w = world();
    const one = w.open(0);
    w.db.resignations.push(resignation(w.staff[0]!.id, { exit_case_id: one.id }));
    // The server knows of the approval, the case does not say so.
    const { user, dialog } = await begin(w, one);
    await user.selectOptions(dialog.getByLabelText(/Reason for cancelling/), 'ENTERED_IN_ERROR');
    await user.click(dialog.getByRole('button', { name: 'Cancel the case' }));
    expect(await dialog.findByText(/Record its withdrawal, with a note/)).toBeInTheDocument();
    expect(dialog.getByLabelText(/Reason for cancelling/)).toHaveValue('WITHDRAWN');
    await user.click(dialog.getByRole('button', { name: 'Cancel the case' }));
    expect(await dialog.findByText('This field is required.')).toBeInTheDocument();
    await user.type(dialog.getByLabelText(/Note/), 'Agreed with the manager');
    await user.click(dialog.getByRole('button', { name: 'Cancel the case' }));
    expect(await screen.findByText('The case was cancelled.')).toBeInTheDocument();
    expect(one).toMatchObject({ cancel_reason: 'WITHDRAWN', cancel_note: 'Agreed with the manager' });
  });

  it('a lost answer is looked up', async () => {
    const w = world();
    const one = w.open(0);
    w.extra.push(
      http.post('*/v1/eos/exit-cases/:id/cancel', async ({ request }) => {
        await exitApi.cancel(w.server, one.id, (await request.json()) as Parameters<typeof exitApi.cancel>[2]);
        return HttpResponse.error();
      }),
    );
    const { user, dialog } = await begin(w, one);
    await user.selectOptions(dialog.getByLabelText(/Reason for cancelling/), 'WITHDRAWN');
    await user.click(dialog.getByRole('button', { name: 'Cancel the case' }));
    expect(await screen.findByText('The case was cancelled.')).toBeInTheDocument();
  });

  it('is not offered after the last day or once the settlement is confirmed, and says why', async () => {
    const w = world();
    const one = w.late(0);
    const first = w.show(`/eos/exits/${one.id}`);
    expect(await screen.findByText(/the last working day has passed/)).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Edit' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Cancel the case' })).toBeNull();
    first.unmount();
    const two = w.open(1);
    confirmMockExitCase(w.db, two);
    w.settlementOf(two).status = 'CONFIRMED';
    w.show(`/eos/exits/${two.id}`);
    expect(await screen.findByText(/its settlement is confirmed/)).toBeInTheDocument();
    expect(screen.queryByRole('link', { name: 'Edit' })).toBeNull();
  });
});

describe('what the case page adds (T-0290 W7)', () => {
  it('after the last day with the settlement sent: each missing button has its own reason (q1074-2)', async () => {
    const w = world();
    const one = w.late(0);
    w.settlementOf(one).status = 'PENDING_APPROVAL';
    const first = w.show(`/eos/exits/${one.id}`);
    expect(await screen.findByText(/To change the case, take back the approval request/)).toBeInTheDocument();
    expect(screen.getByText(/can no longer be cancelled: the last working day has passed/)).toBeInTheDocument();
    first.unmount();
    w.settlementOf(one).status = 'CONFIRMED';
    w.show(`/eos/exits/${one.id}`);
    expect(await screen.findByText(/can no longer be changed or cancelled: its settlement is confirmed/)).toBeInTheDocument();
    expect(screen.queryByText(/the last working day has passed/)).toBeNull();
  });

  it('shows what the settlement comes to only to who may see settlements', async () => {
    const w = world();
    const one = w.late(0);
    const first = w.show(`/eos/exits/${one.id}`);
    expect(await screen.findByText('End-of-service award')).toBeInTheDocument();
    first.unmount();
    w.show(`/eos/exits/${one.id}`, { permissions: BASE });
    await screen.findByRole('list', { name: 'Stages of the exit' });
    expect(screen.queryByText('End-of-service award')).toBeNull();
    expect(screen.queryByRole('link', { name: 'Open the settlement' })).toBeNull();
  });

  it('overdue goes away once the payment is recorded (q1070-5), and the stages show it', async () => {
    const w = world();
    const one = w.late(0);
    Object.assign(w.settlementOf(one), { status: 'CONFIRMED' });
    const first = w.show(`/eos/exits/${one.id}`);
    expect(await screen.findByText(/The last day to pay the dues/)).toBeInTheDocument();
    first.unmount();
    Object.assign(w.settlementOf(one), { payment });
    const second = w.show(`/eos/exits/${one.id}`);
    const stages = await screen.findByRole('list', { name: 'Stages of the exit' });
    await waitFor(() => expect(within(stages).getByText('Record the payment').parentElement).toHaveTextContent('(done)'));
    expect(screen.queryByText(/The last day to pay the dues/)).toBeNull();
    second.unmount();
    // Without the right to settlements the payment is a stage that is not known, and the file is closed: never 100%.
    w.staff[0]!.status = 'INACTIVE' as never;
    const third = w.show(`/eos/exits/${one.id}`, { permissions: BASE });
    expect(within(await screen.findByRole('list', { name: 'Stages of the exit' })).getByText('Record the payment').parentElement).toHaveTextContent('(not known)');
    expect(screen.getByText('80% · 4 of 5 done · Not known: 1')).toBeInTheDocument();
    third.unmount();
    // The same when the settlement cannot be read.
    w.extra.push(http.get('*/v1/eos/settlements/:id', () => HttpResponse.error()));
    w.show(`/eos/exits/${one.id}`);
    expect(await screen.findByText('80% · 4 of 5 done · Not known: 1')).toBeInTheDocument();
  });

  it("the employee's own reason comes from his request", async () => {
    const w = world();
    const one = w.open(0);
    const asked = resignation(w.staff[0]!.id, { exit_case_id: one.id });
    w.db.resignations.push(asked);
    one.resignation_request_id = asked.id;
    w.show(`/eos/exits/${one.id}`);
    expect(await screen.findByText('A master degree')).toBeInTheDocument();
    expect(screen.getByText('Study')).toBeInTheDocument();
  });
});
