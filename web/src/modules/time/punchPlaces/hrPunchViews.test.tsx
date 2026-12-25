import type { Schemas } from '@datropix/api-client';
import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { createPunchPlacesDb, createPunchPlacesHandlers } from '@/mocks/punchPlacesHandlers';
import { createSettingsHandlers } from '@/mocks/settingsHandlers';
import { createTimeDb, createTimeHandlers, notChecked } from '@/mocks/timeHandlers';
import { renderScreen } from '@/test/fakeApi';
import { DailyBoardPage } from '../DailyBoardPage';
import { PunchesPage } from '../PunchesPage';
import type { PunchRecord } from '../timeTypes';
import { PunchPlacesPage } from './PunchPlacesPage';

vi.setConfig({ testTimeout: 30_000 });

const READ = [PERMISSION.timeAttendanceRead, PERMISSION.employeeRead];
const HR = [...READ, PERMISSION.timePunchPositionRead];
const HEAD_OFFICE: Schemas['PunchPlace'] = { id: '0e300000-0000-4000-8000-000000000001', name_ar: 'المكتب الرئيسي', name_en: 'Head office' };

function setup(extra: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 6 });
  const time = createTimeDb({ employees: people.employees, withPunches: false });
  const punch = createPunchPlacesDb();
  const sent: Array<{ method: string; path: string; url: string; body: unknown }> = [];
  const client = createMockApiClient([
    http.all('*', async ({ request }) => {
      const text = request.method === 'GET' ? '' : await request.clone().text();
      sent.push({ method: request.method, path: new URL(request.url).pathname, url: request.url, body: text ? JSON.parse(text) : null });
      return undefined;
    }),
    ...extra,
    ...createPunchPlacesHandlers({ db: punch, job: people.job, policies: time.policies, employees: () => people.employees }),
    ...createPeopleHandlers(people),
    ...createSettingsHandlers(),
    ...createTimeHandlers(time),
  ]);
  return { client, people, time, punch, sent, employee: people.employees[0]! };
}

let seq = 0;
/** A punch a few seconds ago (today, Saudi time, inside the page's default range). */
function punchOf(employeeId: string, patch: Partial<PunchRecord>): PunchRecord {
  seq += 1;
  return {
    id: `81000000-0000-4000-8000-${seq.toString(16).padStart(12, '0')}`,
    employee_id: employeeId,
    punched_at: new Date(Date.now() - 1_000 * seq).toISOString(),
    direction: 'IN',
    source: 'SELF_WEB',
    recorded_by_membership_id: null,
    created_at: '2026-12-01T07:00:00Z',
    ...notChecked(),
    ...patch,
  };
}

/** One of each: outside (420 m, kept), outside with a mocked position (not kept), inside, and a device import. */
function seedPunches(api: ReturnType<typeof setup>) {
  const outside = punchOf(api.employee.id, { verdict: 'OUTSIDE', distance_m: 420, accuracy_m: 25, flags: ['OUTSIDE_FENCE'] });
  const mocked = punchOf(api.employee.id, { verdict: 'OUTSIDE', distance_m: 1300, accuracy_m: 8, flags: ['OUTSIDE_FENCE', 'MOCKED_POSITION'], direction: 'OUT' });
  const inside = punchOf(api.employee.id, { verdict: 'INSIDE', location: HEAD_OFFICE, distance_m: 30, accuracy_m: 12 });
  const imported = punchOf(api.employee.id, { source: 'IMPORT' });
  api.time.punches.push(outside, mocked, inside, imported);
  api.punch.positions.set(outside.id, { punch_id: outside.id, latitude: '24.7136', longitude: '46.6753', accuracy_m: 25 });
  return { outside, mocked, inside, imported };
}

async function showPunches(api: ReturnType<typeof setup>, permissions: readonly string[]) {
  const view = renderScreen(<PunchesPage />, { client: api.client, locale: 'en', permissions: grantedPermissions(permissions) });
  const picker = (await screen.findAllByLabelText(/^Employee/))[0]!;
  await waitFor(() => expect(within(picker).getAllByRole('option').length).toBeGreaterThan(1));
  await view.user.selectOptions(picker, api.employee.id);
  await view.user.click(screen.getByRole('button', { name: 'Show' }));
  const table = await screen.findByRole('table', { name: 'Employee punches' });
  return { ...view, table };
}

beforeEach(() => window.history.replaceState(null, '', '/'));
afterEach(() => vi.restoreAllMocks());

describe('HR punch list — place facts (T-0242 W3)', () => {
  it('shows verdict, place by name, distance, accuracy and flags, never a coordinate and never "verified"', async () => {
    const api = setup();
    seedPunches(api);
    const { table } = await showPunches(api, HR);
    expect(within(table).getByText('Outside the fence · 420 m from the nearest place')).toBeInTheDocument();
    expect(within(table).getByText('Inside the fence of Head office')).toBeInTheDocument();
    expect(within(table).getByText('No place check')).toBeInTheDocument();
    expect(within(table).getByText('Device accuracy ± 25 m')).toBeInTheDocument();
    expect(within(table).getByText('The device reported a mocked position')).toBeInTheDocument();
    expect(within(table).getAllByText('Self check-in, browser')).toHaveLength(3);
    expect(table.textContent).not.toMatch(/24\.71|46\.67/);
    expect(table.textContent).not.toMatch(/verified/i);
    expect(api.sent.some((request) => request.path.endsWith('/position'))).toBe(false);
    expect(api.sent.every((request) => !/latitude|longitude/.test(request.url))).toBe(true);
  });

  it('counts the punches outside the fence per day and filters outside / mocked', async () => {
    const api = setup();
    seedPunches(api);
    const { table, user } = await showPunches(api, HR);
    const perDay = screen.getByRole('region', { name: 'Punches outside the fence per day' });
    expect(within(perDay).getAllByRole('listitem').map((item) => item.textContent?.trim().endsWith(': 2'))).toContain(true);
    const filters = screen.getByRole('group', { name: 'Filter punches by place' });
    await user.click(within(filters).getByRole('button', { name: 'Mocked position' }));
    let rows = within(screen.getByRole('table', { name: 'Employee punches' })).getAllByRole('row');
    expect(rows).toHaveLength(2);
    await user.click(within(filters).getByRole('button', { name: 'Outside the fence' }));
    rows = within(screen.getByRole('table', { name: 'Employee punches' })).getAllByRole('row');
    expect(rows).toHaveLength(3);
    await user.click(within(filters).getByRole('button', { name: 'All' }));
    expect(within(table).getAllByRole('row')).toHaveLength(5);
  });

  it('a manager without the position right sees the verdicts but never the button', async () => {
    const api = setup();
    seedPunches(api);
    const { table } = await showPunches(api, READ);
    expect(within(table).getByText('Outside the fence · 420 m from the nearest place')).toBeInTheDocument();
    expect(within(table).queryByRole('button', { name: /^Show position: / })).toBeNull();
  });

  it('"show position" only where coordinates may be kept; read only after "show the coordinates", with the audit line', async () => {
    const api = setup();
    const { outside } = seedPunches(api);
    const { table, user } = await showPunches(api, HR);
    // Outside and mocked: yes. Inside and the import: no.
    const buttons = within(table).getAllByRole('button', { name: /^Show position: / });
    expect(buttons).toHaveLength(2);
    const outsideRow = within(table).getByText('Outside the fence · 420 m from the nearest place').closest('tr')!;
    await user.click(within(outsideRow).getByRole('button', { name: /^Show position: / }));
    const dialog = await screen.findByRole('dialog', { name: 'Punch position' });
    expect(within(dialog).getByText('Every view of the coordinates is recorded.')).toBeInTheDocument();
    expect(api.punch.positionReads).toEqual([]);
    expect(dialog.textContent).not.toMatch(/24\.7136/);
    await user.click(within(dialog).getByRole('button', { name: 'Show the coordinates' }));
    expect(await within(dialog).findByText('24.7136')).toBeInTheDocument();
    expect(within(dialog).getByText('46.6753')).toBeInTheDocument();
    expect(api.punch.positionReads).toEqual([outside.id]);
    expect(within(dialog).queryByRole('link')).toBeNull();
    await user.click(within(dialog).getAllByRole('button', { name: 'Close' })[0]!);
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(screen.queryByText('24.7136')).toBeNull();
  });

  it('none kept (404) says so; the copy button copies the text only', async () => {
    const api = setup();
    seedPunches(api);
    const { table, user } = await showPunches(api, HR);
    // After userEvent.setup(), which puts its own clipboard on the navigator.
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
    const mockedRow = within(table).getByText('The device reported a mocked position').closest('tr')!;
    await user.click(within(mockedRow).getByRole('button', { name: /^Show position: / }));
    let dialog = await screen.findByRole('dialog', { name: 'Punch position' });
    await user.click(within(dialog).getByRole('button', { name: 'Show the coordinates' }));
    expect(await within(dialog).findByText(/No coordinates are kept for this punch/)).toBeInTheDocument();
    await user.click(within(dialog).getAllByRole('button', { name: 'Close' })[0]!);

    const outsideRow = within(table).getByText('Outside the fence · 420 m from the nearest place').closest('tr')!;
    await user.click(within(outsideRow).getByRole('button', { name: /^Show position: / }));
    dialog = await screen.findByRole('dialog', { name: 'Punch position' });
    await user.click(within(dialog).getByRole('button', { name: 'Show the coordinates' }));
    await user.click(await within(dialog).findByRole('button', { name: 'Copy the coordinates' }));
    expect(writeText).toHaveBeenCalledWith('24.7136, 46.6753');
    expect(await within(dialog).findByText('Coordinates copied.')).toBeInTheDocument();
  });

  it('a 403 on the read says the right is needed', async () => {
    const api = setup([http.get('*/v1/time/punches/:id/position', () => HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: null, details: [] } }, { status: 403 }))]);
    seedPunches(api);
    const { table, user } = await showPunches(api, HR);
    const outsideRow = within(table).getByText('Outside the fence · 420 m from the nearest place').closest('tr')!;
    await user.click(within(outsideRow).getByRole('button', { name: /^Show position: / }));
    const dialog = await screen.findByRole('dialog', { name: 'Punch position' });
    await user.click(within(dialog).getByRole('button', { name: 'Show the coordinates' }));
    expect(await within(dialog).findByText('Showing coordinates needs the punch position read right.')).toBeInTheDocument();
  });

  it('Arabic: the chips read «خارج النطاق» and «داخل نطاق …», never «موثّق»', async () => {
    const api = setup();
    seedPunches(api);
    const view = renderScreen(<PunchesPage />, { client: api.client, locale: 'ar', permissions: grantedPermissions(HR) });
    const picker = (await screen.findAllByLabelText(/^الموظف/))[0]!;
    await waitFor(() => expect(within(picker).getAllByRole('option').length).toBeGreaterThan(1));
    await view.user.selectOptions(picker, api.employee.id);
    await view.user.click(screen.getByRole('button', { name: 'عرض' }));
    const table = await screen.findByRole('table', { name: 'بصمات الموظف' });
    expect(within(table).getByText('خارج النطاق · 420 م عن أقرب موقع')).toBeInTheDocument();
    expect(within(table).getByText('داخل نطاق المكتب الرئيسي')).toBeInTheDocument();
    expect(table.textContent).not.toMatch(/موثّق/);
  });
});

describe('daily board, today — outside the fence (T-0242 W3)', () => {
  it('counts outside and mocked punches and filters the employees who have them', async () => {
    const api = setup();
    seedPunches(api);
    const { user } = renderScreen(<DailyBoardPage />, { client: api.client, locale: 'en', permissions: grantedPermissions(READ) });
    await user.click(await screen.findByRole('button', { name: 'Today' }));
    const table = await screen.findByRole('table', { name: "Today's punches so far" });
    await within(table).findByRole('row', { name: new RegExp(api.employee.full_name_en) });
    const tile = (label: string) => screen.getByText(label).closest('div')!;
    await waitFor(() => expect(within(tile('Punches outside the fence')).getByRole('definition')).toHaveTextContent('2'));
    expect(within(tile('Punches with a mocked position')).getByRole('definition')).toHaveTextContent('1');
    const filters = screen.getByRole('group', { name: 'Filter by status' });
    await user.click(within(filters).getByRole('button', { name: 'Mocked position' }));
    const rows = within(screen.getByRole('table', { name: "Today's punches so far" })).getAllByRole('row');
    expect(rows).toHaveLength(2);
    expect(rows[1]).toHaveTextContent(api.employee.full_name_en);
    expect(rows[1]).toHaveTextContent('mocked position');
    expect(screen.getByRole('table', { name: "Today's punches so far" }).textContent).not.toMatch(/24\.71/);
  });
});

describe('punch places — phone binding tab (T-0242 W1 part for S3)', () => {
  const TYPES = http.get('*/v1/approvals/request-types', () =>
    HttpResponse.json({ items: [{ id: '7a000000-0000-4000-8000-000000000001', code: 'time.device_binding' }], page: { next_cursor: null } }),
  );

  function open(api: ReturnType<typeof setup>) {
    window.history.replaceState(null, '', '/admin/time/punch-places?tab=devices');
    return renderScreen(<PunchPlacesPage />, { client: api.client, locale: 'en', permissions: grantedPermissions([...READ, PERMISSION.timeDeviceManage]) });
  }

  it('three radio cards with their effect, the limits, the chain link; saves the chosen mode', async () => {
    const api = setup([TYPES]);
    const { user } = open(api);
    expect(await screen.findByRole('tab', { name: 'Phone binding' })).toHaveAttribute('aria-selected', 'true');
    const off = await screen.findByRole('radio', { name: 'No binding' });
    expect(off).toBeChecked();
    expect(screen.getAllByRole('radio')).toHaveLength(3);
    expect(screen.getByRole('radio', { name: 'Block the whole app on an unlinked phone' })).toHaveAccessibleDescription(/opens only the phone-link request/);
    expect(screen.getByText(/Binding is for phones only/)).toBeInTheDocument();
    expect(screen.getByText(/does not stop someone tampering/)).toBeInTheDocument();
    expect(await screen.findByRole('link', { name: 'Open the approval chain' })).toHaveAttribute(
      'href',
      '/admin/request-types/7a000000-0000-4000-8000-000000000001?tab=paths',
    );
    expect(screen.getByRole('button', { name: 'Save the binding mode' })).toBeDisabled();
    await user.click(screen.getByRole('radio', { name: 'Block punches from an unlinked phone' }));
    await user.click(screen.getByRole('button', { name: 'Save the binding mode' }));
    expect(await screen.findByText('Phone binding mode saved.')).toBeInTheDocument();
    expect(api.sent.filter((request) => request.method === 'PATCH').at(-1)!.body).toEqual({
      changes: [{ key: 'time.device_binding.mode', value: 'BLOCK_PUNCH' }],
    });
  });

  /** The paths of the new-phone request: one published path with the given steps, one draft path that the system approves. */
  function chains(steps: Array<Record<string, unknown>>) {
    const step = (spec: Record<string, unknown>) => ({ membership_id: null, role_code: null, manager_level: null, sla_days: 0, on_timeout: 'ESCALATE', if_no_actor: 'ESCALATE', ...spec });
    return http.get('*/v1/approvals/request-types/:id/chains', () =>
      HttpResponse.json({
        items: [
          { id: 'c1', name: 'Phones', priority: 1, active: true, condition: null, version: 1, steps: steps.map(step) },
          { id: 'c2', name: 'Draft', priority: 2, active: false, condition: null, version: 1, steps: [step({ actor: 'AUTO_APPROVE' })] },
        ],
        page: { next_cursor: null },
      }),
    );
  }
  const AUTO = /approves a new-phone request without anyone looking at it/;

  it('warns when a published path lets the system approve a new phone (S3-10)', async () => {
    const api = setup([TYPES, chains([{ actor: 'DIRECT_MANAGER', sla_days: 2, on_timeout: 'AUTO_APPROVE' }])]);
    open(api);
    expect(await screen.findByText(AUTO)).toBeInTheDocument();
  });

  it('says nothing when a person approves every published path (a draft path does not count)', async () => {
    const api = setup([TYPES, chains([{ actor: 'DIRECT_MANAGER', sla_days: 2, on_timeout: 'ESCALATE' }])]);
    open(api);
    expect(await screen.findByRole('link', { name: 'Open the approval chain' })).toBeInTheDocument();
    await waitFor(() => expect(api.sent.some((request) => request.path.endsWith('/chains'))).toBe(true));
    expect(screen.queryByText(AUTO)).toBeNull();
  });

  it('without the right (server can_change false): the mode as text and why it cannot change', async () => {
    const row: Schemas['SettingView'] = {
      key: 'time.device_binding.mode',
      group: 'ATTENDANCE',
      value_type: 'STRING',
      value: 'BLOCK_APP',
      default_value: 'OFF',
      is_default: false,
      can_change: false,
      changed_at: null,
      changed_by: null,
    };
    const api = setup([TYPES, http.get('*/v1/tenancy/settings', () => HttpResponse.json({ settings: [row] }))]);
    open(api);
    expect(await screen.findByText('Changing it needs the punch devices right.')).toBeInTheDocument();
    expect(screen.getByText('Block the whole app on an unlinked phone')).toBeInTheDocument();
    expect(screen.queryByRole('radio')).toBeNull();
    expect(screen.queryByRole('button', { name: 'Save the binding mode' })).toBeNull();
  });
});

describe('location policy — keep coordinates outside the fence (S2 flag in the W1 dialog)', () => {
  it('on by default, hidden for "not allowed", unticked is sent as false', async () => {
    const api = setup();
    window.history.replaceState(null, '', '/admin/time/punch-places?tab=policies');
    const { user } = renderScreen(<PunchPlacesPage />, {
      client: api.client,
      locale: 'en',
      permissions: grantedPermissions([...READ, PERMISSION.timeShiftManage, PERMISSION.employeeWrite]),
    });
    await screen.findByRole('list', { name: 'Punch place policies in order' });
    await user.click(screen.getByRole('button', { name: 'New place policy' }));
    const dialog = await screen.findByRole('dialog', { name: 'New place policy' });
    expect(within(dialog).queryByRole('checkbox', { name: 'Keep the coordinates of punches outside the fence' })).toBeNull();
    await user.type(within(dialog).getByLabelText(/^Policy name/), 'Remote');
    await user.click(within(dialog).getByRole('radio', { name: 'All employees' }));
    await user.click(within(dialog).getByRole('radio', { name: 'Anywhere' }));
    const keep = within(dialog).getByRole('checkbox', { name: 'Keep the coordinates of punches outside the fence' });
    expect(keep).toBeChecked();
    expect(within(dialog).getByText(/coordinates pile up twice a day/)).toBeInTheDocument();
    expect(within(dialog).getByText(/shows the privacy notice again/)).toBeInTheDocument();
    await user.click(keep);
    expect(within(dialog).queryByText(/coordinates pile up twice a day/)).toBeNull();
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Policy “Remote” saved.')).toBeInTheDocument();
    const body = api.sent.filter((request) => request.method === 'POST').at(-1)!.body as { punch_location: Record<string, unknown> };
    expect(body.punch_location).toEqual({ mode: 'ANYWHERE', channels: ['MOBILE'], location_group_id: null, keep_outside_position: false });
  });
});
