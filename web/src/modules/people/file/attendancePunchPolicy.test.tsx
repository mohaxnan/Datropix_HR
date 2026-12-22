import { screen, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { addGroup, createPunchPlacesDb, createPunchPlacesHandlers } from '@/mocks/punchPlacesHandlers';
import { createTimeDb, createTimeHandlers } from '@/mocks/timeHandlers';
import { addPolicy } from '@/mocks/timePoliciesHandlers';
import { renderScreen } from '@/test/fakeApi';
import { EmployeePunchPolicy } from './attendancePunchPolicy';

vi.setConfig({ testTimeout: 30_000 });

const READ = [PERMISSION.timeAttendanceRead, PERMISSION.employeeRead];
const MANAGE = [...READ, PERMISSION.timeShiftManage];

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
    ...createTimeHandlers(time),
  ]);
  const employee = people.employees[0]!;
  return { client, people, time, punch, sent, employee };
}

function open(api: ReturnType<typeof setup>, permissions: readonly string[] = MANAGE, locale: 'en' | 'ar' = 'en') {
  return renderScreen(<EmployeePunchPolicy employeeId={api.employee.id} />, { client: api.client, locale, permissions: grantedPermissions(permissions) });
}

const fact = (term: string) => screen.getByText(term).nextElementSibling?.textContent;

beforeEach(() => window.history.replaceState(null, '', '/'));

describe('employee file — punch place (T-0242 W1)', () => {
  it('without any location policy: built in, nobody punches himself', async () => {
    open(setup(), READ);
    expect(await screen.findByRole('heading', { name: 'Punch place' })).toBeInTheDocument();
    expect(fact('Policy')).toBe('No place policy');
    expect(fact('Comes from')).toMatch(/No place policies set yet/);
    expect(fact('From where')).toBe('Not allowed');
    expect(screen.queryByText('Channels')).toBeNull();
    expect(screen.queryByRole('button')).toBeNull();
  });

  it('from the order: names the places by name and radius, never the coordinates', async () => {
    const api = setup();
    api.people.job.locations[0]!.fence = { latitude: '24.713600', longitude: '46.675300', radius_m: 200 };
    api.people.job.locations[1]!.fence = { latitude: '21.543300', longitude: '39.172800', radius_m: 300 };
    const group = addGroup(api.punch, { separate_in_out: true, check_in_location_ids: [api.people.job.locations[0]!.id], check_out_location_ids: [api.people.job.locations[1]!.id] });
    addPolicy(api.time.policies, 'PUNCH_LOCATION', { name: 'Sites', is_default: false, punch_location: { mode: 'LOCATION_GROUP', channels: ['MOBILE', 'WEB'], location_group_id: group.id } });
    addPolicy(api.time.policies, 'PUNCH_LOCATION', { name: 'Default', is_default: true });
    open(api, READ);
    await screen.findByRole('heading', { name: 'Punch place' });
    expect(fact('Policy')).toBe('Sites');
    expect(fact('Comes from')).toBe('The highest policy in the order that covers him');
    expect(fact('Channels')).toBe('Phone app, Browser');
    const places = screen.getByRole('list', { name: 'Allowed places' });
    expect(within(places).getAllByRole('listitem').map((item) => item.textContent)).toEqual([
      'Head office · check-in · fence 200 m',
      'Jeddah branch · check-out · fence 300 m',
    ]);
    expect(screen.queryByText(/24\.7136/)).toBeNull();
  });

  it('sets his own policy, then removes it; versions travel with each call', async () => {
    const api = setup();
    addPolicy(api.time.policies, 'PUNCH_LOCATION', { name: 'Default', is_default: true });
    const anywhere = addPolicy(api.time.policies, 'PUNCH_LOCATION', {
      name: 'Remote',
      applies_to_all: false,
      employee_ids: [],
      org_unit_ids: ['00000000-0000-4000-8000-000000000999'],
      punch_location: { mode: 'ANYWHERE', channels: ['WEB'], location_group_id: null },
    });
    const { user } = open(api);
    await screen.findByRole('heading', { name: 'Punch place' });
    expect(fact('Comes from')).toBe('The highest policy in the order that covers him');
    await user.click(screen.getByRole('button', { name: 'Set a policy for him' }));
    await user.click(screen.getByRole('button', { name: 'Save' }));
    expect(screen.getByLabelText(/^Place policy/)).toHaveAttribute('aria-invalid', 'true');
    await user.selectOptions(await screen.findByLabelText(/^Place policy/), 'Remote');
    await user.click(screen.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('“Remote” is now his policy.')).toBeInTheDocument();
    expect(fact('Comes from')).toBe('Set for this employee by name');
    expect(fact('From where')).toBe('Anywhere');
    await user.click(screen.getByRole('button', { name: 'Remove his own policy' }));
    expect(await screen.findByText(/His own policy was removed/)).toBeInTheDocument();
    expect(api.sent).toEqual([
      { method: 'PUT', path: `/v1/time/employees/${api.employee.id}/punch-policy`, body: { policy_id: anywhere.id, expected_version: null } },
      { method: 'DELETE', path: `/v1/time/employees/${api.employee.id}/punch-policy`, body: null },
    ]);
  });

  it('a stale version is said in our words and the view reloads', async () => {
    const api = setup([
      http.put('*/v1/time/employees/:id/punch-policy', () =>
        HttpResponse.json({ error: { code: 'CONFLICT', message: 'x', request_id: null, details: [{ field: 'expected_version', code: 'STALE_VERSION' }] } }, { status: 409 }),
      ),
    ]);
    addPolicy(api.time.policies, 'PUNCH_LOCATION', { name: 'Default', is_default: true });
    const { user } = open(api);
    await user.click(await screen.findByRole('button', { name: 'Set a policy for him' }));
    await user.selectOptions(await screen.findByLabelText(/^Place policy/), 'Default');
    await user.click(screen.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText(/Someone else changed this a moment ago/)).toBeInTheDocument();
  });

  it('out of reach (404) says "not available"; 403 is the denied state', async () => {
    const notFound = () => HttpResponse.json({ error: { code: 'NOT_FOUND', message: 'x', request_id: null, details: [] } }, { status: 404 });
    const first = open(setup([http.get('*/v1/time/employees/:id/punch-policy/effective', notFound)]), READ);
    expect(await screen.findByText('The punch place of this employee cannot be shown.')).toBeInTheDocument();
    first.unmount();
    const denied = () => HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: null, details: [] } }, { status: 403 });
    open(setup([http.get('*/v1/time/employees/:id/punch-policy/effective', denied)]), []);
    expect(await screen.findByText("You don't have access to this page")).toBeInTheDocument();
  });

  it('Arabic first', async () => {
    open(setup(), READ, 'ar');
    expect(await screen.findByRole('heading', { name: 'مكان تسجيل الحضور' })).toBeInTheDocument();
    expect(fact('من أين')).toBe('ممنوع التسجيل الذاتي');
  });
});
