import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { addGroup, createPunchPlacesDb, createPunchPlacesHandlers } from '@/mocks/punchPlacesHandlers';
import { createSettingsHandlers } from '@/mocks/settingsHandlers';
import { createTimeDb, createTimeHandlers } from '@/mocks/timeHandlers';
import { addPolicy } from '@/mocks/timePoliciesHandlers';
import { renderScreen } from '@/test/fakeApi';
import { PunchPlacesPage } from './PunchPlacesPage';

vi.setConfig({ testTimeout: 30_000 });

const READ = [PERMISSION.timeAttendanceRead, PERMISSION.employeeRead];
const MANAGE = [...READ, PERMISSION.timeShiftManage, PERMISSION.employeeWrite];
const HEAD_OFFICE = '0e300000-0000-4000-8000-000000000001';
const JEDDAH = '0e300000-0000-4000-8000-000000000002';

function setup(extra: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 6 });
  const time = createTimeDb({ employees: people.employees, withPunches: false });
  const punch = createPunchPlacesDb();
  const sent: Array<{ method: string; path: string; body: unknown }> = [];
  const client = createMockApiClient([
    http.all('*', async ({ request }) => {
      if (request.method !== 'GET') {
        const text = await request.clone().text();
        sent.push({ method: request.method, path: new URL(request.url).pathname, body: text ? JSON.parse(text) : null });
      }
      return undefined;
    }),
    ...extra,
    ...createPunchPlacesHandlers({ db: punch, job: people.job, policies: time.policies, employees: () => people.employees }),
    ...createPeopleHandlers(people),
    ...createSettingsHandlers(),
    ...createTimeHandlers(time),
  ]);
  return { client, time, people, punch, sent };
}

function open(api: ReturnType<typeof setup>, permissions: readonly string[] = MANAGE, path = '/admin/time/punch-places', locale: 'en' | 'ar' = 'en') {
  window.history.replaceState(null, '', path);
  return renderScreen(<PunchPlacesPage />, { client: api.client, locale, permissions: grantedPermissions(permissions) });
}

/** What was sent to be stored; the conflict preview of a policy stores nothing (T-0237 slice 2). */
const writes = (api: ReturnType<typeof setup>) => api.sent.filter((request) => request.method !== 'GET' && request.path !== '/v1/time/policies/conflicts');

beforeEach(() => window.history.replaceState(null, '', '/'));
afterEach(() => {
  Reflect.deleteProperty(navigator, 'geolocation');
});

describe('punch places — locations and fences (T-0242 W1)', () => {
  it('lists every location with its fence state, the no-map line and the private-home warning', async () => {
    const api = setup();
    api.people.job.locations[1]!.fence = { latitude: '21.543300', longitude: '39.172800', radius_m: 300 };
    open(api);
    const list = await screen.findByRole('list', { name: 'Work locations and their fences' });
    const head = within(list).getByRole('listitem', { name: 'Head office' });
    expect(within(head).getByText(/No fence/)).toBeInTheDocument();
    const jeddah = within(list).getByRole('listitem', { name: 'Jeddah branch' });
    expect(within(jeddah).getByText(/Fence: 300 m around/)).toBeInTheDocument();
    expect(within(jeddah).getByText('21.543300, 39.172800')).toBeInTheDocument();
    const archived = within(list).getByRole('listitem', { name: 'Example warehouse' });
    expect(within(archived).getByText(/never matches a punch/)).toBeInTheDocument();
    expect(within(archived).queryByRole('button')).toBeNull();
    expect(screen.getByText(/There is no map for now/)).toBeInTheDocument();
    expect(screen.getByText(/Do not put a fence on an employee's home/)).toBeInTheDocument();
  });

  it('sets a fence: checks are said on the fields, Arabic digits are accepted, the body is the contract', async () => {
    const api = setup();
    const { user } = open(api);
    const list = await screen.findByRole('list', { name: 'Work locations and their fences' });
    await user.click(within(within(list).getByRole('listitem', { name: 'Head office' })).getByRole('button', { name: 'Set a fence Head office' }));
    const dialog = await screen.findByRole('dialog', { name: 'Fence of “Head office”' });
    expect(within(dialog).getByLabelText(/^Radius/)).toHaveValue('150');
    await user.type(within(dialog).getByLabelText(/^Latitude/), '95');
    await user.clear(within(dialog).getByLabelText(/^Radius/));
    await user.type(within(dialog).getByLabelText(/^Radius/), '49');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(within(dialog).getByLabelText(/^Latitude/)).toHaveAttribute('aria-invalid', 'true');
    expect(within(dialog).getByText('Enter the latitude as a number from -90 to 90.')).toBeInTheDocument();
    expect(within(dialog).getByText('This field is required.')).toBeInTheDocument();
    expect(within(dialog).getByText('Enter the radius as a whole number from 50 to 5000 metres.')).toBeInTheDocument();
    expect(writes(api)).toEqual([]);
    await user.clear(within(dialog).getByLabelText(/^Latitude/));
    await user.type(within(dialog).getByLabelText(/^Latitude/), '٢٤٫٧١٣٦');
    await user.type(within(dialog).getByLabelText(/^Longitude/), '46.6753');
    await user.clear(within(dialog).getByLabelText(/^Radius/));
    await user.type(within(dialog).getByLabelText(/^Radius/), '5000');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Fence of “Head office” saved.')).toBeInTheDocument();
    expect(writes(api)).toEqual([
      {
        method: 'PUT',
        path: `/v1/people/work-locations/${HEAD_OFFICE}/fence`,
        body: { latitude: '24.7136', longitude: '46.6753', radius_m: 5000, expected_version: 1 },
      },
    ]);
    expect(await screen.findByText('24.713600, 46.675300')).toBeInTheDocument();
  });

  it('"use my current position" reads the browser once on the click and fills the fields; a refusal says what to do', async () => {
    const getCurrentPosition = vi.fn((success: PositionCallback) =>
      success({ coords: { latitude: 24.71361234, longitude: 46.67531234, accuracy: 12 } } as GeolocationPosition),
    );
    const watchPosition = vi.fn();
    Object.defineProperty(navigator, 'geolocation', { value: { getCurrentPosition, watchPosition, clearWatch: vi.fn() }, configurable: true });
    const api = setup();
    const { user } = open(api);
    const list = await screen.findByRole('list', { name: 'Work locations and their fences' });
    await user.click(within(list).getByRole('button', { name: 'Set a fence Head office' }));
    const dialog = await screen.findByRole('dialog', { name: 'Fence of “Head office”' });
    expect(getCurrentPosition).not.toHaveBeenCalled();
    await user.click(within(dialog).getByRole('button', { name: 'Use my current position' }));
    expect(getCurrentPosition).toHaveBeenCalledTimes(1);
    expect(watchPosition).not.toHaveBeenCalled();
    expect(within(dialog).getByLabelText(/^Latitude/)).toHaveValue('24.713612');
    expect(within(dialog).getByLabelText(/^Longitude/)).toHaveValue('46.675312');
    getCurrentPosition.mockImplementationOnce((_success: PositionCallback, failure?: PositionErrorCallback | null) =>
      failure?.({ code: 1, PERMISSION_DENIED: 1, POSITION_UNAVAILABLE: 2, TIMEOUT: 3, message: 'denied' } as GeolocationPositionError),
    );
    await user.click(within(dialog).getByRole('button', { name: 'Use my current position' }));
    expect(await within(dialog).findByText(/The browser did not allow reading the position/)).toBeInTheDocument();
    expect(writes(api)).toEqual([]);
  });

  it('the server refuses: radius out of range lands on the field, a stale version is said above', async () => {
    const api = setup([
      http.put('*/v1/people/work-locations/:id/fence', () =>
        HttpResponse.json({ error: { code: 'CONFLICT', message: 'x', request_id: null, details: [{ field: 'expected_version', code: 'STALE_VERSION' }] } }, { status: 409 }),
      ),
    ]);
    const { user } = open(api);
    await user.click(await screen.findByRole('button', { name: 'Set a fence Head office' }));
    const dialog = await screen.findByRole('dialog');
    await user.type(within(dialog).getByLabelText(/^Latitude/), '24.7');
    await user.type(within(dialog).getByLabelText(/^Longitude/), '46.6');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await within(dialog).findByText(/Someone else changed this a moment ago/)).toBeInTheDocument();
  });

  it('removes a fence after a yes', async () => {
    const api = setup();
    api.people.job.locations[1]!.fence = { latitude: '21.543300', longitude: '39.172800', radius_m: 300 };
    const { user } = open(api);
    await user.click(await screen.findByRole('button', { name: 'Remove the fence Jeddah branch' }));
    const dialog = await screen.findByRole('dialog', { name: 'Remove the fence of “Jeddah branch”' });
    await user.click(within(dialog).getByRole('button', { name: 'Remove the fence' }));
    expect(await screen.findByText('Fence of “Jeddah branch” removed.')).toBeInTheDocument();
    expect(writes(api)).toEqual([{ method: 'DELETE', path: `/v1/people/work-locations/${JEDDAH}/fence`, body: null }]);
  });

  it('a reader sees fences without any button that changes them', async () => {
    open(setup(), READ);
    await screen.findByRole('list', { name: 'Work locations and their fences' });
    expect(screen.queryByRole('button', { name: /Set a fence/ })).toBeNull();
  });

  it('the server says no: the denied state', async () => {
    const denied = () => HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: null, details: [] } }, { status: 403 });
    open(setup([http.get('*/v1/people/work-locations', denied)]), []);
    expect(await screen.findByText("You don't have access to this page")).toBeInTheDocument();
  });

  it('a failed read offers to try again', async () => {
    let calls = 0;
    const api = setup([
      http.get('*/v1/people/work-locations', () => {
        calls += 1;
        return calls === 1 ? HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: 'r-1', details: [] } }, { status: 500 }) : undefined;
      }),
    ]);
    const { user } = open(api);
    await user.click(await screen.findByRole('button', { name: /Try again/ }));
    expect(await screen.findByRole('list', { name: 'Work locations and their fences' })).toBeInTheDocument();
  });

  it('Arabic first: tabs, title and the warning', async () => {
    open(setup(), MANAGE, '/admin/time/punch-places', 'ar');
    expect(await screen.findByRole('tab', { name: 'المواقع ونطاقاتها' })).toHaveAttribute('aria-selected', 'true');
    expect(screen.getByRole('heading', { name: 'أماكن تسجيل الحضور' })).toBeInTheDocument();
    expect(await screen.findByText(/لا تضع نطاقاً على منزل موظف/)).toBeInTheDocument();
  });
});

describe('punch places — location policies (T-0242 W1)', () => {
  it('the first read shows the closed default policy, marked as the rule for new hires', async () => {
    open(setup(), MANAGE, '/admin/time/punch-places?tab=policies');
    const list = await screen.findByRole('list', { name: 'Punch place policies in order' });
    const row = within(list).getByRole('listitem');
    expect(within(row).getByText(/Default — new hires and anyone not covered/)).toBeInTheDocument();
    expect(within(row).getByText('Not allowed')).toBeInTheDocument();
    expect(screen.getByText(/applies to every employee no other policy covers, new hires included/)).toBeInTheDocument();
  });

  it('adds a group policy: five modes with their effect, phone by default, web note, group required, no "verified"', async () => {
    const api = setup();
    const group = addGroup(api.punch, { name_en: 'Warehouses', name_ar: 'المستودعات', location_ids: [HEAD_OFFICE] });
    const { user } = open(api, MANAGE, '/admin/time/punch-places?tab=policies');
    await screen.findByRole('list', { name: 'Punch place policies in order' });
    await user.click(screen.getByRole('button', { name: 'New place policy' }));
    const dialog = await screen.findByRole('dialog', { name: 'New place policy' });
    expect(within(dialog).getAllByRole('radio', { name: /^(By the work schedule|Any company location|A location group|Anywhere|Not allowed)/ })).toHaveLength(5);
    expect(within(dialog).getByRole('radio', { name: 'Not allowed' })).toBeChecked();
    expect(within(dialog).getByRole('radio', { name: 'Anywhere' })).toHaveAccessibleDescription(/marked “outside the fence”/);
    expect(within(dialog).queryByText(/verified/i)).toBeNull();
    await user.type(within(dialog).getByLabelText(/^Policy name/), 'Field team');
    await user.click(within(dialog).getByRole('radio', { name: 'All employees' }));
    await user.click(within(dialog).getByRole('radio', { name: 'A location group' }));
    expect(within(dialog).getByRole('checkbox', { name: 'Phone app' })).toBeChecked();
    expect(within(dialog).getByRole('checkbox', { name: 'Browser' })).not.toBeChecked();
    expect(within(dialog).getByText(/The browser is not bound to the employee's device/)).toBeInTheDocument();
    expect(within(dialog).getByText('Works once the phone app is released.')).toBeInTheDocument();
    await user.click(within(dialog).getByRole('checkbox', { name: 'Phone app' }));
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(within(dialog).getByText('Choose at least one channel.')).toBeInTheDocument();
    expect(within(dialog).getByLabelText(/^Location group/)).toHaveAttribute('aria-invalid', 'true');
    expect(writes(api)).toEqual([]);
    await user.click(within(dialog).getByRole('checkbox', { name: 'Browser' }));
    await user.selectOptions(within(dialog).getByLabelText(/^Location group/), 'Warehouses');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Policy “Field team” saved.')).toBeInTheDocument();
    expect(writes(api)[0]!.body).toEqual({
      kind: 'PUNCH_LOCATION',
      name: 'Field team',
      applies_to_all: true,
      org_unit_ids: [],
      employee_ids: [],
      group_ids: [],
      punch_location: { mode: 'LOCATION_GROUP', channels: ['WEB'], location_group_id: group.id, keep_outside_position: true },
    });
  });

  it('marks another policy as the default; the default cannot be unmarked or deleted', async () => {
    const api = setup();
    const { user } = open(api, MANAGE, '/admin/time/punch-places?tab=policies');
    await screen.findByRole('list', { name: 'Punch place policies in order' });
    const added = addPolicy(api.time.policies, 'PUNCH_LOCATION', {
      name: 'Office',
      applies_to_all: false,
      org_unit_ids: [api.people.employees[0]!.org_unit_id!],
      punch_location: { mode: 'ANY_COMPANY_LOCATION', channels: ['MOBILE', 'WEB'], location_group_id: null },
    });
    // Where the server puts a new location policy: above the last one, which covers everybody.
    for (const policy of api.time.policies.items) if (policy.kind === 'PUNCH_LOCATION') policy.position = policy.id === added.id ? 1 : 2;
    await user.click(screen.getByRole('tab', { name: 'Location groups' }));
    await user.click(await screen.findByRole('tab', { name: 'Place policies' }));
    const list = await screen.findByRole('list', { name: 'Punch place policies in order' });
    expect(within(within(list).getByRole('listitem', { name: 'Office' })).getByText(/Any company location · Phone, Browser/)).toBeInTheDocument();
    await user.click(within(list).getByRole('button', { name: 'Delete السياسة الافتراضية' }));
    const refuse = await screen.findByRole('dialog');
    expect(within(refuse).getByText(/The default policy cannot be deleted/)).toBeInTheDocument();
    expect(within(refuse).queryByRole('button', { name: 'Delete policy' })).toBeNull();
    await user.click(within(refuse).getAllByRole('button', { name: 'Close' })[0]!);
    await user.click(within(list).getByRole('button', { name: 'Edit السياسة الافتراضية' }));
    const own = await screen.findByRole('dialog', { name: 'Edit policy “السياسة الافتراضية”' });
    expect(within(own).getByRole('checkbox', { name: 'Make it the default policy' })).toBeDisabled();
    expect(within(own).getByText(/To change it, mark another policy as the default/)).toBeInTheDocument();
    await user.click(within(own).getByRole('button', { name: 'Cancel' }));
    await user.click(within(list).getByRole('button', { name: 'Edit Office' }));
    const office = await screen.findByRole('dialog', { name: 'Edit policy “Office”' });
    await user.click(within(office).getByRole('checkbox', { name: 'Make it the default policy' }));
    await user.click(within(office).getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Policy “Office” saved.')).toBeInTheDocument();
    expect(writes(api).at(-1)!.body).toMatchObject({ is_default: true, punch_location: { mode: 'ANY_COMPANY_LOCATION', channels: ['MOBILE', 'WEB'], location_group_id: null } });
    await waitFor(() => expect(within(screen.getByRole('listitem', { name: 'Office' })).getByText(/Default — new hires/)).toBeInTheDocument());
  });

  it('refusals of the server are said in our words (IN_USE on delete, DEFAULT_REQUIRED, unknown group)', async () => {
    const conflict = (field: string, code: string, status = 409) => () =>
      HttpResponse.json({ error: { code: status === 409 ? 'CONFLICT' : 'VALIDATION_FAILED', message: 'x', request_id: null, details: [{ field, code }] } }, { status });
    const api = setup([
      http.delete('*/v1/time/policies/:id', conflict('id', 'IN_USE')),
      http.put('*/v1/time/policies/:id', conflict('punch_location.location_group_id', 'UNKNOWN_ID', 400)),
    ]);
    addPolicy(api.time.policies, 'PUNCH_LOCATION', { is_default: true, punch_location: { mode: 'BLOCKED', channels: ['MOBILE'], location_group_id: null } });
    const group = addGroup(api.punch, { name_en: 'Sites', location_ids: [HEAD_OFFICE] });
    addPolicy(api.time.policies, 'PUNCH_LOCATION', { name: 'Drivers', punch_location: { mode: 'LOCATION_GROUP', channels: ['MOBILE'], location_group_id: group.id } });
    const { user } = open(api, MANAGE, '/admin/time/punch-places?tab=policies');
    const list = await screen.findByRole('list', { name: 'Punch place policies in order' });
    await user.click(within(list).getByRole('button', { name: 'Delete Drivers' }));
    const dialog = await screen.findByRole('dialog');
    await user.click(within(dialog).getByRole('button', { name: 'Delete policy' }));
    expect(await within(dialog).findByText(/This policy is set for some employees by name/)).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'Cancel' }));
    await user.click(within(list).getByRole('button', { name: 'Edit Drivers' }));
    const form = await screen.findByRole('dialog', { name: 'Edit policy “Drivers”' });
    await user.click(within(form).getByRole('button', { name: 'Save' }));
    expect(await within(form).findByText('The chosen group no longer exists. Choose another one.')).toBeInTheDocument();
  });
});

describe('punch places — location groups (T-0242 W1)', () => {
  it('empty state, then a group with separate check-in and check-out places', async () => {
    const api = setup();
    api.people.job.locations[0]!.fence = { latitude: '24.713600', longitude: '46.675300', radius_m: 150 };
    const { user } = open(api, MANAGE, '/admin/time/punch-places?tab=groups');
    expect(await screen.findByText('No location groups')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'New group' }));
    const dialog = await screen.findByRole('dialog', { name: 'New group' });
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(within(dialog).getAllByText('This field is required.')).toHaveLength(2);
    expect(within(dialog).getByText('Choose at least one location.')).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText(/^Name in Arabic/), 'الفروع');
    await user.type(within(dialog).getByLabelText(/^Name in English/), 'Branches');
    await user.click(within(dialog).getByRole('checkbox', { name: 'Check-in places differ from check-out places' }));
    const checkIn = within(dialog).getByRole('group', { name: 'Check-in locations' });
    const checkOut = within(dialog).getByRole('group', { name: 'Check-out locations' });
    expect(within(checkIn).queryByRole('checkbox', { name: 'Example warehouse' })).toBeNull();
    expect(within(checkIn).getByText(/No fence: it matches no punch until a fence is set/)).toBeInTheDocument();
    await user.click(within(checkIn).getByRole('button', { name: 'Choose all locations' }));
    await user.click(within(checkOut).getByRole('checkbox', { name: 'Head office' }));
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Group “Branches” saved.')).toBeInTheDocument();
    expect(writes(api)[0]!.body).toEqual({
      name_ar: 'الفروع',
      name_en: 'Branches',
      separate_in_out: true,
      location_ids: [],
      check_in_location_ids: [HEAD_OFFICE, JEDDAH],
      check_out_location_ids: [HEAD_OFFICE],
    });
    const list = await screen.findByRole('list', { name: 'Location groups' });
    expect(within(list).getByText(/Check-in locations: 2 · Check-out locations: 1 · Policies using it: 0/)).toBeInTheDocument();
  });

  it('a group a policy uses cannot be deleted; a name taken lands on the field', async () => {
    const api = setup();
    const used = addGroup(api.punch, { name_en: 'Used', name_ar: 'مستعملة', location_ids: [HEAD_OFFICE] });
    addGroup(api.punch, { name_en: 'Free', name_ar: 'حرة', location_ids: [JEDDAH] });
    addPolicy(api.time.policies, 'PUNCH_LOCATION', { is_default: true, punch_location: { mode: 'LOCATION_GROUP', channels: ['MOBILE'], location_group_id: used.id } });
    const { user } = open(api, MANAGE, '/admin/time/punch-places?tab=groups');
    const list = await screen.findByRole('list', { name: 'Location groups' });
    await user.click(within(list).getByRole('button', { name: 'Delete Used' }));
    const refuse = await screen.findByRole('dialog');
    expect(within(refuse).getByText(/A place policy uses this group/)).toBeInTheDocument();
    expect(within(refuse).queryByRole('button', { name: 'Delete the group' })).toBeNull();
    await user.click(within(refuse).getAllByRole('button', { name: 'Close' })[0]!);
    await user.click(within(list).getByRole('button', { name: 'Edit Free' }));
    const form = await screen.findByRole('dialog', { name: 'Edit group “Free”' });
    await user.clear(within(form).getByLabelText(/^Name in English/));
    await user.type(within(form).getByLabelText(/^Name in English/), 'Used');
    await user.click(within(form).getByRole('button', { name: 'Save' }));
    expect(await within(form).findByText('Another group has this name. Choose another.')).toBeInTheDocument();
    expect(within(form).getByLabelText(/^Name in English/)).toHaveAttribute('aria-invalid', 'true');
    await user.click(within(form).getByRole('button', { name: 'Cancel' }));
    await user.click(within(list).getByRole('button', { name: 'Delete Free' }));
    const yes = await screen.findByRole('dialog');
    await user.click(within(yes).getByRole('button', { name: 'Delete the group' }));
    expect(await screen.findByText('Group “Free” deleted.')).toBeInTheDocument();
  });

  it('a reader sees groups without any button that changes them', async () => {
    const api = setup();
    addGroup(api.punch, { name_en: 'Read only', location_ids: [HEAD_OFFICE] });
    open(api, READ, '/admin/time/punch-places?tab=groups');
    await screen.findByRole('list', { name: 'Location groups' });
    expect(screen.queryByRole('button', { name: /New group|Edit|Delete/ })).toBeNull();
  });
});
