import { screen, waitFor } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { addDays, todayCivilDate } from '@datropix/date-utils';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createEosDb, createEosHandlers } from '@/mocks/eosHandlers';
import { addMockExitCase, createExitCasesDb, createExitCasesHandlers } from '@/mocks/exitCasesMock';
import { createExitPlansDb, createExitPlansHandlers } from '@/mocks/exitPlansMock';
import { createLoansDb } from '@/mocks/loansHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { createTaskRulesDb } from '@/mocks/taskRulesMock';
import { createTasksDb } from '@/mocks/tasksHandlers';
import { renderScreen } from '@/test/fakeApi';
import { exitApi } from './exitApi';
import { ExitFileAction } from './ExitFileAction';
import type { ExitCaseInput } from './exitModel';
import { ExitRoutePage } from './ExitRoutePage';

vi.setConfig({ testTimeout: 20_000 });

const P = PERMISSION;
const BASE = [P.employeeRead, P.eosExitRead, P.eosExitManage];
const MANAGE = grantedPermissions(BASE);
const TODAY = todayCivilDate();
const CREATE = '*/v1/eos/exit-cases';
const OPEN = '*/v1/people/employees/:id/exit-case';
const ONE = '*/v1/eos/exit-cases/:id';
const CONFIRM = '*/v1/eos/exit-cases/:id/confirm';

function world() {
  const people = createPeopleDb({ count: 8 });
  const loans = createLoansDb({ people });
  loans.today = TODAY;
  const eos = createEosDb({ loans });
  const plans = createExitPlansDb({ people });
  const db = createExitCasesDb({ plans, eos, rules: createTaskRulesDb(), tasks: createTasksDb({ people }) });
  // A contract without an end date: the notice applies.
  const employee = people.employees.find(({ id, status }) => status === 'ACTIVE' && people.contracts.get(id)?.at(-1)?.contract_type === 'INDEFINITE')!;
  const handlers = [...createPeopleHandlers(people), ...createEosHandlers(eos), ...createExitCasesHandlers(db), ...createExitPlansHandlers(plans)];
  const server = createMockApiClient(handlers);
  const extra: RequestHandler[] = [];
  const input: ExitCaseInput = { employee_id: employee.id, initiated_by: 'EMPLOYEE', legal_reason: 'RESIGNATION', resignation_submitted_on: TODAY, notice_date: TODAY, last_working_day: addDays(TODAY, 10) };
  const show = (path: string, { permissions = MANAGE, locale = 'en' as 'ar' | 'en', ui = <ExitRoutePage /> } = {}) => {
    window.history.replaceState(null, '', path);
    const client = createMockApiClient([...extra, http.get('*/v1/leave/me', () => HttpResponse.json({ employee_id: db.me, requestable_types: [] })), ...handlers]);
    return renderScreen(ui, { client, permissions, locale });
  };
  return { db, employee, server, extra, input, show, form: `/eos/exits/new?employee=${employee.id}` };
}
type User = ReturnType<typeof renderScreen>['user'];
const press = (user: User, name: string | RegExp) => user.click(screen.getByRole('button', { name }));

/** A step takes no answer right after it opens (the second click of a double click). */
const pause = () => new Promise((done) => setTimeout(done, 520));

/** A resignation of today with ten days of notice, up to the last look. */
async function fill(user: User) {
  await user.click(await screen.findByRole('radio', { name: 'The employee' }));
  await user.click(screen.getByRole('radio', { name: 'Resignation' }));
  await press(user, 'Next');
  await user.type(await screen.findByLabelText(/Resignation handed in on/), TODAY);
  await user.type(screen.getByLabelText(/Last working day/), addDays(TODAY, 10));
  await pause();
  expect(screen.getByLabelText(/Notice date/)).toHaveValue(TODAY);
  await press(user, 'Next');
  await screen.findByRole('heading', { name: 'Check before saving' });
  await pause();
}

beforeEach(() => window.history.replaceState(null, '', '/'));

describe('opening an exit case (T-0290 W6)', () => {
  it('reason, details, a last look, and then the draft with what the server worked out', async () => {
    const w = world();
    const { user } = w.show(w.form);
    await screen.findByRole('heading', { name: 'Who ended the employment, and why?' });
    await press(user, 'Next');
    expect(await screen.findByText('This field is required.')).toBeInTheDocument();
    await waitFor(() => expect(screen.getByRole('radio', { name: 'The employee' })).toHaveFocus());
    await fill(user);
    expect(screen.getByText('From the notice to the last working day: 10 days.')).toBeInTheDocument();
    expect(screen.getByText('If the contract has no end date, the notice is short by 20 days. The system settles this from the contract after saving.')).toBeInTheDocument();
    await press(user, 'Save the draft');
    expect(await screen.findByText('The case was saved as a draft.')).toBeInTheDocument();
    expect(window.location.pathname).toBe(`/eos/exits/${w.db.plans.cases[0]!.id}`);
    expect(screen.getByText('Missing notice').nextElementSibling).toHaveTextContent("20 daysShort on the employee's side");
    expect(w.db.plans.cases).toHaveLength(1);
    expect(w.db.eos.settlements).toHaveLength(0);
  });

  it('a lost answer: the saved case is found and opened, and nothing is saved twice', async () => {
    const w = world();
    w.extra.push(
      http.post(CREATE, async ({ request }) => {
        await exitApi.create(w.server, (await request.json()) as ExitCaseInput);
        return HttpResponse.error();
      }),
    );
    const { user } = w.show(w.form);
    await fill(user);
    await press(user, 'Save the draft');
    expect(await screen.findByText('The case was saved as a draft.')).toBeInTheDocument();
    expect(w.db.plans.cases).toHaveLength(1);
  });

  it('a lost answer that cannot be looked up is never called saved; the next try finds it', async () => {
    const w = world();
    let down = false;
    w.extra.push(
      http.post(CREATE, async ({ request }) => {
        if (down) return undefined;
        down = true;
        await exitApi.create(w.server, (await request.clone().json()) as ExitCaseInput);
        return HttpResponse.error();
      }),
      http.get(OPEN, () => {
        if (!down || w.db.plans.cases.length === 0) return undefined;
        return looks++ === 0 ? HttpResponse.error() : undefined;
      }),
    );
    let looks = 0;
    const { user } = w.show(w.form);
    await fill(user);
    await press(user, 'Save the draft');
    expect(await screen.findByText(/we don't know whether the case was saved/)).toBeInTheDocument();
    expect(screen.queryByText('The case was saved as a draft.')).toBeNull();
    await press(user, 'Save the draft');
    expect(await screen.findByText('The case was saved as a draft.')).toBeInTheDocument();
    expect(w.db.plans.cases).toHaveLength(1);
  });

  it('a case somebody else opened meanwhile is shown as that, not as ours', async () => {
    const w = world();
    const { user } = w.show(w.form);
    await fill(user);
    const other = addMockExitCase(w.db, w.input);
    await press(user, 'Save the draft');
    expect(await screen.findByText(/What you typed now was not saved/)).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Open that case' })).toHaveAttribute('href', `/eos/exits/${other.id}`);
    expect(screen.getByRole('button', { name: 'Save the draft' })).toBeDisabled();
  });

  it('a double click on Next shows the last look and saves nothing (q1070-1)', async () => {
    const w = world();
    const { user } = w.show(w.form);
    await user.click(await screen.findByRole('radio', { name: 'The employee' }));
    await user.click(screen.getByRole('radio', { name: 'Resignation' }));
    await press(user, 'Next');
    await user.click(await screen.findByRole('button', { name: 'Next' }));
    expect(screen.queryByText('This field is required.')).toBeNull();
    await user.type(screen.getByLabelText(/Resignation handed in on/), TODAY);
    await user.type(screen.getByLabelText(/Last working day/), addDays(TODAY, 10));
    await pause();
    await press(user, 'Next');
    await press(user, 'Save the draft');
    expect(screen.getByRole('heading', { name: 'Check before saving' })).toBeInTheDocument();
    expect(w.db.plans.cases).toHaveLength(0);
    await pause();
    await press(user, 'Save the draft');
    expect(await screen.findByText('The case was saved as a draft.')).toBeInTheDocument();
  });

  it('who may not read cases is not told that nothing was saved when it may have been (q1070-2)', async () => {
    const w = world();
    let sent = 0;
    w.extra.push(
      http.post(CREATE, async ({ request }) => {
        sent += 1;
        if (sent > 1) return undefined;
        await exitApi.create(w.server, (await request.clone().json()) as ExitCaseInput);
        return HttpResponse.error();
      }),
    );
    const { user } = w.show(w.form, { permissions: grantedPermissions([P.employeeRead, P.eosExitManage]) });
    await fill(user);
    await press(user, 'Save the draft');
    expect(await screen.findByText(/we don't know whether the case was saved/)).toBeInTheDocument();
    await press(user, 'Save the draft');
    expect(await screen.findByText(/it may be the one you just saved/)).toBeInTheDocument();
    expect(screen.queryByText(/was not saved/)).toBeNull();
  });

  it('an employee the server does not take, when the form came from his file, is said where one stands (q1070-6)', async () => {
    const w = world();
    w.extra.push(http.post(CREATE, () => HttpResponse.json({ error: { code: 'VALIDATION_FAILED', message: 'x', request_id: 'r', details: [{ field: 'employee_id', code: 'NOT_FOUND' }] } }, { status: 400 })));
    const { user } = w.show(w.form);
    await fill(user);
    await press(user, 'Save the draft');
    expect(await screen.findByText(/the system does not accept a case for this employee/)).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'Check before saving' })).toBeInTheDocument();
  });

  it('what the server refuses is shown under its field, in Arabic too', async () => {
    const w = world();
    w.extra.push(http.post(CREATE, () => HttpResponse.json({ error: { code: 'VALIDATION_FAILED', message: 'x', request_id: 'r', details: [{ field: 'notice_days', code: 'NOT_FOR_REASON' }] } }, { status: 400 })));
    const { user } = w.show(w.form, { locale: 'ar' });
    await user.click(await screen.findByRole('radio', { name: 'صاحب العمل' }));
    await user.click(screen.getByRole('radio', { name: 'إنهاء بإشعار لسبب مشروع' }));
    await pause();
    await press(user, 'التالي');
    await user.type(await screen.findByLabelText(/تاريخ الإبلاغ/), TODAY);
    await user.type(screen.getByLabelText(/آخر يوم عمل/), addDays(TODAY, 2));
    await user.type(screen.getByLabelText(/مهلة إشعار أطول/), '90');
    expect(screen.getByText(/يلزم إشعار من صاحب العمل، ومدته هنا: 90 يومًا/)).toBeInTheDocument();
    await pause();
    await press(user, 'التالي');
    await pause();
    await press(user, 'احفظ المسودة');
    expect(await screen.findByText(/عقد هذا الموظف محدد المدة/)).toBeInTheDocument();
    await waitFor(() => expect(screen.getByLabelText(/مهلة إشعار أطول/)).toHaveFocus());
  });

  it('nobody opens his own case, and one without the right gets no form', async () => {
    const w = world();
    w.db.me = w.employee.id;
    const mine = w.show(w.form);
    expect(await screen.findByText(/Nobody opens or confirms their own exit case/)).toBeInTheDocument();
    mine.unmount();
    w.db.me = null;
    w.show(w.form, { permissions: grantedPermissions([P.employeeRead, P.eosExitRead]) });
    expect(await screen.findByText(/needs the right to manage exit cases/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Next' })).toBeNull();
  });

  it('who may open but not read cases is told that it was saved, and is led nowhere', async () => {
    const w = world();
    w.db.plans.mayReadExit = false;
    const { user } = w.show(w.form, { permissions: grantedPermissions([P.employeeRead, P.eosExitManage]) });
    await fill(user);
    await press(user, 'Save the draft');
    expect(await screen.findByText(/^The exit case of .* was saved$/)).toBeInTheDocument();
    expect(window.location.pathname).toBe('/eos/exits/new');
  });

  it('an open case is said before anything is typed', async () => {
    const w = world();
    addMockExitCase(w.db, w.input);
    w.show(w.form);
    expect(await screen.findByText('The employee has an open case')).toBeInTheDocument();
  });

  it('the plan he would get is shown only to who may see plans', async () => {
    const w = world();
    const first = w.show(w.form, { permissions: grantedPermissions([...BASE, P.taskRuleManage]) });
    await fill(first.user);
    expect(await screen.findByText(/General exit plan/)).toBeInTheDocument();
    first.unmount();
    const second = w.show(w.form);
    await fill(second.user);
    expect(screen.queryByText('Exit plan')).toBeNull();
  });
});

describe('the page of an exit case (T-0290 W6)', () => {
  it('confirms a draft, says what that does not do, and links the settlement for who may see it', async () => {
    const w = world();
    const one = addMockExitCase(w.db, w.input);
    const { user } = w.show(`/eos/exits/${one.id}`, { permissions: grantedPermissions([...BASE, P.eosRead]) });
    await user.click(await screen.findByRole('button', { name: 'Confirm the case' }));
    const dialog = await screen.findByRole('dialog');
    expect(dialog).toHaveTextContent('Counts as accepting the resignation');
    expect(dialog).toHaveTextContent("Confirming does not close the employee's file or system access");
    await user.click(screen.getByRole('button', { name: 'Confirm the case' }));
    expect(await screen.findByText('The case was confirmed.')).toBeInTheDocument();
    expect(screen.queryByText('Last day to withdraw it, unless accepted before')).toBeNull();
    expect(screen.getByText(/the employee's file is still active/)).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Open the settlement' })).toHaveAttribute('href', `/eos/settlements/${w.db.eos.settlements[0]!.id}`);
    expect(screen.queryByRole('button', { name: 'Confirm the case' })).toBeNull();
  });

  it('a lost answer of confirming is looked up', async () => {
    const w = world();
    const one = addMockExitCase(w.db, w.input);
    w.extra.push(
      http.post(CONFIRM, async () => {
        await exitApi.confirm(w.server, one.id, 1);
        return HttpResponse.error();
      }),
    );
    const { user } = w.show(`/eos/exits/${one.id}`);
    await user.click(await screen.findByRole('button', { name: 'Confirm the case' }));
    await user.click(await screen.findByRole('button', { name: 'Confirm the case' }));
    expect(await screen.findByText('The case was confirmed.')).toBeInTheDocument();
    expect(w.db.eos.settlements).toHaveLength(1);
    // Without the right to settlements nothing of it is shown.
    expect(screen.queryByText('Settlement')).toBeNull();
  });

  it('while nothing can be read, nothing is claimed, and closing reads the page anew', async () => {
    const w = world();
    const one = addMockExitCase(w.db, w.input);
    let down = false;
    w.extra.push(
      http.post(CONFIRM, () => {
        down = true;
        return HttpResponse.error();
      }),
      http.get(ONE, () => (down ? HttpResponse.error() : undefined)),
    );
    const { user } = w.show(`/eos/exits/${one.id}`);
    await user.click(await screen.findByRole('button', { name: 'Confirm the case' }));
    await user.click(await screen.findByRole('button', { name: 'Confirm the case' }));
    expect(await screen.findByText(/we don't know whether the case was confirmed/)).toBeInTheDocument();
    await press(user, 'Cancel');
    await waitFor(() => expect(screen.queryByText(/This is a draft/)).toBeNull());
  });

  it('changed by somebody else meanwhile: not confirmed, and shown as it stands', async () => {
    const w = world();
    const one = addMockExitCase(w.db, w.input);
    const { user } = w.show(`/eos/exits/${one.id}`);
    await user.click(await screen.findByRole('button', { name: 'Confirm the case' }));
    Object.assign(one, { version: 2, last_working_day: addDays(TODAY, 40) });
    await user.click(await screen.findByRole('button', { name: 'Confirm the case' }));
    expect(await screen.findByText(/It was not confirmed from here/)).toBeInTheDocument();
    expect(one.status).toBe('DRAFT');
    expect(screen.queryByText('Missing notice')).toBeNull();
  });

  it('the only owner, a missing date and his own case cannot be confirmed', async () => {
    const w = world();
    const one = addMockExitCase(w.db, w.input);
    w.db.onlyOwner = w.employee.id;
    const first = w.show(`/eos/exits/${one.id}`);
    await first.user.click(await screen.findByRole('button', { name: 'Confirm the case' }));
    await first.user.click(await screen.findByRole('button', { name: 'Confirm the case' }));
    expect(await screen.findByText(/Not confirmed: this employee is the company's only owner/)).toBeInTheDocument();
    first.unmount();
    Object.assign(one, { legal_reason: 'DISMISSAL_ART_80', initiated_by: 'EMPLOYER', resignation_submitted_on: null });
    const second = w.show(`/eos/exits/${one.id}`);
    expect(await screen.findByText(/the day the employee's objection was heard is missing/)).toBeInTheDocument();
    expect(await screen.findByRole('button', { name: 'Confirm the case' })).toBeDisabled();
    second.unmount();
    w.db.me = w.employee.id;
    w.show(`/eos/exits/${one.id}`);
    expect(await screen.findByText(/Nobody opens or confirms their own exit case/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Confirm the case' })).toBeNull();
  });

  it('without the right to read cases nothing is shown', () => {
    const w = world();
    const one = addMockExitCase(w.db, w.input);
    w.show(`/eos/exits/${one.id}`, { permissions: grantedPermissions([P.employeeRead]) });
    expect(screen.queryByText(/Exit case/)).toBeNull();
  });
});

describe("the exit case in the employee's file (T-0290 W6)", () => {
  const action = (w: ReturnType<typeof world>, { self = false, permissions = MANAGE } = {}) => w.show('/', { permissions, ui: <ExitFileAction employeeId={w.employee.id} active self={self} /> });

  it('opens one, or shows the open one', async () => {
    const w = world();
    const first = action(w);
    expect(await screen.findByRole('link', { name: 'Open an exit case' })).toHaveAttribute('href', w.form);
    first.unmount();
    const one = addMockExitCase(w.db, w.input);
    action(w);
    expect(await screen.findByRole('link', { name: 'Show the exit case' })).toHaveAttribute('href', `/eos/exits/${one.id}`);
  });

  it('is not there in his own file, nor without the rights, and does not ask the server then', async () => {
    const w = world();
    const asked = vi.fn();
    w.extra.push(http.get(OPEN, () => void asked()));
    const first = action(w, { permissions: grantedPermissions([P.employeeRead]) });
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(screen.queryByRole('link')).toBeNull();
    expect(asked).not.toHaveBeenCalled();
    first.unmount();
    action(w, { self: true });
    await waitFor(() => expect(asked).toHaveBeenCalled());
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(screen.queryByRole('link')).toBeNull();
  });
});
