import { addDays, todayCivilDate } from '@datropix/date-utils';
import { fireEvent, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { membersOf } from '@/mocks/groupsHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { createSettingsHandlers } from '@/mocks/settingsHandlers';
import { createTimeDb, createTimeHandlers } from '@/mocks/timeHandlers';
import { addPolicy, linkPolicyGroups } from '@/mocks/timePoliciesHandlers';
import { renderScreen } from '@/test/fakeApi';
import { PoliciesPage, PolicyList } from './PoliciesPage';
import { EXCUSE_KINDS } from './policyModel';

vi.setConfig({ testTimeout: 30_000 });

const READ = [PERMISSION.timeAttendanceRead, PERMISSION.employeeRead];
const MANAGE = [...READ, PERMISSION.timeShiftManage];

function setup(extra: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 6 });
  const time = createTimeDb({ employees: people.employees, withPunches: false });
  type Call = { method: string; path: string; body: unknown };
  /** What was sent to be stored, and apart from it the conflict previews (they store nothing). */
  const sent: Call[] = [];
  const asked: Call[] = [];
  linkPolicyGroups(time.policies, (id) => {
    const group = people.groups.groups.find((candidate) => candidate.id === id);
    return group ? membersOf(people, group).map((member) => member.employee.id) : undefined;
  });
  const client = createMockApiClient([
    http.all('*/v1/time/policies*', async ({ request }) => {
      if (request.method !== 'GET') {
        const text = await request.clone().text();
        const url = new URL(request.url);
        const call = { method: request.method, path: url.pathname + url.search, body: text ? JSON.parse(text) : null };
        (url.pathname.endsWith('/conflicts') ? asked : sent).push(call);
      }
      return undefined;
    }),
    ...extra,
    ...createPeopleHandlers(people),
    ...createSettingsHandlers(),
    ...createTimeHandlers(time),
  ]);
  return { client, time, people, sent, asked };
}

function open(api: ReturnType<typeof setup>, permissions: readonly string[] = MANAGE, path = '/admin/time/policies', locale: 'en' | 'ar' = 'en') {
  window.history.replaceState(null, '', path);
  return renderScreen(<PoliciesPage />, { client: api.client, locale, permissions: grantedPermissions(permissions) });
}

const list = (name = 'Overtime policies in order') => screen.findByRole('list', { name });
const rows = (element: HTMLElement) => within(element).getAllByRole('listitem').map((item) => item.getAttribute('aria-label'));

beforeEach(() => window.history.replaceState(null, '', '/'));

/** The overtime item of the company as the payroll settings tell it. */
const overtimeItem = (over: object) =>
  http.get('*/v1/payroll/attendance-items', () =>
    HttpResponse.json({ items: [{ code: 'OVERTIME', base: [{ type: 'VARIABLE', key: 'FULL_PACKAGE' }], formula: { parts: [], sentence: { ar: 'معادلة', en: 'Own formula' } }, whole_formula: false, ...over }] }),
  );
const PAY = [PERMISSION.payrollRunRead, PERMISSION.payrollComponentManage];

describe('the overtime settings page (T-0237)', () => {
  it('counts the policies of every tab, also after one is added', async () => {
    const api = setup();
    const { user } = open(api);
    for (const name of ['Overtime 1', 'Excuses 1', 'Punch corrections 1']) expect(await screen.findByRole('tab', { name })).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'New overtime policy' }));
    const dialog = await screen.findByRole('dialog', { name: 'New overtime policy' });
    await user.type(within(dialog).getByLabelText(/^Policy name/), 'Second');
    await user.click(within(dialog).getByRole('radio', { name: 'All employees' }));
    await user.click(within(dialog).getByRole('button', { name: /^Save/ }));
    expect(await screen.findByRole('tab', { name: 'Overtime 2' })).toBeInTheDocument();
  });

  it('shows no number for a tab that could not be read', async () => {
    open(setup([http.get('*/v1/time/policies', ({ request }) => (request.url.includes('EXCUSE') ? HttpResponse.json({}, { status: 500 }) : undefined))]));
    expect(await screen.findByRole('tab', { name: 'Punch corrections 1' })).toBeInTheDocument();
    expect(screen.getByRole('tab', { name: 'Excuses' })).toBeInTheDocument();
  });

  it('links to the approval of the requests and to the overtime item, each only for who may open it', async () => {
    const types = http.get('*/v1/approvals/request-types', () => HttpResponse.json({ items: [{ id: 'type-9', code: 'overtime_request' }] }));
    const { unmount } = open(setup([types]), [...MANAGE, PERMISSION.approvalsTypeManage, ...PAY]);
    await waitFor(() => expect(screen.getByRole('link', { name: /^Approval of overtime requests/ })).toHaveAttribute('href', '/admin/request-types/type-9?tab=paths'));
    expect(screen.getByRole('link', { name: /^Overtime in the payroll run/ })).toHaveAttribute('href', '/admin/settings/pay-components?tab=additions&item=OVERTIME');
    unmount();
    open(setup([types]));
    await list();
    expect(screen.queryByRole('heading', { name: 'Related settings' })).not.toBeInTheDocument();
  });

  it('says how an hour is worked out with the chosen rate, and what the company prices it from', async () => {
    const api = setup([overtimeItem({})]);
    const { user } = open(api, [...MANAGE, ...PAY]);
    await user.click(await screen.findByRole('button', { name: 'New overtime policy' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'New overtime policy' }));
    expect(await dialog.findByText(/at the rate 1\.5 an hour of overtime is SAR 31\.25\.$/)).toBeInTheDocument();
    await user.click(dialog.getByRole('radio', { name: 'Double 2' }));
    expect(dialog.getByText(/at the rate 2 an hour of overtime is SAR 37\.50\.$/)).toBeInTheDocument();
    expect(await dialog.findByText('Your current setting: the full wage')).toBeInTheDocument();
    // No example below the law or before a number is typed.
    await user.click(dialog.getByRole('radio', { name: 'Another rate you set' }));
    expect(dialog.queryByText(/an hour of overtime is SAR/)).not.toBeInTheDocument();
    await user.type(dialog.getByLabelText(/^Rate/), '1.75');
    expect(dialog.getByText(/at the rate 1\.75 an hour of overtime is SAR 34\.38\.$/)).toBeInTheDocument();
  });

  it('never says less than the law pays: priced from the basic wage, the minimum counts', async () => {
    const { user } = open(setup([overtimeItem({ base: [{ type: 'VARIABLE', key: 'BASIC_SALARY' }] })]), [...MANAGE, ...PAY]);
    await user.click(await screen.findByRole('button', { name: 'New overtime policy' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'New overtime policy' }));
    expect(await dialog.findByText('Your current setting: the basic wage')).toBeInTheDocument();
    expect(dialog.getByText(/^It never pays less than the law: an hour of the full wage and 50% of an hour of the basic wage/)).toBeInTheDocument();
    expect(dialog.getByText(/at the rate 1\.5, your setting gives SAR 18\.75 and SAR 31\.25 is paid\.$/)).toBeInTheDocument();
    await user.click(dialog.getByRole('radio', { name: 'Another rate you set' }));
    await user.type(dialog.getByLabelText(/^Rate/), '3');
    expect(dialog.getByText(/at the rate 3, your setting gives SAR 37\.50 and SAR 37\.50 is paid\.$/)).toBeInTheDocument();
  });

  it('says so when the company wrote a formula of its own, and nothing of it to who may not read payroll', async () => {
    const own = overtimeItem({ base: [], whole_formula: true });
    const first = open(setup([own]), [...MANAGE, ...PAY]);
    await first.user.click(await screen.findByRole('button', { name: 'New overtime policy' }));
    expect(await screen.findByText('Your current setting: Own formula')).toBeInTheDocument();
    expect(screen.getByText(/^The company wrote its own formula for overtime.*never pays less than that minimum\.$/)).toBeInTheDocument();
    expect(screen.queryByText(/an hour of overtime is SAR/)).not.toBeInTheDocument();
    first.unmount();
    const second = open(setup([own]));
    await second.user.click(await screen.findByRole('button', { name: 'New overtime policy' }));
    expect(await screen.findByText('How overtime is worked out')).toBeInTheDocument();
    expect(screen.queryByText(/^Your current setting/)).not.toBeInTheDocument();
  });
});

describe('attendance policies page (T-0237)', () => {
  it('first open shows the default policy, says the higher one wins, and that time off is stored but not applied yet', async () => {
    const api = setup();
    open(api);
    const policies = await list();
    expect(rows(policies)).toEqual(['السياسة الافتراضية']);
    expect(within(policies).getByText('All employees')).toBeInTheDocument();
    expect(within(policies).getByText('Employees today').nextSibling).toHaveTextContent(/^\d+$/);
    expect(within(policies).getByText('Paid 1.5')).toBeInTheDocument();
    expect(within(policies).getByText('Not limited')).toBeInTheDocument();
    expect(screen.getByText(/only the highest one in the list applies to him/)).toBeInTheDocument();
    const box = screen.getByRole('region', { name: 'How long time off for overtime stays valid' });
    expect(await within(box).findByText(/^Days the time off can be used: 90\./)).toBeInTheDocument();
    expect(within(box).getByText(/saved now but not applied yet/)).toBeInTheDocument();
    expect(screen.getByRole('tab', { name: /^Overtime/ })).toHaveAttribute('aria-selected', 'true');
  });

  it('adds a policy for one department; a rate below the law is said while typing and never sent', async () => {
    const api = setup();
    const { user } = open(api);
    await list();
    await user.click(screen.getByRole('button', { name: 'New overtime policy' }));
    const dialog = await screen.findByRole('dialog', { name: 'New overtime policy' });
    await user.type(within(dialog).getByLabelText(/^Policy name/), 'Warehouse');
    await user.click(within(dialog).getByRole('radio', { name: 'Departments, groups or employees I choose' }));
    await user.click(await within(dialog).findByRole('checkbox', { name: 'Riyadh Branch' }));
    await user.click(within(dialog).getByRole('radio', { name: 'Another rate you set' }));
    await user.type(within(dialog).getByLabelText(/^Rate/), '1.25');
    expect(await within(dialog).findByText(/The rate cannot be below 1\.5.*Article 107/)).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(within(dialog).getByLabelText(/^Rate/)).toHaveAttribute('aria-invalid', 'true');
    expect(api.sent).toEqual([]);
    await user.clear(within(dialog).getByLabelText(/^Rate/));
    await user.type(within(dialog).getByLabelText(/^Rate/), '1.75');
    await user.click(within(dialog).getByRole('checkbox', { name: 'Cap the overtime hours' }));
    await user.type(within(dialog).getByLabelText(/^A month/), '20:30');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    // A new policy that names people goes above the default one for everybody: it applies to them at once, so there is
    // nothing to report and the first press saves.
    expect(await screen.findByText('Policy “Warehouse” saved.')).toBeInTheDocument();
    expect(api.asked).toHaveLength(1);
    expect(api.sent).toHaveLength(1);
    expect(api.sent[0]!.body).toMatchObject({
      kind: 'OVERTIME',
      name: 'Warehouse',
      applies_to_all: false,
      employee_ids: [],
      overtime: { money: { enabled: true, rate: 'CUSTOM', multiplier_bp: 17_500 }, limits: { daily_minutes: null, weekly_minutes: null, monthly_minutes: 1230 } },
    });
    const policies = await list();
    await waitFor(() => expect(rows(policies)).toEqual(['Warehouse', 'السياسة الافتراضية']));
    expect(within(policies).getByText('Paid 1.75')).toBeInTheDocument();
    expect(within(policies).getByText('Monthly limit 20 hours 30 minutes')).toBeInTheDocument();
    // It applies to the department it names; nobody is named by a policy that does not apply.
    expect(within(within(policies).getByRole('listitem', { name: 'Warehouse' })).getByText('Employees today').nextSibling).toHaveTextContent(/^[1-9]\d*$/);
    expect(screen.queryByRole('region', { name: /^Employees named by a policy that does not apply/ })).toBeNull();
  });

  it('moves a policy up with the button and sends every id of the kind in the new order', async () => {
    const api = setup();
    addPolicy(api.time.policies, 'OVERTIME');
    const second = addPolicy(api.time.policies, 'OVERTIME', { name: 'Drivers', applies_to_all: false, employee_ids: [api.people.employees[2]!.id] });
    const { user } = open(api);
    const policies = await list();
    expect(rows(policies)).toEqual(['السياسة الافتراضية', 'Drivers']);
    expect(within(policies).getByRole('button', { name: 'Move السياسة الافتراضية up' })).toBeDisabled();
    await user.click(within(policies).getByRole('button', { name: 'Move Drivers up' }));
    expect(await screen.findByText('“Drivers” is now number 1.')).toBeInTheDocument();
    expect(rows(await list())).toEqual(['Drivers', 'السياسة الافتراضية']);
    expect(api.sent.at(-1)).toMatchObject({ path: '/v1/time/policies/order', body: { kind: 'OVERTIME', policy_ids: [second.id, api.time.policies.items[0]!.id] } });
  });

  it('a drop puts the dragged policy where it lands', async () => {
    const api = setup();
    addPolicy(api.time.policies, 'EXCUSE');
    addPolicy(api.time.policies, 'EXCUSE', { name: 'Sales', applies_to_all: false, employee_ids: [api.people.employees[1]!.id] });
    addPolicy(api.time.policies, 'EXCUSE', { name: 'Night', applies_to_all: false, employee_ids: [api.people.employees[2]!.id] });
    open(api, MANAGE, '/admin/time/policies?kind=EXCUSE');
    const policies = await list('Excuse policies in order');
    const [first, , third] = within(policies).getAllByRole('listitem');
    const transfer = { effectAllowed: '', setData: () => undefined };
    fireEvent.dragStart(third!, { dataTransfer: transfer });
    fireEvent.dragOver(first!, { dataTransfer: transfer });
    fireEvent.drop(first!, { dataTransfer: transfer });
    await waitFor(async () => expect(rows(await list('Excuse policies in order'))).toEqual(['Night', 'السياسة الافتراضية', 'Sales']));
  });

  it('the last policy of a kind cannot be deleted, and the dialog says why; another one can', async () => {
    const api = setup();
    const { user } = open(api, MANAGE, '/admin/time/policies?kind=PUNCH_CORRECTION');
    const policies = await list('Punch-correction policies in order');
    await user.click(within(policies).getByRole('button', { name: 'Delete السياسة الافتراضية' }));
    const dialog = await screen.findByRole('dialog', { name: 'Delete policy “السياسة الافتراضية”' });
    expect(within(dialog).getByText(/This is the last policy of its kind and cannot be deleted/)).toBeInTheDocument();
    expect(within(dialog).queryByRole('button', { name: 'Delete policy' })).toBeNull();
    await user.keyboard('{Escape}');
    addPolicy(api.time.policies, 'PUNCH_CORRECTION', { name: 'Field', applies_to_all: false, employee_ids: [api.people.employees[1]!.id] });
    await user.click(screen.getByRole('tab', { name: /^Overtime/ }));
    await user.click(screen.getByRole('tab', { name: /^Punch corrections/ }));
    await user.click(within(await list('Punch-correction policies in order')).getByRole('button', { name: 'Delete Field' }));
    await user.click(within(await screen.findByRole('dialog', { name: 'Delete policy “Field”' })).getByRole('button', { name: 'Delete policy' }));
    expect(await screen.findByText('Policy “Field” deleted.')).toBeInTheDocument();
  });

  it('a delete the server refuses as the last one is said in our words', async () => {
    const last = { error: { code: 'CONFLICT', message: 'x', request_id: null, details: [{ field: 'id', code: 'LAST_POLICY' }] } };
    const api = setup([http.delete('*/v1/time/policies/:id', () => HttpResponse.json(last, { status: 409 }))]);
    addPolicy(api.time.policies, 'OVERTIME');
    addPolicy(api.time.policies, 'OVERTIME', { name: 'Drivers', applies_to_all: false, employee_ids: [api.people.employees[2]!.id] });
    const { user } = open(api);
    await user.click(within(await list()).getByRole('button', { name: 'Delete Drivers' }));
    const dialog = await screen.findByRole('dialog', { name: 'Delete policy “Drivers”' });
    await user.click(within(dialog).getByRole('button', { name: 'Delete policy' }));
    expect(await within(dialog).findByText(/This is the last policy of its kind and cannot be deleted/)).toBeInTheDocument();
  });

  it('punch-correction form: monthly cap and window, empty means no limit', async () => {
    const api = setup();
    const { user } = open(api, MANAGE, '/admin/time/policies?kind=PUNCH_CORRECTION');
    await list('Punch-correction policies in order');
    await user.click(screen.getByRole('button', { name: 'New punch-correction policy' }));
    const dialog = await screen.findByRole('dialog', { name: 'New punch-correction policy' });
    await user.type(within(dialog).getByLabelText(/^Policy name/), 'Field');
    await user.click(within(dialog).getByRole('radio', { name: 'All employees' }));
    await user.type(within(dialog).getByLabelText(/^Requests a month/), '500');
    await user.type(within(dialog).getByLabelText(/^Days to send/), '3');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await within(dialog).findByText('The value is out of the allowed range.')).toBeInTheDocument();
    await user.clear(within(dialog).getByLabelText(/^Requests a month/));
    await user.type(within(dialog).getByLabelText(/^Requests a month/), '4');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Policy “Field” saved.')).toBeInTheDocument();
    expect(api.sent[0]!.body).toMatchObject({ punch_correction: { monthly_requests: 4, submit_within_days: 3 } });
    const policies = await list('Punch-correction policies in order');
    expect(within(policies).getByText('Requests a month: 4 · Days after the work day to send: 3')).toBeInTheDocument();
    // A new policy for everybody goes to the bottom: the one that was there stays the rule.
    await waitFor(() => expect(rows(policies)).toEqual(['السياسة الافتراضية', 'Field']));
  });

  it('excuse form: kinds, reasons and limits of each allowed reason', async () => {
    const api = setup();
    const { user } = open(api, MANAGE, '/admin/time/policies?kind=EXCUSE');
    await list('Excuse policies in order');
    await user.click(screen.getByRole('button', { name: 'New excuse policy' }));
    const dialog = await screen.findByRole('dialog', { name: 'New excuse policy' });
    await user.type(within(dialog).getByLabelText(/^Policy name/), 'Office');
    await user.click(within(dialog).getByRole('radio', { name: 'All employees' }));
    await user.click(within(dialog).getByRole('checkbox', { name: 'A whole day' }));
    await user.click(within(dialog).getByRole('radio', { name: 'For work reasons only' }));
    expect(within(dialog).queryByRole('group', { name: 'Limits of personal reasons' })).toBeNull();
    const work = within(dialog).getByRole('group', { name: 'Limits of work reasons' });
    await user.type(within(work).getByLabelText(/^Hours a day/), '2');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Policy “Office” saved.')).toBeInTheDocument();
    expect(api.sent[0]!.body).toMatchObject({
      excuse: {
        kinds: ['LATE_ARRIVAL', 'EARLY_LEAVE', 'MID_DAY'],
        reasons: 'WORK_ONLY',
        personal: null,
        work: { monthly_requests: null, monthly_minutes: null, daily_minutes: 120, past_days: null },
      },
    });
  });

  it('changes how long time off stays valid (1–365)', async () => {
    const api = setup();
    const { user } = open(api);
    const box = await screen.findByRole('region', { name: 'How long time off for overtime stays valid' });
    await user.click(await within(box).findByRole('button', { name: 'Change the days' }));
    const dialog = await screen.findByRole('dialog', { name: 'How long time off for overtime stays valid' });
    const days = within(dialog).getByLabelText(/^Days/);
    await user.clear(days);
    await user.type(days, '400');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(days).toHaveAttribute('aria-invalid', 'true');
    await user.clear(days);
    await user.type(days, '120');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await within(box).findByText(/^Days the time off can be used: 120\./)).toBeInTheDocument();
  });

  it('a reader sees the list without any button that changes it', async () => {
    const api = setup();
    open(api, READ);
    const policies = await list();
    expect(within(policies).queryAllByRole('button')).toEqual([]);
    expect(screen.queryByRole('button', { name: 'New overtime policy' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'Change the days' })).toBeNull();
  });

  it('the server says no: the denied state', async () => {
    const denied = () => HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: null, details: [] } }, { status: 403 });
    open(setup([http.get('*/v1/time/policies', denied)]), []);
    expect(await screen.findByText("You don't have access to this page")).toBeInTheDocument();
  });

  it('an employee group is a target: chosen in the form, sent as group_ids, counted on the list', async () => {
    const api = setup();
    const committee = api.people.groups.groups.find((group) => group.name_en === 'Safety committee')!;
    const inGroup = membersOf(api.people, committee).map((member) => member.employee.id);
    // The company's excuse policies name people only (no policy for everybody above the new one).
    const outsider = api.people.employees.find((employee) => employee.status === 'ACTIVE' && !inGroup.includes(employee.id))!;
    addPolicy(api.time.policies, 'EXCUSE', { name: 'Sales', applies_to_all: false, employee_ids: [outsider.id] });
    const { user } = open(api, MANAGE, '/admin/time/policies?kind=EXCUSE');
    await list('Excuse policies in order');
    await user.click(screen.getByRole('button', { name: 'New excuse policy' }));
    const dialog = await screen.findByRole('dialog', { name: 'New excuse policy' });
    await user.type(within(dialog).getByLabelText(/^Policy name/), 'Committee');
    await user.click(within(dialog).getByRole('radio', { name: 'Departments, groups or employees I choose' }));
    const groups = within(dialog).getByRole('group', { name: 'Employee groups' });
    await user.click(await within(groups).findByRole('checkbox', { name: 'Safety committee' }));
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Policy “Committee” saved.')).toBeInTheDocument();
    // Asked first whom it would name twice (nobody), then saved in the same press.
    expect(api.asked).toHaveLength(1);
    expect(api.asked[0]).toMatchObject({ path: '/v1/time/policies/conflicts', body: { group_ids: [committee.id] } });
    expect(api.sent).toHaveLength(1);
    expect(api.sent[0]!.body).toMatchObject({ kind: 'EXCUSE', applies_to_all: false, group_ids: [committee.id], org_unit_ids: [], employee_ids: [] });
    const members = inGroup.length;
    expect(members).toBeGreaterThan(0);
    const policies = await list('Excuse policies in order');
    expect(await within(policies).findByText(`Chosen groups: 1 · Employees it applies to today: ${members}`)).toBeInTheDocument();
  });

  it('the list reports who two policies both name and which one applies', async () => {
    const api = setup();
    const person = api.people.employees[2]!;
    addPolicy(api.time.policies, 'EXCUSE', { name: 'Sales', applies_to_all: false, employee_ids: [person.id] });
    addPolicy(api.time.policies, 'EXCUSE', { name: 'Night', applies_to_all: false, employee_ids: [person.id] });
    addPolicy(api.time.policies, 'EXCUSE');
    open(api, READ, '/admin/time/policies?kind=EXCUSE');
    const report = await screen.findByRole('region', { name: 'Employees named by a policy that does not apply to them: 1' });
    expect(within(report).getByText(/Only the highest policy in the list that covers an employee applies to him, also when that policy covers everybody\. Nothing is refused/)).toBeInTheDocument();
    const lines = within(report).getByRole('list', { name: 'Who is named by a policy that does not apply, and which policy applies' });
    expect(within(lines).getByText('Employees: 1. Applies: policy “Sales”. Names them and does not apply: policy “Night”.')).toBeInTheDocument();
    expect(await within(lines).findByText(new RegExp(person.full_name_en))).toBeInTheDocument();
    // It also says that the excuse policy is applied to requests now, and that two choices change how a day is counted.
    expect(screen.getByText(/A short-absence request is checked against the employee's excuse policy/)).toBeInTheDocument();
    expect(screen.getByText(/Two choices change how a day is counted/)).toBeInTheDocument();
  });

  it('a group whose personal data the reader may not see hides the count and the report, and says so', async () => {
    const api = setup();
    const committee = api.people.groups.groups.find((group) => group.name_en === 'Safety committee')!;
    api.time.policies.groups = { ...api.time.policies.groups!, hidden: new Set([committee.id]) };
    addPolicy(api.time.policies, 'EXCUSE');
    addPolicy(api.time.policies, 'EXCUSE', { name: 'Committee', applies_to_all: false, group_ids: [committee.id] });
    open(api, READ, '/admin/time/policies?kind=EXCUSE');
    expect(await screen.findByText('Who is named by a policy that does not apply cannot be shown')).toBeInTheDocument();
    expect(screen.getByText(/names a group that reads personal data you may not see, so nobody is counted or listed/)).toBeInTheDocument();
    const policies = await list('Excuse policies in order');
    expect(within(policies).getAllByText(/Number of employees hidden/)).toHaveLength(2);
    expect(within(policies).queryByText(/Employees it applies to today/)).toBeNull();
    expect(screen.queryByRole('region', { name: /^Employees named by a policy that does not apply/ })).toBeNull();
  });

  it('before saving, with such a group in a saved policy: the draft report counts and names nobody, says why, and the save still goes', async () => {
    const api = setup();
    const committee = api.people.groups.groups.find((group) => group.name_en === 'Safety committee')!;
    api.time.policies.groups = { ...api.time.policies.groups!, hidden: new Set([committee.id]) };
    addPolicy(api.time.policies, 'EXCUSE', { name: 'Committee', applies_to_all: false, group_ids: [committee.id] });
    const person = api.people.employees[2]!;
    const { user } = open(api, MANAGE, '/admin/time/policies?kind=EXCUSE');
    await list('Excuse policies in order');
    await user.click(screen.getByRole('button', { name: 'New excuse policy' }));
    const dialog = await screen.findByRole('dialog', { name: 'New excuse policy' });
    await user.type(within(dialog).getByLabelText(/^Policy name/), 'Night');
    await user.click(within(dialog).getByRole('radio', { name: 'Departments, groups or employees I choose' }));
    const picker = within(dialog).getByRole('combobox', { name: /^Employee/ });
    await waitFor(() => expect(within(picker).getAllByRole('option').length).toBeGreaterThan(1));
    await user.selectOptions(picker, person.id);
    await user.click(within(dialog).getByRole('button', { name: 'Add the employee' }));
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    const said = await within(dialog).findByRole('alert');
    expect(within(said).getByText('Who is named by a policy that does not apply cannot be shown')).toBeInTheDocument();
    expect(within(said).getByText(/so nobody is counted or listed\. The order still decides: the higher policy applies\. You can still save\.$/)).toBeInTheDocument();
    expect(within(dialog).queryByRole('region', { name: /^If you save/ })).toBeNull();
    expect(within(said).queryByText(/^Employees: /)).toBeNull();
    expect(api.sent).toEqual([]);
    await user.click(within(dialog).getByRole('button', { name: 'Save anyway' }));
    expect(await screen.findByText('Policy “Night” saved.')).toBeInTheDocument();
    expect(api.sent).toHaveLength(1);
  });

  it('before saving: a draft that names somebody another policy names shows the report first, and saves on the second press', async () => {
    const api = setup();
    const person = api.people.employees[2]!;
    addPolicy(api.time.policies, 'EXCUSE');
    addPolicy(api.time.policies, 'EXCUSE', { name: 'Sales', applies_to_all: false, employee_ids: [person.id] });
    api.time.policies.items[0]!.position = 2;
    api.time.policies.items[1]!.position = 1;
    const { user } = open(api, MANAGE, '/admin/time/policies?kind=EXCUSE');
    await list('Excuse policies in order');
    await user.click(screen.getByRole('button', { name: 'New excuse policy' }));
    const dialog = await screen.findByRole('dialog', { name: 'New excuse policy' });
    await user.type(within(dialog).getByLabelText(/^Policy name/), 'Night');
    await user.click(within(dialog).getByRole('radio', { name: 'Departments, groups or employees I choose' }));
    const picker = within(dialog).getByRole('combobox', { name: /^Employee/ });
    await waitFor(() => expect(within(picker).getAllByRole('option').length).toBeGreaterThan(1));
    await user.selectOptions(picker, person.id);
    await user.click(within(dialog).getByRole('button', { name: 'Add the employee' }));
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    const report = await within(dialog).findByRole('region', { name: 'If you save, employees named by a policy that does not apply to them: 1' });
    expect(
      within(report).getByText('Employees: 1. Applies: policy “Sales”. Names them and does not apply: policy “Night” (this one, not saved yet).'),
    ).toBeInTheDocument();
    expect(within(dialog).getByText(/^Nothing is saved yet\. Press “Save anyway”/)).toBeInTheDocument();
    expect(api.sent).toEqual([]);
    expect(api.asked).toHaveLength(1);
    // A change of the form takes the report away: what was asked about is no longer what would be saved.
    await user.type(within(dialog).getByLabelText(/^Policy name/), ' shift');
    expect(within(dialog).queryByRole('region', { name: /^If you save/ })).toBeNull();
    expect(within(dialog).queryByRole('button', { name: 'Save anyway' })).toBeNull();
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    await within(dialog).findByRole('region', { name: 'If you save, employees named by a policy that does not apply to them: 1' });
    await user.click(within(dialog).getByRole('button', { name: 'Save anyway' }));
    expect(await screen.findByText('Policy “Night shift” saved.')).toBeInTheDocument();
    expect(api.asked).toHaveLength(2);
    expect(api.sent).toHaveLength(1);
    expect(api.sent[0]).toMatchObject({ method: 'POST', path: '/v1/time/policies', body: { name: 'Night shift', employee_ids: [person.id] } });
    expect(await screen.findByRole('region', { name: 'Employees named by a policy that does not apply to them: 1' })).toBeInTheDocument();
  });

  it('changing a policy asks about it in its own place (policy_id), and a preview that fails does not block the save', async () => {
    const down = () => HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: null, details: [] } }, { status: 500 });
    const api = setup([http.post('*/v1/time/policies/conflicts', down)]);
    addPolicy(api.time.policies, 'EXCUSE');
    const sales = addPolicy(api.time.policies, 'EXCUSE', { name: 'Sales', applies_to_all: false, employee_ids: [api.people.employees[2]!.id] });
    const { user } = open(api, MANAGE, '/admin/time/policies?kind=EXCUSE');
    await user.click(within(await list('Excuse policies in order')).getByRole('button', { name: 'Edit Sales' }));
    const dialog = await screen.findByRole('dialog', { name: 'Edit policy “Sales”' });
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await within(dialog).findByText(/^We could not check whether this policy names employees a higher policy applies to/)).toBeInTheDocument();
    expect(api.asked[0]!.path).toBe(`/v1/time/policies/conflicts?policy_id=${sales.id}`);
    expect(api.sent).toEqual([]);
    await user.click(within(dialog).getByRole('button', { name: 'Save anyway' }));
    expect(await screen.findByText('Policy “Sales” saved.')).toBeInTheDocument();
    expect(api.sent).toHaveLength(1);
  });

  const WHOLE = /^Lateness beyond the grace counts in full/;
  const today = todayCivilDate();
  const lately = (from: string | undefined) => ({
    kinds: [...EXCUSE_KINDS],
    reasons: 'PERSONAL_AND_WORK' as const,
    personal: null,
    work: null,
    whole_lateness_over_grace: true,
    ...(from ? { whole_lateness_from: from } : {}),
  });

  it('the excuse form says what the whole day and the whole lateness do, and sends the start day, today unless changed', async () => {
    const api = setup();
    const { user } = open(api, MANAGE, '/admin/time/policies?kind=EXCUSE');
    await list('Excuse policies in order');
    await user.click(screen.getByRole('button', { name: 'New excuse policy' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'New excuse policy' }));
    expect(dialog.getByText(/a day without a punch is an excused absence: nothing is deducted for it and no leave balance is used/)).toBeInTheDocument();
    expect(dialog.queryByLabelText(/^Counts from/)).toBeNull();
    await user.type(dialog.getByLabelText(/^Policy name/), 'Office');
    await user.click(dialog.getByRole('radio', { name: 'All employees' }));
    await user.click(dialog.getByRole('checkbox', { name: WHOLE }));
    expect(dialog.getByText(/^This raises the lateness deduction/)).toBeInTheDocument();
    expect(dialog.queryByText(/not applied yet|not accepted yet/)).toBeNull();
    const from = dialog.getByLabelText(/^Counts from/);
    expect(from).toHaveValue(today);
    expect(dialog.queryByText(/until yesterday are counted again/)).toBeNull();
    fireEvent.change(from, { target: { value: '' } });
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(from).toHaveAccessibleDescription(/Choose a day\./);
    expect(api.sent).toEqual([]);
    fireEvent.change(from, { target: { value: addDays(today, -3) } });
    expect(dialog.getByText(/until yesterday are counted again this way too, and their lateness can go up/)).toBeInTheDocument();
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Policy “Office” saved.')).toBeInTheDocument();
    expect(api.sent[0]!.body).toMatchObject({ excuse: { whole_lateness_over_grace: true, whole_lateness_from: addDays(today, -3) } });
    expect(await screen.findByText(/Whole lateness from /)).toBeInTheDocument();
  });

  it('a start day that touches a confirmed sheet is refused at the field', async () => {
    const api = setup([
      http.post('*/v1/time/policies', () =>
        HttpResponse.json({ error: { code: 'CONFLICT', message: '', details: [{ field: 'excuse.whole_lateness_from', code: 'SHEET_CONFIRMED' }] } }, { status: 409 }),
      ),
    ]);
    const { user } = open(api, MANAGE, '/admin/time/policies?kind=EXCUSE');
    await list('Excuse policies in order');
    await user.click(screen.getByRole('button', { name: 'New excuse policy' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'New excuse policy' }));
    await user.type(dialog.getByLabelText(/^Policy name/), 'Office');
    await user.click(dialog.getByRole('radio', { name: 'All employees' }));
    await user.click(dialog.getByRole('checkbox', { name: WHOLE }));
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(dialog.getByLabelText(/^Counts from/)).toHaveAccessibleDescription(/in a confirmed attendance sheet, so nothing was saved/));
  });

  it('a policy switched on before without a start day says it counts nothing; one that counts says what switching off and deleting do', async () => {
    const api = setup();
    addPolicy(api.time.policies, 'EXCUSE', { name: 'Old', applies_to_all: false, employee_ids: [api.people.employees[1]!.id], excuse: lately(undefined) });
    addPolicy(api.time.policies, 'EXCUSE', { name: 'Running', applies_to_all: false, employee_ids: [api.people.employees[2]!.id], excuse: lately(addDays(today, -9)) });
    const { user } = open(api, MANAGE, '/admin/time/policies?kind=EXCUSE');
    const policies = within(await list('Excuse policies in order'));
    expect(policies.getByText(/no start day, counts nothing until it is saved again/)).toBeInTheDocument();
    await user.click(policies.getByRole('button', { name: 'Edit Old' }));
    const old = within(await screen.findByRole('dialog', { name: /Old/ }));
    expect(old.getByText(/^This choice was switched on earlier without a start day/)).toBeInTheDocument();
    expect(old.getByLabelText(/^Counts from/)).toHaveValue(today);
    await user.keyboard('{Escape}');
    await user.click(policies.getByRole('button', { name: 'Edit Running' }));
    const running = within(await screen.findByRole('dialog', { name: /Running/ }));
    expect(running.getByLabelText(/^Counts from/)).toHaveValue(addDays(today, -9));
    await user.click(running.getByRole('checkbox', { name: WHOLE }));
    expect(running.getByText(/until yesterday stay counted in full\. From today every shift keeps its own rule/)).toBeInTheDocument();
    await user.click(running.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(api.sent).toHaveLength(1));
    expect((api.sent[0]!.body as { excuse: object }).excuse).not.toHaveProperty('whole_lateness_from');
    await screen.findByText('Policy “Running” saved.');
    await user.click(within(await list('Excuse policies in order')).getByRole('button', { name: 'Delete Running' }));
    expect(within(await screen.findByRole('dialog', { name: 'Delete policy “Running”' })).getByText(/^This policy counted lateness in full/)).toBeInTheDocument();
  });

  it('Arabic: what the two choices do, and the start day', async () => {
    const { user } = open(setup(), MANAGE, '/admin/time/policies?kind=EXCUSE', 'ar');
    await user.click(await screen.findByRole('button', { name: 'سياسة استئذان جديدة' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'سياسة استئذان جديدة' }));
    expect(dialog.getByText(/لا يُخصم عنه شيء ولا يُستخدم له رصيد إجازة/)).toBeInTheDocument();
    await user.click(dialog.getByRole('checkbox', { name: /^إذا تجاوز التأخر السماح/ }));
    expect(dialog.getByText(/^هذا الخيار يزيد خصم التأخر/)).toBeInTheDocument();
    expect(dialog.getByLabelText(/^يبدأ الاحتساب من/)).toHaveValue(today);
  });

  it('Arabic: the conflict report names the winner and the one that does not apply', async () => {
    const api = setup();
    const person = api.people.employees[2]!;
    addPolicy(api.time.policies, 'OVERTIME', { name: 'مبيعات', applies_to_all: false, employee_ids: [person.id] });
    addPolicy(api.time.policies, 'OVERTIME', { name: 'ليل', applies_to_all: false, employee_ids: [person.id] });
    open(api, MANAGE, '/admin/time/policies', 'ar');
    const report = await screen.findByRole('region', { name: 'موظفون تسمّيهم سياسة لا تُطبَّق عليهم: 1' });
    expect(within(report).getByText('الموظفون: 1. تُطبَّق: سياسة «مبيعات». تسمّيهم ولا تُطبَّق: سياسة «ليل».')).toBeInTheDocument();
  });

  it('Arabic first: the tabs and the rule of order', async () => {
    open(setup(), MANAGE, '/admin/time/policies', 'ar');
    expect(await screen.findByRole('tab', { name: /^العمل الإضافي/ })).toHaveAttribute('aria-selected', 'true');
    expect(screen.getByText(/تُطبَّق عليه السياسة الأعلى في القائمة وحدها/)).toBeInTheDocument();
  });

  // q897-1: a policy has no start date. Only the overtime kind changes what earlier days are paid, so only it says so.
  const NO_START = {
    en: { title: /^No start date: what you save here also counts for earlier days$/, any: /no start date/i, del: /^Deleting has no start date either/ },
    ar: { title: /^بلا تاريخ بداية: ما تحفظه هنا يسري أيضًا على الأيام السابقة$/, any: /بلا تاريخ بداية/, del: /^الحذف أيضًا بلا تاريخ بداية/ },
  } as const;

  it('overtime: the form says before the save that the policy also counts for earlier days, new and changed alike', async () => {
    const api = setup();
    addPolicy(api.time.policies, 'OVERTIME');
    addPolicy(api.time.policies, 'OVERTIME', { name: 'Drivers', applies_to_all: false, employee_ids: [api.people.employees[2]!.id] });
    const { user } = open(api);
    await list();
    await user.click(screen.getByRole('button', { name: 'New overtime policy' }));
    const fresh = await screen.findByRole('dialog', { name: 'New overtime policy' });
    expect(within(fresh).getByText(NO_START.en.title)).toBeInTheDocument();
    // What it is for pay: every run not locked yet, earlier days and a confirmed sheet included; a locked run stays.
    expect(within(fresh).getByText(/A run that is not locked yet pays all the overtime of its month at the rate saved by then/)).toBeInTheDocument();
    expect(within(fresh).getByText(/also when the attendance sheet of that month is already confirmed/)).toBeInTheDocument();
    expect(within(fresh).getByText(/A locked run is not calculated again while it stays locked\.$/)).toBeInTheDocument();
    // What it is for requests, and that a change works the same way.
    expect(within(fresh).getByText(/^Overtime requests sent after you save are checked against the policies as they are then.*Requests already sent are not checked again\.$/)).toBeInTheDocument();
    expect(within(fresh).getByText(/^This is so for a new policy and for a change to a saved one, such as its rate or the people it covers\.$/)).toBeInTheDocument();
    // It is there before anything was sent.
    expect(api.sent).toEqual([]);
    expect(api.asked).toEqual([]);
    await user.keyboard('{Escape}');
    await user.click(within(await list()).getByRole('button', { name: 'Edit Drivers' }));
    const changed = await screen.findByRole('dialog', { name: /Drivers/ });
    expect(within(changed).getByText(NO_START.en.title)).toBeInTheDocument();
    expect(within(changed).getByText(/such as its rate or the people it covers/)).toBeInTheDocument();
  });

  it('overtime: deleting says the same before the delete, and a policy that cannot be deleted says only why', async () => {
    const api = setup();
    const { user } = open(api);
    await user.click(within(await list()).getByRole('button', { name: 'Delete السياسة الافتراضية' }));
    const blocked = await screen.findByRole('dialog', { name: 'Delete policy “السياسة الافتراضية”' });
    expect(within(blocked).getByText(/This is the last policy of its kind/)).toBeInTheDocument();
    expect(within(blocked).queryByText(NO_START.en.any)).toBeNull();
    await user.keyboard('{Escape}');
    addPolicy(api.time.policies, 'OVERTIME', { name: 'Drivers', applies_to_all: false, employee_ids: [api.people.employees[2]!.id] });
    await user.click(screen.getByRole('tab', { name: /^Excuses/ }));
    await user.click(screen.getByRole('tab', { name: /^Overtime/ }));
    await user.click(within(await list()).getByRole('button', { name: 'Delete Drivers' }));
    const dialog = await screen.findByRole('dialog', { name: 'Delete policy “Drivers”' });
    expect(
      within(dialog).getByText(
        /^Deleting has no start date either: payroll runs that are not locked yet pay the overtime of these employees, also for earlier days, at the rate of the next policy that covers them, or at the legal rate if no policy covers them\.$/,
      ),
    ).toBeInTheDocument();
    expect(api.sent).toEqual([]);
  });

  it.each([
    ['EXCUSE', 'Excuse policies in order', 'New excuse policy'],
    ['PUNCH_CORRECTION', 'Punch-correction policies in order', 'New punch-correction policy'],
  ] as const)('%s: neither the form nor the delete dialog says anything about earlier days', async (kind, listName, addName) => {
    const api = setup();
    addPolicy(api.time.policies, kind);
    addPolicy(api.time.policies, kind, { name: 'Field', applies_to_all: false, employee_ids: [api.people.employees[1]!.id] });
    const { user } = open(api, MANAGE, `/admin/time/policies?kind=${kind}`);
    await list(listName);
    await user.click(screen.getByRole('button', { name: addName }));
    const fresh = await screen.findByRole('dialog', { name: addName });
    expect(within(fresh).getByLabelText(/^Policy name/)).toBeInTheDocument();
    expect(within(fresh).queryByText(NO_START.en.any)).toBeNull();
    await user.keyboard('{Escape}');
    await user.click(within(await list(listName)).getByRole('button', { name: 'Edit Field' }));
    const changed = await screen.findByRole('dialog', { name: /Field/ });
    expect(within(changed).getByLabelText(/^Policy name/)).toBeInTheDocument();
    expect(within(changed).queryByText(NO_START.en.any)).toBeNull();
    await user.keyboard('{Escape}');
    await user.click(within(await list(listName)).getByRole('button', { name: 'Delete Field' }));
    const removing = await screen.findByRole('dialog', { name: 'Delete policy “Field”' });
    expect(within(removing).getByRole('button', { name: 'Delete policy' })).toBeInTheDocument();
    expect(within(removing).queryByText(NO_START.en.any)).toBeNull();
  });

  it('punch place: the form says nothing about earlier days (a place policy is read at the punch)', async () => {
    const api = setup();
    const { user } = renderScreen(<PolicyList kind="PUNCH_LOCATION" />, { client: api.client, locale: 'en', permissions: grantedPermissions(MANAGE) });
    await list('Punch place policies in order');
    await user.click(screen.getByRole('button', { name: 'New place policy' }));
    const dialog = await screen.findByRole('dialog', { name: 'New place policy' });
    expect(within(dialog).getByLabelText(/^Policy name/)).toBeInTheDocument();
    expect(within(dialog).queryByText(NO_START.en.any)).toBeNull();
  });

  it('Arabic: the overtime form and its delete dialog say it, the excuse form does not', async () => {
    const api = setup();
    addPolicy(api.time.policies, 'OVERTIME');
    addPolicy(api.time.policies, 'OVERTIME', { name: 'سائقون', applies_to_all: false, employee_ids: [api.people.employees[2]!.id] });
    const { user } = open(api, MANAGE, '/admin/time/policies', 'ar');
    await list('سياسات العمل الإضافي بالترتيب');
    await user.click(screen.getByRole('button', { name: 'سياسة عمل إضافي جديدة' }));
    const fresh = await screen.findByRole('dialog', { name: 'سياسة عمل إضافي جديدة' });
    expect(within(fresh).getByText(NO_START.ar.title)).toBeInTheDocument();
    expect(within(fresh).getByText(/فالمسير غير المقفل يصرف كل العمل الإضافي في شهره بالمعدل المحفوظ وقت الحساب.*ولو كان كشف حضور ذلك الشهر مؤكدًا\. والمسير المقفل لا يُعاد حسابه ما دام مقفلًا\.$/)).toBeInTheDocument();
    expect(within(fresh).getByText(/^طلبات العمل الإضافي التي تُرسل بعد الحفظ تُفحص على السياسات كما هي وقتها.*والطلبات المرسلة قبل ذلك لا تُفحص من جديد\.$/)).toBeInTheDocument();
    expect(within(fresh).getByText(/^هذا يصح للسياسة الجديدة ولأي تعديل على سياسة محفوظة، مثل معدلها أو من تشملهم\.$/)).toBeInTheDocument();
    await user.keyboard('{Escape}');
    await user.click(within(await list('سياسات العمل الإضافي بالترتيب')).getByRole('button', { name: 'احذف سائقون' }));
    const removing = await screen.findByRole('dialog', { name: 'حذف السياسة «سائقون»' });
    expect(within(removing).getByText(NO_START.ar.del)).toBeInTheDocument();
    expect(within(removing).getByText(/بمعدل السياسة التالية التي تشملهم، أو بالمعدل النظامي إن لم تشملهم أي سياسة\.$/)).toBeInTheDocument();
    await user.keyboard('{Escape}');
    await user.click(screen.getByRole('tab', { name: /^الاستئذان/ }));
    await list('سياسات الاستئذان بالترتيب');
    await user.click(screen.getByRole('button', { name: 'سياسة استئذان جديدة' }));
    const excuse = await screen.findByRole('dialog', { name: 'سياسة استئذان جديدة' });
    expect(within(excuse).getAllByRole('radio').length).toBeGreaterThan(0);
    expect(within(excuse).queryByText(NO_START.ar.any)).toBeNull();
  });
});
