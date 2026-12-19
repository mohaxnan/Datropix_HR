import { configure, screen, waitFor, within } from '@testing-library/react';
import { http } from 'msw';
import { beforeEach, describe, expect, it } from 'vitest';
import { PERMISSION, type Permissions, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { WorkLocationsPage } from './WorkLocationsPage';

configure({ asyncUtilTimeout: 8_000 });

const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.employeeWrite]);
const READER = grantedPermissions([PERMISSION.employeeRead]);

function open(permissions: Permissions = HR) {
  const db = createPeopleDb({ count: 8 });
  const sent: unknown[] = [];
  const spy = http.put('*/v1/people/work-locations/:location/head', async ({ request }) => {
    sent.push(await request.clone().json());
    return undefined;
  });
  const client = createMockApiClient([spy, ...createPeopleHandlers(db)]);
  return { db, sent, ...renderScreen(<WorkLocationsPage />, { client, permissions, locale: 'en' }) };
}

beforeEach(() => {
  window.history.replaceState(null, '', '/');
});

describe('the manager of a work location (T-0236, step «branch manager»)', () => {
  it('sets a manager from the active employees, with the version it read, then clears him', async () => {
    const { user, db, sent } = open();
    const card = () => within(screen.getByRole('heading', { name: 'Jeddah branch' }).closest('li')!);
    await screen.findByRole('heading', { name: 'Jeddah branch' });
    expect(card().getByText('No manager')).toBeInTheDocument();

    await user.click(card().getByRole('button', { name: 'Manager Jeddah branch' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'Manager of Jeddah branch' }));
    const picker = dialog.getByRole('combobox', { name: /^Manager/ });
    const offered = within(picker)
      .getAllByRole('option')
      .map((option) => option.getAttribute('value'))
      .filter(Boolean);
    const active = db.employees.filter((employee) => employee.status === 'ACTIVE');
    const inactive = db.employees.find((employee) => employee.status !== 'ACTIVE')!;
    expect(offered.length).toBeGreaterThan(0);
    expect(offered.every((id) => active.some((employee) => employee.id === id))).toBe(true);
    expect(offered).not.toContain(inactive.id);

    const chosen = active[1]!;
    await user.selectOptions(picker, chosen.id);
    expect(dialog.getByLabelText(/^Manager since/)).toHaveValue(db.today);
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Work location manager saved.')).toBeInTheDocument();
    expect(sent).toEqual([{ employee_id: chosen.id, since: db.today, expected_version: 1 }]);
    const place = db.job.locations.find((location) => location.name_en === 'Jeddah branch')!;
    expect(place).toMatchObject({ head: { employee: { id: chosen.id } }, version: 2 });
    expect(await card().findByText(chosen.full_name_en)).toBeInTheDocument();

    await user.click(card().getByRole('button', { name: 'Manager Jeddah branch' }));
    const again = within(await screen.findByRole('dialog', { name: 'Manager of Jeddah branch' }));
    await user.selectOptions(again.getByRole('combobox', { name: /^Manager/ }), '');
    expect(again.queryByLabelText(/^Manager since/)).not.toBeInTheDocument();
    await user.click(again.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Work location manager removed.')).toBeInTheDocument();
    expect(sent.at(-1)).toEqual({ employee_id: null, expected_version: 2 });
    expect(place.head).toBeNull();
  }, 40_000);

  it('says someone else changed the place, overwrites nothing and reloads on request', async () => {
    const { user, db } = open();
    await user.click(await screen.findByRole('button', { name: 'Manager Jeddah branch' }));
    const dialog = within(await screen.findByRole('dialog'));
    // Another admin renamed the place after this page read it.
    const place = db.job.locations.find((location) => location.name_en === 'Jeddah branch')!;
    place.version = 7;
    const chosen = db.employees.find((employee) => employee.status === 'ACTIVE')!;
    await user.selectOptions(dialog.getByRole('combobox', { name: /^Manager/ }), chosen.id);
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(await dialog.findByRole('alert')).toHaveTextContent('Someone else changed this work location after you opened it');
    expect(place.head).toBeNull();
    await user.click(dialog.getByRole('button', { name: 'Reload' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());

    // After the reload the page holds version 7 and the save goes through.
    await user.click(await screen.findByRole('button', { name: 'Manager Jeddah branch' }));
    const again = within(await screen.findByRole('dialog'));
    await user.selectOptions(again.getByRole('combobox', { name: /^Manager/ }), chosen.id);
    await user.click(again.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Work location manager saved.')).toBeInTheDocument();
  }, 40_000);

  it('a reader sees whether a place has a manager, but cannot set one', async () => {
    open(READER);
    expect(await screen.findByRole('heading', { name: 'Jeddah branch' })).toBeInTheDocument();
    expect(screen.getAllByText('No manager').length).toBeGreaterThan(0);
    expect(screen.queryByRole('button', { name: /^Manager/ })).not.toBeInTheDocument();
  });
});
