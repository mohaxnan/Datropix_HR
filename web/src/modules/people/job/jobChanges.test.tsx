import { addDays } from '@datropix/date-utils';
import { screen, waitFor, within } from '@testing-library/react';
import type { ReactElement } from 'react';
import { beforeEach, describe, expect, it } from 'vitest';
import { PERMISSION, type Permissions, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb, employeeId } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { EmployeeFormPage } from '../EmployeeFormPage';
import { EmployeeProfilePage } from '../EmployeeProfilePage';
import { JobChangesPage } from './JobChangesPage';
import { WorkLocationsPage } from './WorkLocationsPage';

const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.employeeWrite]);
const READER = grantedPermissions([PERMISSION.employeeRead]);
const ID = employeeId(4);

function open(page: ReactElement, permissions: Permissions = HR) {
  const db = createPeopleDb({ count: 8 });
  const client = createMockApiClient(createPeopleHandlers(db));
  return { db, ...renderScreen(page, { client, permissions, locale: 'en' }) };
}
const atJob = (id: string) => {
  window.history.replaceState(null, '', `/people/employees/${id}?tab=job`);
  return <EmployeeProfilePage id={id} />;
};

beforeEach(() => {
  window.history.replaceState(null, '', '/');
});

describe('job and work location', () => {
  it('plans a move for next month, then cancels it; his place stays', async () => {
    const { user, db } = open(atJob(ID));
    const before = db.job.places.get(ID);
    await user.click(await screen.findByRole('button', { name: 'Move or change' }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('button', { name: 'First of next month' }));
    await user.click(dialog.getByRole('button', { name: 'Schedule the change' }));
    expect(await dialog.findByText('Nothing is different yet. Change at least one field.')).toBeInTheDocument();

    await dialog.findByRole('option', { name: 'Jeddah branch' });
    expect(dialog.queryByRole('option', { name: 'Example warehouse' })).not.toBeInTheDocument();
    await user.selectOptions(dialog.getByLabelText(/Work location/), 'Jeddah branch');
    expect(dialog.getByText('Now: Head office')).toBeInTheDocument();
    await user.type(dialog.getByLabelText(/^Reason/), 'Opening of a branch');
    await user.click(dialog.getByRole('button', { name: 'Schedule the change' }));

    expect(await screen.findByText('The change is saved and will be done on its day.')).toBeInTheDocument();
    expect(await screen.findByText('Opening of a branch')).toBeInTheDocument();
    expect(db.job.places.get(ID)).toBe(before);

    await user.click(screen.getByRole('button', { name: /^Cancel change/ }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Yes, cancel the change' }));
    expect(await screen.findByText('The change is cancelled.')).toBeInTheDocument();
    expect(await screen.findByText('No coming changes.')).toBeInTheDocument();
    expect(db.job.changes.at(-1)).toMatchObject({ status: 'CANCELLED' });
  }, 40_000);

  it('moves him today, and the history says why', async () => {
    const { user, db } = open(atJob(ID));
    await user.click(await screen.findByRole('button', { name: 'Move or change' }));
    const dialog = within(await screen.findByRole('dialog'));
    const unit = db.orgUnits.find((entry) => entry.id !== db.employees[4]!.org_unit_id)!;
    await dialog.findByRole('option', { name: unit.name_en });
    await user.selectOptions(dialog.getByLabelText(/Department/), unit.id);
    await user.type(dialog.getByLabelText(/^Reason/), 'Team was split');
    await user.click(dialog.getByRole('button', { name: 'Make the change' }));
    expect(await screen.findByText('The change is done.')).toBeInTheDocument();
    expect(db.employees[4]!.org_unit_id).toBe(unit.id);

    await user.click(screen.getByRole('tab', { name: 'History' }));
    const history = within(await screen.findByRole('list', { name: 'Employment history' }));
    expect(history.getByText('Team was split')).toBeInTheDocument();
    expect(history.getByText(unit.name_en)).toBeInTheDocument();
  }, 40_000);

  it('says on the field why a manager is refused, and above the form that it is his own file', async () => {
    const circle = open(atJob(ID));
    // Employee 6 reports to employee 4.
    circle.db.employees = circle.db.employees.map((e) => (e.id === employeeId(6) ? { ...e, manager_id: ID } : e));
    const { user } = circle;
    await user.click(await screen.findByRole('button', { name: 'Move or change' }));
    const dialog = within(await screen.findByRole('dialog'));
    await waitFor(() => expect(dialog.getByLabelText(/Manager/)).toContainElement(dialog.getByRole('option', { name: new RegExp(circle.db.employees[6]!.employee_code) })));
    await user.selectOptions(dialog.getByLabelText(/Manager/), employeeId(6));
    await user.type(dialog.getByLabelText(/^Reason/), 'Test');
    await user.click(dialog.getByRole('button', { name: 'Make the change' }));
    expect(await dialog.findByText('This manager reports to the employee, directly or through others.')).toBeInTheDocument();
    expect(dialog.getByLabelText(/Manager/)).toBeInvalid();
    circle.unmount();

    const own = open(atJob(employeeId(0)));
    await own.user.click(await screen.findByRole('button', { name: 'Move or change' }));
    const form = within(await screen.findByRole('dialog'));
    await form.findByRole('option', { name: 'Jeddah branch' });
    await own.user.selectOptions(form.getByLabelText(/Work location/), 'Jeddah branch');
    await own.user.type(form.getByLabelText(/^Reason/), 'Test');
    await own.user.click(form.getByRole('button', { name: 'Make the change' }));
    expect(await form.findByText(/This is your own file/)).toBeInTheDocument();
  }, 60_000);

  it('a reader sees the coming change and cannot touch it', async () => {
    open(atJob(employeeId(1)), READER);
    expect(await screen.findByText('افتتاح فرع جديد')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Move or change' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^Cancel change/ })).not.toBeInTheDocument();
  }, 20_000);

  it('the edit form does not undo a move made while it was open', async () => {
    const { user, db } = open(<EmployeeFormPage id={ID} />);
    const mobile = await screen.findByLabelText(/^Mobile/);
    expect(screen.queryByLabelText(/^Department/)).not.toBeInTheDocument();
    const unit = db.orgUnits.find((entry) => entry.id !== db.employees[4]!.org_unit_id)!.id;
    db.employees = db.employees.map((e) => (e.id === ID ? { ...e, org_unit_id: unit } : e));
    await user.clear(mobile);
    await user.type(mobile, '+966500000099');
    await user.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(db.employees[4]).toMatchObject({ mobile: '+966500000099', org_unit_id: unit }));
  }, 30_000);
});

describe('the whole company', () => {
  it('lists what is coming and what could not be done, with the cause', async () => {
    const { user, db } = open(<JobChangesPage />);
    const name = db.employees[1]!.full_name_en;
    expect(await screen.findByRole('link', { name })).toHaveAttribute('href', `/people/employees/${employeeId(1)}?tab=job`);
    await user.selectOptions(screen.getByLabelText('Show'), 'Not done');
    expect(await screen.findByText(/This work location is closed\./)).toBeInTheDocument();
    await user.selectOptions(screen.getByLabelText('Show'), 'Cancelled');
    expect(await screen.findByText('No cancelled changes')).toBeInTheDocument();
  }, 20_000);

  it('loads the rest of a long list', async () => {
    const { user, db } = open(<JobChangesPage />, READER);
    const first = db.job.changes[0]!;
    for (let n = 1; n <= 30; n += 1) {
      db.job.changes.push({ ...first, id: `extra-${n}`, effective_date: addDays(first.effective_date, n), reason: `Reason ${n}` });
    }
    await user.click(await screen.findByRole('button', { name: 'Show more' }));
    expect(await screen.findByText('Reason 30')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Show more' })).not.toBeInTheDocument();
  }, 30_000);
});

describe('work locations', () => {
  it('adds one, refuses a used code, then closes it', async () => {
    const { user, db } = open(<WorkLocationsPage />);
    await user.click(await screen.findByRole('button', { name: 'Add work location' }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.type(dialog.getByLabelText(/Name in Arabic/), 'فرع المثال');
    await user.type(dialog.getByLabelText(/Name in English/), 'Example branch');
    await user.click(dialog.getByText('City and code (optional)'));
    await user.type(dialog.getByLabelText('Code'), 'L1');
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(await dialog.findByText('Another location has this code.')).toBeInTheDocument();
    await user.type(dialog.getByLabelText('Code'), '9');
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Work location saved.')).toBeInTheDocument();

    await user.click(await screen.findByRole('button', { name: 'Close Example branch' }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Close' }));
    expect(await screen.findByText('Work location closed.')).toBeInTheDocument();
    expect(db.job.locations.at(-1)).toMatchObject({ code: 'L19', status: 'ARCHIVED', city: null });
  }, 40_000);

  it('a reader sees the list without actions', async () => {
    open(<WorkLocationsPage />, READER);
    expect(await screen.findByRole('heading', { name: 'Jeddah branch' })).toBeInTheDocument();
    expect(screen.queryByRole('button')).not.toBeInTheDocument();
  });
});
