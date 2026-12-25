import { screen, within } from '@testing-library/react';
import { beforeEach, describe, expect, it } from 'vitest';
import { PERMISSION, type Permissions, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { type PeopleDb, createPeopleDb, employeeId } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { StructureGapPage } from './StructureGapPage';
import { StructurePage } from './StructurePage';

const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.employeeWrite]);
const READER = grantedPermissions([PERMISSION.employeeRead]);

// 12 synthetic people: 5 and 11 have left; 2 and 8 have no work location; everyone but 0 reports to 0.
function open(page: 'overview' | 'gap', { gap = '', permissions = HR, setUp }: { gap?: string; permissions?: Permissions; setUp?: (db: PeopleDb) => void } = {}) {
  const db = createPeopleDb({ count: 12 });
  setUp?.(db);
  window.history.replaceState(null, '', page === 'overview' ? '/people/structure' : `/people/structure/gaps?gap=${gap}`);
  const client = createMockApiClient(createPeopleHandlers(db));
  return { db, ...renderScreen(page === 'overview' ? <StructurePage /> : <StructureGapPage />, { client, permissions, locale: 'en' }) };
}

/** Employee 0 heads the unit without a parent: the top of the company. */
function headsTheCompany(db: PeopleDb) {
  const root = db.orgUnits.find((unit) => unit.parent_id === null)!;
  db.heads.set(root.id, { employee_id: employeeId(0), since: db.employees[0]!.hire_date });
}

beforeEach(() => {
  window.history.replaceState(null, '', '/');
});

describe('structure overview', () => {
  it('shows the numbers and every gap, and links the people chart', async () => {
    open('overview');
    expect(await screen.findByRole('link', { name: /Active employees\s*10/ })).toHaveAttribute('href', '/people/employees');
    expect(screen.getByRole('link', { name: /Departments\s*6/ })).toHaveAttribute('href', '/people/org');
    expect(screen.getByRole('link', { name: /Job titles\s*5/ })).toBeInTheDocument();
    expect(screen.getByRole('link', { name: /Open work locations\s*2/ })).toBeInTheDocument();
    const manager = screen.getByRole('link', { name: /Employees without a manager/ });
    expect(manager).toHaveAttribute('href', '/people/structure/gaps?gap=WITHOUT_MANAGER');
    // Employee 0 has no manager and heads no top unit: still to fix.
    expect(within(manager).getByText('Open the list to fix it')).toBeInTheDocument();
    expect(within(manager).queryByText(/top of the company/)).not.toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'People chart' })).toHaveAttribute('href', '/people/chart');
    expect(within(screen.getByRole('link', { name: /Employees without a department/ })).getByText('Complete, nobody is missing.')).toBeInTheDocument();
    expect(within(screen.getByRole('link', { name: /Employees without a work location/ })).getByText('2')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: /Departments without a head/ })).toHaveAttribute('href', '/people/org');
  });

  it('shows the without-manager gap as complete when only the top of the company is left (u677-2)', async () => {
    open('overview', { setUp: headsTheCompany });
    const manager = await screen.findByRole('link', { name: /Employees without a manager/ });
    expect(within(manager).getByText('Complete: only the top of the company is left (1), who needs no manager.')).toBeInTheDocument();
    expect(within(manager).queryByText('Open the list to fix it')).not.toBeInTheDocument();
  });

  it('counts the top of the company apart while others still lack a manager', async () => {
    open('overview', {
      setUp: (db) => {
        headsTheCompany(db);
        db.employees[3] = { ...db.employees[3]!, manager_id: null };
      },
    });
    const manager = await screen.findByRole('link', { name: /Employees without a manager/ });
    expect(within(manager).getByText('1 of them are at the top of the company and need no manager. Still to fix: 1.')).toBeInTheDocument();
    expect(within(manager).getByText('Open the list to fix it')).toBeInTheDocument();
  });

  it('hides the company-wide numbers from a reader of only some employees', async () => {
    open('overview', {
      setUp: (db) => {
        db.structure = { limited: true, seen: [] };
      },
    });
    expect(await screen.findByText(/You see the numbers of the employees you follow only/)).toBeInTheDocument();
    expect(screen.getByRole('link', { name: /Active employees/ })).toBeInTheDocument();
    expect(screen.queryByRole('link', { name: /^Departments/ })).not.toBeInTheDocument();
    expect(screen.queryByRole('link', { name: /Job titles/ })).not.toBeInTheDocument();
    expect(screen.queryByRole('link', { name: /Departments without a head/ })).not.toBeInTheDocument();
  });

  it('says so when there is nobody yet', async () => {
    open('overview', {
      setUp: (db) => {
        db.employees = [];
      },
    });
    expect(await screen.findByText('No active employees')).toBeInTheDocument();
  });
});

describe('a gap list', () => {
  it('gives the chosen people a work location at once; they leave the list', async () => {
    const { user, db } = open('gap', { gap: 'WITHOUT_WORK_LOCATION' });
    await user.click(await screen.findByRole('checkbox', { name: 'Choose everyone on this page' }));
    expect(screen.getByText('Chosen: 2')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Assign Work location to the chosen' }));
    const dialog = within(await screen.findByRole('dialog'));
    expect(dialog.getByText('Khalid Altajribi')).toBeInTheDocument();
    await user.click(dialog.getByRole('button', { name: 'Assign' }));
    expect(await dialog.findByText('Choose the value to assign.')).toBeInTheDocument();

    const jeddah = db.job.locations.find((place) => place.name_en === 'Jeddah branch')!;
    await dialog.findByRole('option', { name: 'Jeddah branch' });
    expect(dialog.queryByRole('option', { name: 'Example warehouse' })).not.toBeInTheDocument();
    await user.selectOptions(dialog.getByLabelText(/Work location/), jeddah.id);
    await user.type(dialog.getByLabelText(/^Reason/), 'New branch opened');
    await user.click(dialog.getByRole('button', { name: 'Assign' }));

    expect(await screen.findByText('Assigned to everyone: 2.')).toBeInTheDocument();
    expect(db.structure?.seen[0]).toMatchObject({ field: 'WORK_LOCATION', value: jeddah.id, employee_ids: [employeeId(2), employeeId(8)], reason: 'New branch opened' });
    expect(db.job.places.get(employeeId(2))).toBe(jeddah.id);
    expect(await screen.findByText('Every employee has a work location')).toBeInTheDocument();
  }, 40_000);

  it('marks a row whose change waits for a later day', async () => {
    const { user, db } = open('gap', { gap: 'WITHOUT_WORK_LOCATION' });
    await user.click(await screen.findByRole('button', { name: 'Assign Work location to Khalid Altajribi' }));
    const dialog = within(await screen.findByRole('dialog'));
    await dialog.findByRole('option', { name: 'Jeddah branch' });
    await user.selectOptions(dialog.getByLabelText(/Work location/), 'Jeddah branch');
    await user.click(dialog.getByRole('button', { name: 'First of next month' }));
    await user.type(dialog.getByLabelText(/^Reason/), 'Moves next month');
    await user.click(dialog.getByRole('button', { name: 'Schedule the change' }));

    expect(await screen.findByText(/^Saved for everyone \(1\); done on/)).toBeInTheDocument();
    expect(await screen.findByText(/^Done on/)).toBeInTheDocument();
    expect(db.job.places.get(employeeId(2))).toBeNull();
  }, 40_000);

  it('says per person why a manager was refused, and keeps the refused chosen', async () => {
    const { user } = open('gap', {
      gap: 'WITHOUT_MANAGER',
      setUp: (db) => {
        db.employees[3] = { ...db.employees[3]!, manager_id: null };
      },
    });
    expect(await screen.findByText(/always shows here, because nobody manages him/)).toBeInTheDocument();
    await user.click(await screen.findByRole('checkbox', { name: 'Choose everyone on this page' }));
    await user.click(screen.getByRole('button', { name: 'Assign Manager to the chosen' }));
    const dialog = within(await screen.findByRole('dialog'));
    await dialog.findByRole('option', { name: /\(E1004\)/ });
    // Employee 3 as his own manager; employee 0 is the signed-in user.
    await user.selectOptions(dialog.getByLabelText(/^Manager/), employeeId(3));
    await user.type(dialog.getByLabelText(/^Reason/), 'Reporting line fixed');
    await user.click(dialog.getByRole('button', { name: 'Assign' }));

    const outcome = await screen.findByRole('status', { name: 'Nobody was assigned. Refused: 2.' });
    expect(within(outcome).getByText('An employee cannot be his own manager.')).toBeInTheDocument();
    expect(within(outcome).getByText(/This is your own file/)).toBeInTheDocument();
    expect(screen.getByText('Chosen: 2')).toBeInTheDocument();
  }, 40_000);

  it('marks the top of the company on the without-manager list', async () => {
    open('gap', { gap: 'WITHOUT_MANAGER', setUp: headsTheCompany });
    const top = (await screen.findByRole('link', { name: 'Khalid Altajribi' })).closest('th')!;
    expect(within(top).getByText('Top of the company: no manager needed')).toBeInTheDocument();
  });

  it('lets a reader see the list without choosing or assigning', async () => {
    open('gap', { gap: 'WITHOUT_WORK_LOCATION', permissions: READER });
    expect(await screen.findByRole('link', { name: 'Khalid Altajribi' })).toBeInTheDocument();
    expect(screen.queryByRole('checkbox')).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^Assign/ })).not.toBeInTheDocument();
  });

  it('says so for a list it does not know', async () => {
    open('gap', { gap: 'SOMETHING' });
    expect(await screen.findByText('This list is not known.')).toBeInTheDocument();
  });
});
