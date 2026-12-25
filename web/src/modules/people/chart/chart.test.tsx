import { screen, waitFor, within } from '@testing-library/react';
import { http } from 'msw';
import { beforeEach, describe, expect, it } from 'vitest';
import { PERMISSION, type Permissions, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { type PeopleDb, createPeopleDb, employeeId } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { PeopleChartPage } from './PeopleChartPage';

const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.employeeWrite]);
const READER = grantedPermissions([PERMISSION.employeeRead]);

// Synthetic people: 0 (Ahmad Almithali) manages everyone else; 5 and 11 have left (never on the chart).
function open({ count = 12, path = '/people/chart', permissions = HR, setUp }: { count?: number; path?: string; permissions?: Permissions; setUp?: (db: PeopleDb) => void } = {}) {
  const db = createPeopleDb({ count });
  setUp?.(db);
  window.history.replaceState(null, '', path);
  // Every chart read the screen makes, in order (falls through to the real mock handlers).
  const reads: string[] = [];
  const spy = http.get('*/v1/people/chart*', ({ request }) => {
    reads.push(new URL(request.url).pathname);
  });
  const client = createMockApiClient([spy, ...createPeopleHandlers(db)]);
  return { db, reads, ...renderScreen(<PeopleChartPage />, { client, permissions, locale: 'en' }) };
}

beforeEach(() => {
  window.history.replaceState(null, '', '/');
});

describe('people chart', () => {
  it('starts from the top and opens one level per click, read once', async () => {
    const { user, reads } = open();
    expect(await screen.findByRole('link', { name: 'Ahmad Almithali' })).toHaveAttribute('href', `/people/employees/${employeeId(0)}`);
    expect(screen.getByText('Direct reports: 9')).toBeInTheDocument();
    const toggle = screen.getByRole('button', { name: 'Direct reports of Ahmad Almithali: 9' });
    expect(toggle).toHaveAttribute('aria-expanded', 'false');
    expect(screen.queryByRole('list', { name: 'Direct reports of Ahmad Almithali' })).not.toBeInTheDocument();

    await user.click(toggle);
    const level = await screen.findByRole('list', { name: 'Direct reports of Ahmad Almithali' });
    expect(toggle).toHaveAttribute('aria-expanded', 'true');
    expect(within(level).getAllByRole('listitem')).toHaveLength(9);
    expect(within(level).getByRole('link', { name: 'Khalid Altajribi' })).toBeInTheDocument();
    // A leaf has nothing to open.
    expect(screen.queryByRole('button', { name: /Direct reports of Khalid Altajribi/ })).not.toBeInTheDocument();

    await user.click(toggle);
    expect(screen.queryByRole('list', { name: 'Direct reports of Ahmad Almithali' })).not.toBeInTheDocument();
    await user.click(toggle);
    await screen.findByRole('list', { name: 'Direct reports of Ahmad Almithali' });
    expect(reads.filter((path) => path.endsWith('/reports'))).toEqual([`/v1/people/chart/${employeeId(0)}/reports`]);
  });

  it('pages a long level with "show more"', async () => {
    const { user } = open({ count: 70 });
    await user.click(await screen.findByRole('button', { name: /^Direct reports of Ahmad Almithali/ }));
    const level = await screen.findByRole('list', { name: 'Direct reports of Ahmad Almithali' });
    expect(within(level).getAllByRole('listitem')).toHaveLength(50);
    await user.click(screen.getByRole('button', { name: 'Show more direct reports of Ahmad Almithali' }));
    await waitFor(() => expect(within(level).getAllByRole('listitem')).toHaveLength(58));
    expect(screen.queryByRole('button', { name: 'Show more direct reports of Ahmad Almithali' })).not.toBeInTheDocument();
  });

  it('jumps to a searched person and shows the managers above him', async () => {
    const { user } = open();
    await screen.findByRole('link', { name: 'Ahmad Almithali' });
    await user.type(screen.getByRole('searchbox', { name: 'Find a person' }), 'Khalid');
    const results = await screen.findByRole('list', { name: 'Search results' });
    expect(screen.getByText('Found: 1')).toBeInTheDocument();
    await user.click(within(results).getByRole('link', { name: /Khalid Altajribi/ }));

    expect(window.location.search).toBe(`?person=${employeeId(2)}`);
    const heading = await screen.findByRole('heading', { name: 'The chart from Khalid Altajribi' });
    await waitFor(() => expect(heading).toHaveFocus());
    const path = screen.getByRole('navigation', { name: 'Managers above Khalid Altajribi' });
    expect(within(path).getByText('Ahmad Almithali')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Back to the top of the chart' })).toHaveAttribute('href', '/people/chart');
    expect(screen.queryByRole('link', { name: /Open the chart from Khalid Altajribi/ })).not.toBeInTheDocument();
  });

  it('says so for a person who is not on the chart (404)', async () => {
    open({ path: `/people/chart?person=${employeeId(5)}` });
    expect(await screen.findByText('This person is not on your chart')).toBeInTheDocument();
  });

  it('says nobody is above the top person', async () => {
    open({ path: `/people/chart?person=${employeeId(0)}` });
    expect(await screen.findByText('Nobody manages Ahmad Almithali: he is at the top of the chart.')).toBeInTheDocument();
    // He starts open: his direct reports show at once.
    expect(await screen.findByRole('list', { name: 'Direct reports of Ahmad Almithali' })).toBeInTheDocument();
  });

  it('marks the top of the company', async () => {
    open({
      setUp: (db) => {
        const root = db.orgUnits.find((unit) => unit.parent_id === null)!;
        db.heads.set(root.id, { employee_id: employeeId(0), since: db.employees[0]!.hire_date });
      },
    });
    await screen.findByRole('link', { name: 'Ahmad Almithali' });
    expect(screen.getByText('Top of the company')).toBeInTheDocument();
  });

  it('tells a reader of only some employees, and offers him no assignment', async () => {
    open({
      setUp: (db) => {
        db.structure = { limited: true, seen: [] };
      },
    });
    expect(await screen.findByText(/You see the people you follow only/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^Assign a manager/ })).not.toBeInTheDocument();
  });

  it('offers no assignment without the write right', async () => {
    const { user } = open({ permissions: READER });
    await user.click(await screen.findByRole('button', { name: /^Direct reports of Ahmad Almithali/ }));
    await screen.findByRole('list', { name: 'Direct reports of Ahmad Almithali' });
    expect(screen.queryByRole('button', { name: /^Assign a manager/ })).not.toBeInTheDocument();
  });

  it('assigns a manager from a node; a loop is refused, then a good one moves him', async () => {
    const { user, db } = open({
      setUp: (db) => {
        db.employees[3] = { ...db.employees[3]!, manager_id: employeeId(1) };
      },
    });
    await user.click(await screen.findByRole('button', { name: /^Direct reports of Ahmad Almithali/ }));
    await user.click(await screen.findByRole('button', { name: 'Assign a manager to Sara Alnamuthaji' }));
    let dialog = within(await screen.findByRole('dialog'));
    await dialog.findByRole('option', { name: /\(E1004\)/ });
    // Noura reports to Sara: Sara cannot report to Noura.
    await user.selectOptions(dialog.getByLabelText(/^Manager/), employeeId(3));
    await user.type(dialog.getByLabelText(/^Reason/), 'Reporting line fixed');
    await user.click(dialog.getByRole('button', { name: 'Assign' }));
    const refused = await screen.findByRole('status', { name: 'Nobody was assigned. Refused: 1.' });
    expect(within(refused).getByText(/reports to this employee, directly or through others/)).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: /Direct reports of Sara Alnamuthaji: 1/ }));
    await user.click(await screen.findByRole('button', { name: 'Assign a manager to Noura Almithali' }));
    dialog = within(await screen.findByRole('dialog'));
    await dialog.findByRole('option', { name: /\(E1003\)/ });
    await user.selectOptions(dialog.getByLabelText(/^Manager/), employeeId(2));
    await user.type(dialog.getByLabelText(/^Reason/), 'Moves to Khalid');
    await user.click(dialog.getByRole('button', { name: 'Assign' }));
    expect(await screen.findByRole('status', { name: 'Assigned to everyone: 1.' })).toBeInTheDocument();
    expect(db.structure?.seen.at(-1)).toMatchObject({ field: 'MANAGER', value: employeeId(2), employee_ids: [employeeId(3)] });
    // The open levels are read again: Khalid now has someone to open.
    expect(await screen.findByRole('button', { name: 'Direct reports of Khalid Altajribi: 1' })).toBeInTheDocument();
  }, 40_000);
});
