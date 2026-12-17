import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { addCase, decideCase, linkDamageFiles, tellCase } from '@/mocks/custodyDamageMock';
import { createCustodyDb, createCustodyHandlers } from '@/mocks/custodyHandlers';
import { createFilesDb, createFilesHandlers, seedFile } from '@/mocks/filesHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { DamageCasePage } from './DamageCasePage';
import { DamageCasesPage } from './DamageCasesPage';
import { EmployeeCustodyTab } from './EmployeeCustody';
import { MyCustodyPage } from './MyCustodyPage';
import { DamageAtExit } from './damageUi';

// Damage and loss of items (T-0154 B3): HR opens and decides, the employee objects once, somebody else answers.
vi.setConfig({ testTimeout: 30_000 });

const HR = grantedPermissions([
  PERMISSION.employeeRead,
  PERMISSION.custodyAssetRead,
  PERMISSION.custodyAssignmentRead,
  PERMISSION.custodyAssignmentManage,
  PERMISSION.custodyDamageManage,
]);
const OFFICER = grantedPermissions([PERMISSION.employeeRead, PERMISSION.custodyAssignmentRead, PERMISSION.custodyAssignmentManage]);
const EMPLOYEE = grantedPermissions([PERMISSION.custodyAssignmentRead]);
const CAR = 'سيارة خدمة';

/** The car of employee 2 came back damaged. Signed in: employee 6 (HR), or employee 2 himself with `own`. */
function setup({ own = false, extra = [] }: { own?: boolean; extra?: RequestHandler[] } = {}) {
  const people = createPeopleDb({ count: 8 });
  const db = createCustodyDb({ people });
  const car = db.assignments[2]!;
  Object.assign(car, { status: 'RETURNED', returned_on: db.today, condition_in: 'DAMAGED' });
  db.meEmployeeId = own ? car.employee_id : people.employees[5]!.id;
  const me = http.get('*/v1/leave/me', () => HttpResponse.json({ employee_id: db.meEmployeeId }));
  const files = createFilesDb();
  linkDamageFiles(db, files);
  const client = createMockApiClient([...extra, me, ...createFilesHandlers(files), ...createPeopleHandlers(people), ...createCustodyHandlers(db)]);
  const open = () => addCase(db, car, { description: 'The front bumper is broken', estimated_cost: 120_000 });
  const untold = (recovery: 'PAYROLL' | 'DIRECT' = 'PAYROLL') => {
    const item = open();
    decideCase(item, { outcome: 'CHARGE', charge_amount: 120_000, recovery, reason: 'Driven without care' });
    return item;
  };
  /** Decided, and he was told: his time to object runs. */
  const charged = (recovery: 'PAYROLL' | 'DIRECT' = 'PAYROLL') => {
    const item = untold(recovery);
    tellCase(item, db.today, 'OPENED');
    return item;
  };
  const show = (ui: React.ReactNode, permissions = own ? EMPLOYEE : HR) => renderScreen(ui, { client, permissions, locale: 'en' });
  return { db, car, files, open, untold, charged, show, holder: people.employees[1]! };
}
const button = (name: string | RegExp) => screen.findByRole('button', { name });

beforeEach(() => window.history.replaceState(null, '', '/'));

describe('HR', () => {
  it('opens a case from the returned item and goes to it', async () => {
    const api = setup();
    const { user } = api.show(<EmployeeCustodyTab employeeId={api.car.employee_id} />);
    await user.click(await button(/^Open a damage or loss case/));
    const dialog = await screen.findByRole('dialog', { name: `Damage or loss case: ${CAR}` });
    // The book value is shown, never filled in.
    expect(within(dialog).getByText(/60,000.00/)).toBeVisible();
    expect(within(dialog).getByLabelText(/Estimated cost/)).toHaveValue('');
    expect(within(dialog).getByText(/decides nothing and asks no amount/)).toBeVisible();
    await user.click(within(dialog).getByRole('button', { name: 'Open the case' }));
    expect(api.db.damage.cases).toHaveLength(0);
    await user.type(within(dialog).getByLabelText(/What happened/), 'The front bumper is broken');
    await user.type(within(dialog).getByLabelText(/Estimated cost/), '1,200');
    await user.click(within(dialog).getByRole('button', { name: 'Open the case' }));
    await waitFor(() => expect(api.db.damage.cases).toHaveLength(1));
    expect(api.db.damage.cases[0]).toMatchObject({ cause: 'DAMAGED', estimated_cost: 120_000, status: 'OPEN' });
    expect(window.location.pathname).toBe(`/custody/damage-cases/${api.db.damage.cases[0]!.id}`);
  });

  it('who only hands out and takes back sees that a case exists, and no step on it', async () => {
    const api = setup();
    const first = api.show(<EmployeeCustodyTab employeeId={api.car.employee_id} />, OFFICER);
    expect(await screen.findByRole('rowheader', { name: new RegExp(CAR) })).toBeVisible();
    expect(screen.queryByRole('button', { name: /damage or loss case/ })).toBeNull();
    first.unmount();
    api.open();
    api.show(<EmployeeCustodyTab employeeId={api.car.employee_id} />, OFFICER);
    expect(await screen.findByText('Damage or loss case: Waits for the decision')).toBeVisible();
    expect(screen.queryByRole('link', { name: /Open the case/ })).toBeNull();
  });

  it('decides: reads what will happen first, then the employee may object', async () => {
    const api = setup();
    const item = api.open();
    const { user } = api.show(<DamageCasePage id={item.id} />);
    expect(await screen.findByText(/no amount was asked of the employee/)).toBeVisible();
    await user.click(await button('Decide'));
    const dialog = await screen.findByRole('dialog');
    expect(within(dialog).queryByText('What will happen?')).toBeNull();
    await user.click(within(dialog).getByRole('radio', { name: 'The employee pays an amount, from the salary' }));
    expect(within(dialog).getByText(/time to object starts on the day he is told.*He may object once/)).toBeVisible();
    // The number of days is the company's: no text names one.
    expect(within(dialog).getByText(/The number of days is a company setting/)).toBeVisible();
    expect(within(dialog).queryByText(/15|30/)).toBeNull();
    expect(within(dialog).getByText(/Nothing is deducted before he was told and his time is over/)).toBeVisible();
    expect(within(dialog).getByText(/At most five days' basic wage.*carried to the following months/)).toBeVisible();
    expect(within(dialog).getByText(/A second person with the right/)).toBeVisible();
    await user.type(within(dialog).getByLabelText(/Amount for the employee/), '1200.01');
    await user.type(within(dialog).getByLabelText(/Reason for the decision/), 'Driven without care');
    await user.click(within(dialog).getByRole('button', { name: 'Save the decision' }));
    expect(within(dialog).getByText('The amount is above the estimated cost.')).toBeVisible();
    expect(item.status).toBe('OPEN');
    await user.clear(within(dialog).getByLabelText(/Amount for the employee/));
    await user.type(within(dialog).getByLabelText(/Amount for the employee/), '1200');
    await user.click(within(dialog).getByRole('button', { name: 'Save the decision' }));
    expect(await screen.findByText(/or on the day you tell him yourself/)).toBeVisible();
    expect(item).toMatchObject({ status: 'CHARGED', charge_amount: 120_000, recovery: 'PAYROLL' });
    // Nobody told him yet: no day anywhere.
    expect(await screen.findByText(/his time to object has not started and nothing is deducted/)).toBeVisible();
    expect(screen.getByText('Not recorded yet')).toBeVisible();
    expect(screen.queryByText(/Last day/)).toBeNull();
    expect(screen.queryByText(/before the salary of/)).toBeNull();
  });

  it('records that he was told outside the system: the day and the way, then both last days stand there', async () => {
    const api = setup();
    const item = api.untold();
    const { user } = api.show(<DamageCasePage id={item.id} />);
    await user.click(await button('Record that he was told'));
    // Reading the case as HR tells nobody.
    expect(item.told_on).toBeUndefined();
    const dialog = await screen.findByRole('dialog', { name: 'Record that the employee was told' });
    expect(within(dialog).getByText(/sent from the employee’s account/)).toBeVisible();
    const day = within(dialog).getByLabelText(/Day he was told/);
    expect(day).toHaveValue('');
    await user.click(within(dialog).getByRole('button', { name: 'Record it' }));
    expect(within(dialog).getByText('Choose one.')).toBeVisible();
    await user.click(within(dialog).getByRole('radio', { name: 'Signed paper' }));
    fireEvent.change(day, { target: { value: '2026-12-01' } });
    await user.click(within(dialog).getByRole('button', { name: 'Record it' }));
    expect(await within(dialog).findByText('The day is before the decision.')).toBeVisible();
    fireEvent.change(day, { target: { value: api.db.today } });
    await user.click(within(dialog).getByRole('button', { name: 'Record it' }));
    expect(await screen.findByText(/the time to object started on that day/)).toBeVisible();
    expect(item).toMatchObject({ told_on: api.db.today, told_via: 'SIGNED_PAPER' });
    expect(screen.getByText('Last day to object inside the company')).toBeVisible();
    expect(screen.getByText('Last day to go to the labour court')).toBeVisible();
    expect(screen.getByText('Signed paper')).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Record that he was told' })).toBeNull();
    expect(screen.getByText(/^Nothing is deducted before the salary of/)).toBeVisible();
  });

  it('he opened it a moment before: nothing is recorded twice', async () => {
    const api = setup();
    const item = api.untold();
    const { user } = api.show(<DamageCasePage id={item.id} />);
    await user.click(await button('Record that he was told'));
    const dialog = await screen.findByRole('dialog');
    tellCase(item, api.db.today, 'OPENED');
    await user.click(within(dialog).getByRole('radio', { name: 'E-mail' }));
    fireEvent.change(within(dialog).getByLabelText(/Day he was told/), { target: { value: api.db.today } });
    await user.click(within(dialog).getByRole('button', { name: 'Record it' }));
    expect(await within(dialog).findByRole('alert')).toHaveTextContent(/recorded before that the employee was told/);
    expect(item.told_via).toBe('OPENED');
  });

  it('papers: added while the case is open or charged, closed cases take no more', async () => {
    const api = setup();
    const item = api.open();
    const first = api.show(<DamageCasePage id={item.id} />);
    expect(await button(/^Add a paper/)).toBeVisible();
    first.unmount();
    seedFile(api.files, 'custody_damage_case', item.id, { name: 'photo.jpg' });
    Object.assign(item, { status: 'NOT_CHARGED' });
    const { user } = api.show(<DamageCasePage id={item.id} />);
    await user.click(await screen.findByRole('button', { name: /Papers of the case/ }));
    const dialog = await screen.findByRole('dialog');
    expect((await within(dialog).findAllByText('photo.jpg'))[0]).toBeVisible();
    expect(within(dialog).getByText(/The case is closed, so its papers do not change/)).toBeVisible();
    expect(within(dialog).queryByRole('button', { name: /Remove/ })).toBeNull();
  });

  it('nothing for the employee to pay: no amount is asked for and no second person is needed', async () => {
    const api = setup();
    const item = api.open();
    const { user } = api.show(<DamageCasePage id={item.id} />);
    await user.click(await button('Decide'));
    const dialog = await screen.findByRole('dialog');
    await user.click(within(dialog).getByRole('radio', { name: 'Nothing for the employee to pay' }));
    expect(within(dialog).queryByLabelText(/Amount/)).toBeNull();
    expect(within(dialog).queryByText(/second person/)).toBeNull();
    await user.type(within(dialog).getByLabelText(/Reason/), 'Normal wear');
    await user.click(within(dialog).getByRole('button', { name: 'Save the decision' }));
    expect(await screen.findByText(/The decision is saved and the case is closed/)).toBeVisible();
    expect(item.status).toBe('NOT_CHARGED');
  });

  it('who decided is not offered the answer, and reads that a second person is needed', async () => {
    const api = setup();
    const item = api.charged();
    item.objection = { status: 'SUBMITTED', text: 'The brakes failed', submitted_at: '2026-12-06T07:00:00Z', answered_at: null, answer_reason: null };
    api.db.damage.decidedByMe.add(item.id);
    api.show(<DamageCasePage id={item.id} />);
    expect(await screen.findByText(/A second person with the right/)).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Answer the objection' })).toBeNull();
  });

  it('the server still refuses the decider when the screen did not know', async () => {
    const api = setup();
    const item = api.charged();
    item.objection = { status: 'SUBMITTED', text: 'The brakes failed', submitted_at: '2026-12-06T07:00:00Z', answered_at: null, answer_reason: null };
    const { user } = api.show(<DamageCasePage id={item.id} />);
    // A payment cannot be recorded while the objection waits.
    await user.click(await button('Answer the objection'));
    expect(screen.queryByRole('button', { name: 'Record the payment', hidden: true })).toBeNull();
    const dialog = await screen.findByRole('dialog');
    api.db.damage.decidedByMe.add(item.id);
    expect(within(dialog).getByText('The brakes failed')).toBeVisible();
    await user.click(within(dialog).getByRole('radio', { name: 'The amount stays as it is' }));
    await user.type(within(dialog).getByLabelText(/Reason for the answer/), 'The check found nothing');
    await user.click(within(dialog).getByRole('button', { name: 'Send the answer' }));
    expect(await within(dialog).findByRole('alert')).toHaveTextContent(/You decided this amount.*A second person with the right/);
    expect(within(dialog).queryByRole('button', { name: 'Send the answer' })).toBeNull();
    expect(item.objection.status).toBe('SUBMITTED');
  });

  it('somebody else lowers the amount', async () => {
    const api = setup();
    const item = api.charged();
    item.objection = { status: 'SUBMITTED', text: 'The brakes failed', submitted_at: '2026-12-06T07:00:00Z', answered_at: null, answer_reason: null };
    const { user } = api.show(<DamageCasePage id={item.id} />);
    await user.click(await button('Answer the objection'));
    const dialog = await screen.findByRole('dialog');
    await user.click(within(dialog).getByRole('radio', { name: 'Lower the amount' }));
    await user.type(within(dialog).getByLabelText(/New amount/), '500');
    await user.type(within(dialog).getByLabelText(/Reason for the answer/), 'Half of it was old');
    await user.click(within(dialog).getByRole('button', { name: 'Send the answer' }));
    expect(await screen.findByText('The answer was sent to the employee.')).toBeVisible();
    const money = await screen.findByRole('region', { name: 'The amount' });
    expect(within(money).getByText('Amount before the objection')).toBeVisible();
    expect(item).toMatchObject({ due_amount: 50_000, status: 'CHARGED' });
  });

  it('records the payment of the rest and warns that a run holds a part; a changed rest is refused', async () => {
    const api = setup();
    const item = api.charged();
    Object.assign(item, { deducted_amount: 75_000, in_payroll: 45_000, objection_deadline: '2026-01-01' });
    const { user } = api.show(<DamageCasePage id={item.id} />);
    await user.click(await button('Record the payment'));
    const dialog = await screen.findByRole('dialog');
    expect(within(dialog).getByText(/the run must be calculated again/)).toHaveTextContent('450.00');
    item.deducted_amount = 100_000;
    await user.click(within(dialog).getByRole('button', { name: 'Record the payment' }));
    expect(await within(dialog).findByRole('alert')).toHaveTextContent(/changed a moment ago, so nothing was recorded/);
    expect(item.status).toBe('CHARGED');
  });

  it('nobody acts on his own case as HR', async () => {
    const api = setup({ own: true });
    const item = api.open();
    api.show(<DamageCasePage id={item.id} />, HR);
    expect(await screen.findByText(/no amount is asked of you now/)).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Decide' })).toBeNull();
  });

  it('the list: what waits for a decision first, with the counts of the company', async () => {
    const api = setup();
    api.open();
    const { user } = api.show(<DamageCasesPage />);
    expect(await button('Wait for the decision (1)')).toHaveAttribute('aria-pressed', 'true');
    const row = (await screen.findByRole('link', { name: api.holder.full_name_en! })).closest('tr')!;
    expect(within(row).getByText('1,200.00')).toBeVisible();
    await user.click(await button('Objections to answer (0)'));
    expect(await screen.findByText('No objection waits for an answer')).toBeVisible();
  });

  it('the list: who was not told yet, and what came back without a case', async () => {
    const api = setup();
    const first = api.show(<DamageCasesPage />);
    await first.user.click(await button('Came back, no case yet (1)'));
    expect(await screen.findByRole('button', { name: /^Open a damage or loss case/ })).toBeVisible();
    first.unmount();
    api.untold();
    const { user } = api.show(<DamageCasesPage />);
    await user.click(await button('Employee not told (1)'));
    expect(await screen.findByText('Employee not told yet')).toBeVisible();
    await user.click(await button('Came back, no case yet (0)'));
    expect(await screen.findByText(/Everything that came back damaged.*has a case/)).toBeVisible();
  });

  it('at the end of service: what is open, and that the settlement does not take it', async () => {
    const api = setup();
    const item = api.charged();
    const first = api.show(<DamageAtExit employeeId={item.employee_id} />);
    expect(await screen.findByText(/does not take these amounts by itself.*may first need a decision or an answer to an objection/)).toBeVisible();
    expect(screen.getByRole('link', { name: `Open the case ${CAR}` })).toHaveAttribute('href', `/custody/damage-cases/${item.id}`);
    first.unmount();
    // The clearance paper waits for it, and says why.
    const { user } = api.show(<EmployeeCustodyTab employeeId={item.employee_id} />);
    await user.click(await button(/clearance/i));
    expect(await screen.findByText(/damage or loss case that is still open/)).toBeVisible();
  });
});

describe('the employee', () => {
  it('is told when he opens the case, not when he sees the list; only then a last day stands there', async () => {
    const api = setup({ own: true });
    const item = api.untold();
    const list = api.show(<MyCustodyPage />);
    const section = await screen.findByRole('region', { name: 'Damaged or lost items' });
    expect(within(section).getByText('Your time to object starts when you open the case.')).toBeVisible();
    expect(within(section).queryByText(/until/)).toBeNull();
    expect(item.told_on).toBeUndefined();
    list.unmount();

    api.show(<DamageCasePage id={item.id} />);
    expect(await screen.findByText(/you may object inside the company until/)).toBeVisible();
    expect(item).toMatchObject({ told_on: api.db.today, told_via: 'OPENED' });
    expect(screen.getByText('When you opened the case')).toBeVisible();
    expect(screen.getByText('Last day to go to the labour court')).toBeVisible();
    expect(screen.getByText(/two separate ways, each with its own last day/)).toBeVisible();
  });

  it('his opening could not be recorded: no day is shown, he may try again or object', async () => {
    let broken = true;
    const api = setup({ own: true, extra: [http.post('*/v1/custody/damage-cases/:id/seen', () => (broken ? HttpResponse.error() : undefined))] });
    const item = api.untold();
    const { user } = api.show(<DamageCasePage id={item.id} />);
    expect(await screen.findByText(/could not confirm that your opening/)).toBeVisible();
    expect(screen.getByText(/The time starts on the day you are told of the amount/)).toBeVisible();
    expect(screen.queryByText(/Last day/)).toBeNull();
    expect(screen.getByRole('button', { name: 'Object to the amount' })).toBeVisible();
    broken = false;
    await user.click(screen.getByRole('button', { name: 'Try again' }));
    expect(await screen.findByText('Last day to object inside the company')).toBeVisible();
    expect(screen.queryByText(/could not confirm/)).toBeNull();
  });

  it('opens the papers of his case and changes none', async () => {
    const api = setup({ own: true });
    const item = api.charged();
    seedFile(api.files, 'custody_damage_case', item.id, { name: 'photo.jpg' });
    const { user } = api.show(<DamageCasePage id={item.id} />);
    await user.click(await screen.findByRole('button', { name: /Papers of the case/ }));
    const dialog = await screen.findByRole('dialog');
    expect((await within(dialog).findAllByText('photo.jpg'))[0]).toBeVisible();
    expect(within(dialog).queryByRole('button', { name: /Remove|Choose/ })).toBeNull();
  });

  it('sees the amount on his page, reads why and until when, and objects once in his words', async () => {
    const api = setup({ own: true });
    const item = api.charged();
    const list = api.show(<MyCustodyPage />);
    const section = await screen.findByRole('region', { name: 'Damaged or lost items' });
    expect(within(section).getByText(/You may object until/)).toBeVisible();
    expect(within(section).getByRole('link', { name: `Open the case ${CAR}` })).toHaveAttribute('href', `/custody/damage-cases/${item.id}`);
    list.unmount();

    const { user } = api.show(<DamageCasePage id={item.id} />);
    expect(await screen.findByText('Driven without care')).toBeVisible();
    expect(screen.getByText(/^Nothing is deducted from your salary before that of/)).toBeVisible();
    await user.click(await button('Object to the amount'));
    const dialog = await screen.findByRole('dialog');
    expect(within(dialog).getByText('You may object once to this amount.')).toBeVisible();
    await user.click(within(dialog).getByRole('button', { name: 'Send the objection' }));
    expect(item.objection).toBeNull();
    await user.type(within(dialog).getByLabelText(/Why do you object/), 'The brakes failed');
    await user.click(within(dialog).getByRole('button', { name: 'Send the objection' }));
    await waitFor(() => expect(item.objection).toMatchObject({ status: 'SUBMITTED', text: 'The brakes failed' }));
    expect(await button('Take the objection back')).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Object to the amount' })).toBeNull();
  });

  it('too late: nothing is sent, and the words say so', async () => {
    const api = setup({ own: true });
    const item = api.charged();
    const { user } = api.show(<DamageCasePage id={item.id} />);
    await user.click(await button('Object to the amount'));
    const dialog = await screen.findByRole('dialog');
    item.objection_deadline = '2026-01-01';
    await user.type(within(dialog).getByLabelText(/Why do you object/), 'The brakes failed');
    await user.click(within(dialog).getByRole('button', { name: 'Send the objection' }));
    expect(await within(dialog).findByRole('alert')).toHaveTextContent(/The time to object is over, so nothing was sent/);
  });

  it('reads the answer, and that a direct charge never touches his salary', async () => {
    const api = setup({ own: true });
    const item = api.charged('DIRECT');
    item.objection = { status: 'REJECTED', text: 'The brakes failed', submitted_at: '2026-12-06T07:00:00Z', answered_at: '2026-12-08T07:00:00Z', answer_reason: 'The check found nothing' };
    api.show(<DamageCasePage id={item.id} />);
    expect(await screen.findByText('The check found nothing')).toBeVisible();
    expect(screen.getByText(/not deducted from your salary\. You pay the company directly/)).toBeVisible();
    expect(screen.queryByRole('button', { name: /object/i })).toBeNull();
  });

  it('a case that is not his does not exist for him', async () => {
    const api = setup({ extra: [http.get('*/v1/custody/damage-cases/:id', () => HttpResponse.json({ error: { code: 'NOT_FOUND', message: 'x', request_id: 'r', details: [] } }, { status: 404 }))] });
    api.show(<DamageCasePage id="x" />, EMPLOYEE);
    expect(await screen.findByText('There is no case here')).toBeVisible();
    expect(screen.getByRole('link', { name: 'Back to my custody' })).toBeVisible();
  });
});
