import { todayCivilDate } from '@datropix/date-utils';
import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { type PayrollDb, approveRun, createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { monthOf, shiftMonth } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { PAYROLL_PATHS } from './paths';
import { PayrollRunPage } from './PayrollRunPage';
import { PayslipPage } from './PayslipPage';
import { PayTab } from './PayTab';
import type { PayrollRun, RunEntryInput } from './payrollTypes';

vi.setConfig({ testTimeout: 30_000 });
// One fixed day, mid-month in Riyadh, for the months below, the mock and the screens alike: a run near midnight at a
// month end would otherwise read THIS / NEXT in one month and the mock's runs in the next (q827-8). Only Date is
// faked; timers stay real, so user-event and findBy* work as usual.
vi.useFakeTimers({ toFake: ['Date'], now: new Date('2026-12-15T09:00:00Z') });
afterAll(() => {
  vi.useRealTimers();
});
/** The confirm dialog renders after the run page settles; on a loaded runner that is past findBy's default second. */
const DIALOG_WAIT = { timeout: 5_000 };

const THIS = monthOf(todayCivilDate());
const NEXT = shiftMonth(THIS, 1);
const PREVIOUS = shiftMonth(THIS, -1);
const READ = [PERMISSION.employeeRead, PERMISSION.payrollRunRead];
const ALL = grantedPermissions([...READ, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts]);
const en = (month: string) =>
  new Intl.DateTimeFormat('en-GB', { month: 'long', year: 'numeric', timeZone: 'UTC' }).format(new Date(`${month}-01T00:00:00Z`));
const itemsOf = (month: string) => ({ name: new RegExp(`entered by hand · ${en(month)}`) });

function setup(extra: (db: PayrollDb) => RequestHandler[] = () => []) {
  const people = createPeopleDb({ count: 8 });
  const db = createPayrollDb({ people });
  const client = createMockApiClient([...extra(db), ...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  const person = people.employees[0]!;
  const employee = { id: person.id, legal_entity_id: person.legal_entity_id, name: person.full_name_en, code: person.employee_code };
  const run = db.runs.find((candidate) => candidate.month === THIS)!;
  const path = { params: { path: { run_id: run.id } } };
  return {
    client,
    db,
    people,
    employee,
    run,
    calculate: () => client.POST('/v1/payroll/runs/{run_id}/calculate', path),
    add: (kind: RunEntryInput['kind'], code: string, amount: number, note: string | null = null) =>
      client.POST('/v1/payroll/runs/{run_id}/entries', {
        ...path,
        body: { employee_id: employee.id, kind, code, amount, overtime_minutes: null, note },
      }),
  };
}

type Setup = ReturnType<typeof setup>;

async function openDialog(api: Setup, name = 'Add deduction') {
  const view = renderScreen(<PayTab employee={api.employee} />, { client: api.client, permissions: ALL, locale: 'en' });
  await view.user.click(await screen.findByRole('button', { name }));
  const dialog = await screen.findByRole('dialog', { name: `${name} · ${api.employee.name} ${api.employee.code}` });
  return { ...view, dialog };
}

type User = Awaited<ReturnType<typeof openDialog>>['user'];

async function fill(user: User, dialog: HTMLElement) {
  await user.type(within(dialog).getByLabelText(/^Type/), 'Traffic fine');
  await user.type(within(dialog).getByLabelText(/Amount in SAR/), '150');
}

const save = (user: User, dialog: HTMLElement) => user.click(within(dialog).getByRole('button', { name: 'Save deduction' }));
const monthSelect = (dialog: HTMLElement) => within(dialog).findByLabelText(/Salary month/, { selector: 'select' });

function addRun(db: PayrollDb, month: string, status: PayrollRun['status']) {
  const made: PayrollRun = { ...db.runs[0]!, id: `90000000-0000-4000-8000-000000${month.replace('-', '')}`, month, status };
  db.runs.push(made);
  return made;
}

beforeEach(() => window.history.replaceState(null, '', '/'));

describe('add a deduction from the employee file: the month before saving (M1–M8)', () => {
  it('M1: one open month: says month, amount, name and column, then saves; focus returns to the button', async () => {
    const api = setup();
    const { user, dialog } = await openDialog(api);
    expect(await within(dialog).findByText(`${en(THIS)} · Draft`)).toBeInTheDocument();
    expect(within(dialog).queryByLabelText(/Salary month/, { selector: 'select' })).toBeNull();
    expect(within(dialog).getByText('It enters when the run is calculated.')).toBeInTheDocument();
    expect(within(dialog).queryByText(/will be deducted/)).toBeNull();
    await fill(user, dialog);
    expect(within(dialog).getByText(/will be deducted/)).toHaveTextContent(
      `SAR 150.00 will be deducted from the ${en(THIS)} salary as “Traffic fine”. It counts in the run's “Deductions” column`,
    );
    await save(user, dialog);
    expect(await screen.findByText('Item saved. It shows in the salary when the run is calculated.')).toBeInTheDocument();
    expect(api.db.entries[0]).toMatchObject({ run_id: api.run.id, employee_id: api.employee.id, code: 'TRAFFIC_FINE', amount: 15_000 });
    const list = await screen.findByRole('list', itemsOf(THIS));
    expect(within(list).getByText('-150.00')).toBeInTheDocument();
    expect(within(list).getByRole('button', { name: 'Delete Traffic fine' })).toBeInTheDocument();
    await waitFor(() => expect(screen.getByRole('button', { name: 'Add deduction' })).toHaveFocus());
  });

  it('M2: several open months: asks, proposes this month, and saves to the chosen one', async () => {
    const api = setup();
    const other = addRun(api.db, NEXT, 'DRAFT');
    const { user, dialog } = await openDialog(api);
    const month = await monthSelect(dialog);
    expect(month).toHaveValue(THIS);
    await fill(user, dialog);
    await user.selectOptions(month, NEXT);
    expect(within(dialog).getByText(/will be deducted/)).toHaveTextContent(`from the ${en(NEXT)} salary`);
    await save(user, dialog);
    await waitFor(() => expect(api.db.entries[0]?.run_id).toBe(other.id));
  });

  it('M3: no run this month: nothing is saved until its button creates it, then the form continues', async () => {
    const api = setup();
    api.db.runs.splice(api.db.runs.indexOf(api.run), 1);
    const { user, dialog } = await openDialog(api);
    expect(await within(dialog).findByText(new RegExp(`No payroll run is open. Create the ${en(THIS)} run first`))).toBeInTheDocument();
    await fill(user, dialog);
    await save(user, dialog);
    expect(await within(dialog).findByText('Set the salary month first.')).toBeInTheDocument();
    expect(api.db.entries).toHaveLength(0);
    expect(api.db.runs).toHaveLength(1);
    await user.click(within(dialog).getByRole('button', { name: `Create the ${en(THIS)} run` }));
    expect(await within(dialog).findByText(`The ${en(THIS)} run was created as a draft. Finish the item.`)).toBeInTheDocument();
    expect(within(dialog).getByLabelText(/Amount in SAR/)).toHaveValue('150');
    await save(user, dialog);
    await waitFor(() => expect(api.db.entries).toHaveLength(1));
    expect(api.db.runs.find((run) => run.id === api.db.entries[0]!.run_id)?.month).toBe(THIS);
  });

  it('M4: sent for approval: says why, links the request, offers the next month', async () => {
    const api = setup();
    Object.assign(api.run, { status: 'REVIEWED', approval_request_id: '92000000-0000-4000-8000-000000000009' });
    const { dialog } = await openDialog(api);
    const why = await within(dialog).findByText(new RegExp(`The ${en(THIS)} run was sent for approval and takes no new items`));
    expect(why).toHaveTextContent(`Or put it in the ${en(NEXT)} salary.`);
    expect(within(dialog).getByRole('link', { name: 'Open the approval request' })).toHaveAttribute(
      'href',
      `/requests/${api.run.approval_request_id}`,
    );
    expect(within(dialog).getByRole('button', { name: `Create the ${en(NEXT)} run` })).toBeInTheDocument();
  });

  it('M5: approved: offers the next month, and saves there once it is created', async () => {
    const api = setup();
    approveRun(api.db, api.run.id);
    const { user, dialog } = await openDialog(api);
    expect(await within(dialog).findByText(new RegExp(`The ${en(THIS)} run is approved and takes no new items`))).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: `Create the ${en(NEXT)} run` }));
    await within(dialog).findByText(`${en(NEXT)} · Draft`);
    await fill(user, dialog);
    expect(within(dialog).getByText(/will be deducted/)).toHaveTextContent(`from the ${en(NEXT)} salary`);
    await save(user, dialog);
    await waitFor(() => expect(api.db.entries).toHaveLength(1));
    // Even over a year end, the list shows the year the item landed in.
    expect(await screen.findByRole('list', itemsOf(NEXT))).toBeInTheDocument();
  });

  it('M6: locked: offers the next month', async () => {
    const api = setup();
    api.run.status = 'LOCKED';
    const { dialog } = await openDialog(api);
    expect(await within(dialog).findByText(new RegExp(`The ${en(THIS)} run is locked and doesn't change`))).toBeInTheDocument();
    expect(within(dialog).getByRole('button', { name: `Create the ${en(NEXT)} run` })).toBeInTheDocument();
  });

  it('M7: the run closed before saving (409): nothing typed is lost and the month is chosen again', async () => {
    const api = setup();
    const other = addRun(api.db, NEXT, 'DRAFT');
    const { user, dialog } = await openDialog(api);
    await monthSelect(dialog);
    await fill(user, dialog);
    await user.type(within(dialog).getByLabelText(/Note/), 'plate 1');
    api.run.status = 'REVIEWED';
    await save(user, dialog);
    expect(await within(dialog).findByText(/The run's status changed before saving/)).toBeInTheDocument();
    expect(within(dialog).getByLabelText(/^Type/)).toHaveValue('Traffic fine');
    expect(within(dialog).getByLabelText(/Amount in SAR/)).toHaveValue('150');
    expect(within(dialog).getByLabelText(/Note/)).toHaveValue('plate 1');
    // The only month left is not taken silently.
    const month = await monthSelect(dialog);
    expect(month).toHaveValue('');
    await save(user, dialog);
    expect(api.db.entries).toHaveLength(0);
    await user.selectOptions(month, NEXT);
    await save(user, dialog);
    await waitFor(() => expect(api.db.entries[0]).toMatchObject({ run_id: other.id, amount: 15_000, note: 'plate 1' }));
  });

  it('M8: not paid in that month: the reason is next to the month, the form stays', async () => {
    const api = setup();
    api.people.employees[0]!.status = 'INACTIVE';
    const { user, dialog } = await openDialog(api);
    await within(dialog).findByText(`${en(THIS)} · Draft`);
    await fill(user, dialog);
    await save(user, dialog);
    const month = within(dialog).getByRole('group', { name: 'Salary month' });
    expect(
      await within(month).findByText(`This employee isn't paid in ${en(THIS)}. Check the hire date or the end date.`),
    ).toBeInTheDocument();
    expect(within(dialog).getByLabelText(/Amount in SAR/)).toHaveValue('150');
    expect(api.db.entries).toHaveLength(0);
  });

  it('someone else creates the month first (409 DUPLICATE): the dialog goes on with it', async () => {
    const api = setup();
    api.db.runs.splice(api.db.runs.indexOf(api.run), 1);
    const { user, dialog } = await openDialog(api);
    const create = await within(dialog).findByRole('button', { name: `Create the ${en(THIS)} run` });
    addRun(api.db, THIS, 'DRAFT');
    await user.click(create);
    expect(await within(dialog).findByText(`${en(THIS)} · Draft`)).toBeInTheDocument();
    expect(api.db.runs).toHaveLength(2);
    expect(within(dialog).queryByText(/was created as a draft/)).toBeNull();
  });

  it('warns about the same item twice without blocking it; overtime promises no amount', async () => {
    const api = setup();
    await api.add('DEDUCTION', 'TRAFFIC_FINE', 15_000);
    const { user, dialog } = await openDialog(api);
    await within(dialog).findByText(`${en(THIS)} · Draft`);
    await fill(user, dialog);
    expect(await within(dialog).findByText(/already has an item with the same type and amount/)).toBeInTheDocument();
    await save(user, dialog);
    await waitFor(() => expect(api.db.entries).toHaveLength(2));

    await user.click(await screen.findByRole('button', { name: 'Add amount' }));
    const second = await screen.findByRole('dialog');
    await within(second).findByText(`${en(THIS)} · Draft`);
    await user.selectOptions(within(second).getByLabelText(/^Item/), 'OVERTIME');
    await user.type(within(second).getByLabelText(/Overtime hours/), '2:30');
    expect(within(second).getByText(/Overtime \(2:30\) will be added/)).toHaveTextContent(
      'The system prices it when the run is calculated.',
    );
    expect(within(second).getByRole('button', { name: 'Save hours' })).toBeInTheDocument();
  });
});

describe('the employee file', () => {
  it('a calculated month says the net is out of date, recalculates, and shows the new net', async () => {
    const api = setup();
    await api.calculate();
    const { user, dialog } = await openDialog(api, 'Add amount');
    expect(await within(dialog).findByText('It enters after the run is recalculated.')).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText(/^Type/), 'Bonus');
    await user.type(within(dialog).getByLabelText(/Amount in SAR/), '200');
    await user.click(within(dialog).getByRole('button', { name: 'Save addition' }));
    expect(await screen.findByText("Item saved, but it isn't in the net yet.")).toBeInTheDocument();
    const card = screen.getByRole('article', { name: `${en(THIS)} salary` });
    // 11,000.00 gross − 975.00 GOSI.
    expect(await within(card).findByText(/Net before the last change/)).toHaveTextContent('10,025.00');
    expect(within(card).getByText('This recalculates every employee in the run.')).toBeInTheDocument();
    await user.click(within(card).getByRole('button', { name: 'Recalculate the run now' }));
    expect(await within(card).findByText(/Net so far/)).toHaveTextContent('10,225.00');
    expect(within(card).queryByRole('button', { name: 'Recalculate the run now' })).toBeNull();
    expect(within(card).getByRole('link', { name: /Open payslip/ })).toHaveAttribute('href', PAYROLL_PATHS.payslip(api.run.id, api.employee.id));
  });

  it('deletes only after a confirmation, and only in an open month', async () => {
    const api = setup();
    await api.add('DEDUCTION', 'TRAFFIC_FINE', 15_000, 'plate 1');
    const locked = api.db.runs.find((run) => run.month === PREVIOUS)!;
    api.db.entries.push({ ...api.db.entries[0]!, id: 'locked-entry', run_id: locked.id });
    // One year on screen: January's "last month" would be in another one.
    const sameYear = PREVIOUS.slice(0, 4) === THIS.slice(0, 4);
    const { user } = renderScreen(<PayTab employee={api.employee} />, { client: api.client, permissions: ALL, locale: 'en' });
    const list = await screen.findByRole('list', itemsOf(THIS));
    if (sameYear) expect(screen.getByRole('list', itemsOf(PREVIOUS))).toBeInTheDocument();
    expect(within(list).getByText('Note: plate 1')).toBeInTheDocument();
    expect(screen.getAllByRole('button', { name: 'Delete Traffic fine' })).toHaveLength(1);
    await user.click(within(list).getByRole('button', { name: 'Delete Traffic fine' }));
    const confirm = await screen.findByRole('dialog', { name: `Delete “Traffic fine” from the ${en(THIS)} salary?` });
    expect(api.db.entries).toHaveLength(2);
    await user.click(within(confirm).getByRole('button', { name: 'Delete' }));
    expect(await screen.findByText('Item deleted.')).toBeInTheDocument();
    expect(api.db.entries.map((item) => item.id)).toEqual(['locked-entry']);
    await waitFor(() => expect(screen.queryByRole('button', { name: 'Delete Traffic fine' })).toBeNull());
  });

  it('previous salaries: locked months only, the year total, and no word that it was paid', async () => {
    const api = setup();
    await api.calculate();
    const { user } = renderScreen(<PayTab employee={api.employee} />, { client: api.client, permissions: ALL });
    await user.selectOptions(await screen.findByLabelText('السنة', undefined, { timeout: 5000 }), PREVIOUS.slice(0, 4));
    const table = await screen.findByRole('table', { name: 'الرواتب السابقة' });
    const rows = within(table).getAllByRole('row');
    expect(rows).toHaveLength(1 + 1 + 1);
    for (const row of rows.slice(1)) {
      expect(within(row).getByText('11,000.00')).toBeInTheDocument();
      expect(within(row).getByText('975.00')).toBeInTheDocument();
      expect(within(row).getByText('10,025.00')).toBeInTheDocument();
    }
    expect(within(rows[2]!).getByText('شهر واحد')).toBeInTheDocument();
    // This month was locked before payments were recorded (T-0150): it is called neither paid nor unpaid.
    expect(within(table).queryByText(/صرف/)).toBeNull();
    expect(screen.getByText(/والشهر الذي لا يذكر الصرف لم يُتابَع صرفه في النظام/)).toBeInTheDocument();
  });

  it('read only: the numbers without add, delete or recalculate', async () => {
    const api = setup();
    await api.calculate();
    await api.add('ADDITION', 'BONUS', 20_000);
    renderScreen(<PayTab employee={api.employee} />, { client: api.client, permissions: grantedPermissions(READ), locale: 'en' });
    expect(await screen.findByText(/Net before the last change/)).toBeInTheDocument();
    expect(await screen.findByRole('list', itemsOf(THIS))).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /Add deduction|Add amount|Delete|Recalculate/ })).toBeNull();
  });

  it('an employee without data reads the empty texts; a failed part leaves the others', async () => {
    const api = setup((db) => [
      http.get('*/v1/payroll/runs', () =>
        HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: 'req-7', details: [] } }, { status: 500 }),
      ),
      http.get('*/v1/payroll/employees/:id/pay-history', ({ params }) =>
        HttpResponse.json({
          employee_id: params.id,
          year: Number(db.today.slice(0, 4)),
          years: [],
          months: [],
          locked_totals: { months: 0, gross_amount: 0, deduction_amount: 0, net_amount: 0 },
        }),
      ),
    ]);
    renderScreen(<PayTab employee={api.employee} />, { client: api.client, permissions: ALL, locale: 'en' });
    expect(await screen.findByText('req-7')).toBeInTheDocument();
    expect(await screen.findByText(`No additions or deductions entered in ${THIS.slice(0, 4)}.`)).toBeInTheDocument();
    expect(screen.getByText('This employee has no locked month yet.')).toBeInTheDocument();
    expect(await screen.findByRole('heading', { name: 'Contract components' })).toBeInTheDocument();
  });

  it('403: one denied state for the whole tab, no buttons', async () => {
    const denied = () =>
      HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: null, details: [] } }, { status: 403 });
    const api = setup(() => [
      http.get('*/v1/payroll/employees/:id/pay', denied),
      http.get('*/v1/payroll/employees/:id/pay-history', denied),
      http.get('*/v1/payroll/runs', denied),
    ]);
    renderScreen(<PayTab employee={api.employee} />, { client: api.client });
    await waitFor(() => expect(screen.queryByRole('button', { name: 'إضافة حسم' })).toBeNull());
    expect(await screen.findAllByText('لا تملك صلاحية لعرض هذه الصفحة')).toHaveLength(1);
  });
});

describe('the same guard on the run page', () => {
  it('a changed run is refused when sent, says why, and goes after a recalculation', async () => {
    const api = setup();
    await api.calculate();
    const { user } = renderScreen(<PayrollRunPage runId={api.run.id} />, { client: api.client, permissions: ALL, locale: 'en' });
    const sendButton = () => screen.findByRole('button', { name: 'Reviewed — send for approval' }, DIALOG_WAIT);
    await sendButton();
    // The send button shows as soon as the run is read, but the run's items are read on their own. Were that read
    // still on its way when the item below is added, it would return the new item: the page then counts it as not
    // calculated and takes the send button away, often between finding the button and clicking it, so no dialog
    // opens (the CI flake of T-0244). Wait until the items were read, before anything is added.
    const sections = screen.getByRole('group', { name: 'Run sections' });
    await user.click(within(sections).getByRole('button', { name: 'Additions, deductions and overtime' }));
    await screen.findByRole('region', { name: 'Additions, deductions and overtime' }, DIALOG_WAIT);
    await user.click(within(sections).getByRole('button', { name: 'Employees' }));
    expect(screen.queryByRole('region', { name: 'Not calculated yet' })).toBeNull();
    // Another tab adds an item meanwhile.
    await api.add('ADDITION', 'BONUS', 20_000);
    // The button as rendered now (not a node a re-render may have replaced), enabled, then the dialog it opens.
    const button = await sendButton();
    await waitFor(() => expect(button).toBeEnabled(), DIALOG_WAIT);
    await user.click(button);
    const confirm = () => screen.findByRole('dialog', { name: 'Send this run for approval?' }, DIALOG_WAIT);
    await user.click(within(await confirm()).getByRole('button', { name: 'Yes, send for approval' }));
    // Said under the button that was pressed, with the focus on it (T-0184).
    const refused = (await screen.findByText('The run was not sent for approval.', {}, DIALOG_WAIT)).closest('[role="alert"]');
    expect(refused).toHaveTextContent('Press “Recalculate”');
    await waitFor(() => expect(refused).toHaveFocus());
    expect(screen.queryByRole('dialog')).toBeNull();
    // It counts the item when the list was read after it was added, and says "something changed" otherwise.
    expect(screen.getByRole('region', { name: 'Not calculated yet' })).toBeInTheDocument();
    expect(api.run.status).toBe('CALCULATED');
    // Known to be refused now: sending is not offered until the totals are new (T-0230).
    expect(screen.queryByRole('button', { name: 'Reviewed — send for approval' })).toBeNull();
    await user.click(screen.getByRole('button', { name: 'Recalculate' }));
    await waitFor(() => expect(screen.queryByRole('region', { name: 'Not calculated yet' })).toBeNull(), DIALOG_WAIT);
    expect(screen.queryByText('The run was not sent for approval.')).toBeNull();
    const again = await sendButton();
    await waitFor(() => expect(again).toBeEnabled(), DIALOG_WAIT);
    await user.click(again);
    await user.click(within(await confirm()).getByRole('button', { name: 'Yes, send for approval' }));
    expect(await screen.findByText('The run was sent for approval.', {}, DIALOG_WAIT)).toBeInTheDocument();
  });

  it('deleting on the run page asks first and raises the notice', async () => {
    const api = setup();
    await api.add('DEDUCTION', 'PHONE_BILL', 5_000);
    await api.calculate();
    const { user } = renderScreen(<PayrollRunPage runId={api.run.id} />, { client: api.client, permissions: ALL, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Additions, deductions and overtime' }));
    await user.click(await screen.findByRole('button', { name: /^Delete (?!the run)/ }));
    const confirm = await screen.findByRole('dialog', { name: `Delete “Phone bill” from the ${en(THIS)} salary?` });
    await user.click(within(confirm).getByRole('button', { name: 'Delete' }));
    expect(await screen.findByText('Not calculated yet: 1 deleted item')).toBeInTheDocument();
    expect(api.db.entries).toHaveLength(0);
  });
});

describe('payslip page', () => {
  it('links the employee file, names a company component, and downloads the PDF', async () => {
    const api = setup();
    const second = api.people.employees[1]!;
    await api.calculate();
    Object.assign(URL, { createObjectURL: vi.fn(() => 'blob:x'), revokeObjectURL: vi.fn() });
    const click = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => undefined);
    const { user } = renderScreen(<PayslipPage runId={api.run.id} employeeId={second.id} />, { client: api.client });
    expect(await screen.findByRole('rowheader', { name: 'بدل الاتصال' })).toBeInTheDocument();
    expect(screen.queryByText('PHONE')).toBeNull();
    expect(screen.getByRole('link', { name: 'ملف الموظف' })).toHaveAttribute('href', `/people/employees/${second.id}?tab=pay`);
    await user.click(screen.getByRole('button', { name: 'تنزيل PDF' }));
    await waitFor(() => expect(click).toHaveBeenCalledTimes(1));
    expect((click.mock.contexts[0] as HTMLAnchorElement).download).toBe(`payslip-${THIS}.pdf`);
    click.mockRestore();
  });
});
