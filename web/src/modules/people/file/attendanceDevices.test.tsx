import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { addDevice, createPunchPlacesDb, createPunchPlacesHandlers } from '@/mocks/punchPlacesHandlers';
import { createTimeDb, createTimeHandlers } from '@/mocks/timeHandlers';
import { renderScreen } from '@/test/fakeApi';
import { EmployeePunchPolicy } from './attendancePunchPolicy';

vi.setConfig({ testTimeout: 30_000 });

const READ = [PERMISSION.timeAttendanceRead, PERMISSION.employeeRead];
const DEVICES = [...READ, PERMISSION.timeDeviceManage];

function setup(extra: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 4 });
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
  return { client, punch, sent, employee: people.employees[0]! };
}

function open(api: ReturnType<typeof setup>, permissions: readonly string[] = DEVICES, employeeId = api.employee.id, locale: 'en' | 'ar' = 'en') {
  return renderScreen(<EmployeePunchPolicy employeeId={employeeId} />, { client: api.client, locale, permissions: grantedPermissions(permissions) });
}

beforeEach(() => window.history.replaceState(null, '', '/'));

describe('employee file — punch phones (T-0242 W3)', () => {
  it('hidden without time.device.manage: no call, no section', async () => {
    const api = setup();
    addDevice(api.punch, api.employee.id);
    open(api, READ);
    await screen.findByRole('heading', { name: 'Punch place' });
    expect(screen.queryByRole('heading', { name: 'Punch phone' })).toBeNull();
  });

  it('lists the phones with status and dates (date only), the pending request and a past release reason', async () => {
    const api = setup();
    api.punch.bindingMode = 'BLOCK_PUNCH';
    addDevice(api.punch, api.employee.id, { status: 'RELEASED', label: 'Galaxy S23', platform: 'ANDROID', ended_at: '2026-12-10T08:00:00Z' }, 'Lost phone');
    addDevice(api.punch, api.employee.id, { label: 'iPhone 15', last_seen_on: '2026-12-20' });
    addDevice(api.punch, api.employee.id, { status: 'PENDING', label: 'iPhone 16', bound_at: null, last_seen_on: null, origin: 'REQUEST' });
    open(api);
    const list = await screen.findByRole('list', { name: 'Punch phone' });
    expect(screen.getByText("The company's phone binding: Block punches from an unlinked phone")).toBeInTheDocument();
    const active = within(list).getByRole('listitem', { name: 'iPhone 15' });
    expect(within(active).getByText('iPhone 15 · iPhone')).toBeInTheDocument();
    expect(within(active).getByText('Linked')).toBeInTheDocument();
    expect(within(active).getByText(/^Last used /)).toBeInTheDocument();
    expect(active.textContent).not.toMatch(/\d{2}:\d{2}/);
    expect(within(active).getByRole('button', { name: 'Release: iPhone 15' })).toBeInTheDocument();
    const pending = within(list).getByRole('listitem', { name: 'iPhone 16' });
    expect(within(pending).getByText('He has a new-phone request waiting for approval.')).toBeInTheDocument();
    expect(within(pending).queryByRole('button')).toBeNull();
    const released = within(list).getByRole('listitem', { name: 'Galaxy S23' });
    expect(within(released).getByText('Release reason: Lost phone')).toBeInTheDocument();
    expect(within(released).queryByRole('button')).toBeNull();
  });

  it('no phone yet: says the first phone used in the app will be linked', async () => {
    const api = setup();
    open(api);
    expect(await screen.findByText(/No phone linked yet/)).toBeInTheDocument();
  });

  it('out of reach (404): "not available", nothing else', async () => {
    const api = setup([http.get('*/v1/time/employees/:id/devices', () => HttpResponse.json({ error: { code: 'NOT_FOUND', message: 'x', request_id: 'r', details: [] } }, { status: 404 }))]);
    open(api);
    expect(await screen.findByText("This employee's punch phone cannot be shown.")).toBeInTheDocument();
    expect(screen.queryByRole('list', { name: 'Punch phone' })).toBeNull();
  });

  it('release: the reason is required, then the body is the contract and the list shows it released', async () => {
    const api = setup();
    const row = addDevice(api.punch, api.employee.id, { label: 'iPhone 15' });
    const { user } = open(api);
    await user.click(await screen.findByRole('button', { name: 'Release: iPhone 15' }));
    const dialog = await screen.findByRole('dialog', { name: 'Release iPhone 15?' });
    expect(within(dialog).getByText(/the first phone he uses in the app is linked automatically/)).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'Release' }));
    expect(await within(dialog).findByText('Write the reason for the release.')).toBeInTheDocument();
    expect(api.sent).toEqual([]);
    await user.type(within(dialog).getByLabelText(/^Reason/), '  Phone lost  ');
    await user.click(within(dialog).getByRole('button', { name: 'Release' }));
    expect(await screen.findByText('The phone was released.')).toBeInTheDocument();
    expect(api.sent).toEqual([
      { method: 'POST', path: `/v1/time/employees/${api.employee.id}/devices/${row.device.id}/release`, body: { reason: 'Phone lost' } },
    ]);
    const list = await screen.findByRole('list', { name: 'Punch phone' });
    await waitFor(() => expect(within(within(list).getByRole('listitem', { name: 'iPhone 15' })).getByText('Released')).toBeInTheDocument());
    expect(within(list).queryByRole('button', { name: 'Release: iPhone 15' })).toBeNull();
  });

  it('already released meanwhile (409 NOT_ACTIVE): says so and shows the list as it is', async () => {
    const api = setup();
    const row = addDevice(api.punch, api.employee.id, { label: 'iPhone 15' });
    const { user } = open(api);
    await user.click(await screen.findByRole('button', { name: 'Release: iPhone 15' }));
    const dialog = await screen.findByRole('dialog', { name: 'Release iPhone 15?' });
    row.device = { ...row.device, status: 'REPLACED' };
    await user.type(within(dialog).getByLabelText(/^Reason/), 'New phone');
    await user.click(within(dialog).getByRole('button', { name: 'Release' }));
    expect(await screen.findByText(/This phone is no longer linked/)).toBeInTheDocument();
    expect(await screen.findByText('Replaced by another phone')).toBeInTheDocument();
  });

  it('Arabic first', async () => {
    const api = setup();
    addDevice(api.punch, api.employee.id, { label: 'iPhone 15', platform: 'ANDROID' });
    open(api, DEVICES, api.employee.id, 'ar');
    expect(await screen.findByRole('heading', { name: 'جوال التسجيل' })).toBeInTheDocument();
    expect(await screen.findByText('iPhone 15 · أندرويد')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'فك الربط: iPhone 15' })).toBeInTheDocument();
  });
});
