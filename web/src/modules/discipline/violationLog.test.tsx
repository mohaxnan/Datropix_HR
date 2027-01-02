import { addDays } from '@datropix/date-utils';
import { screen, waitFor, within } from '@testing-library/react';
import { http, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createDisciplineDb, createDisciplineHandlers, linkDisciplineFiles } from '@/mocks/disciplineHandlers';
import { createFilesDb, createFilesHandlers, seedFile } from '@/mocks/filesHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { foldedFilters, keepSearch, logQuery, logSearch, NO_LOG_FILTERS, readLogFilters, reasonOfState } from './logModel';
import { ViolationPage, ViolationsPage } from './ViolationsPages';

vi.setConfig({ testTimeout: 25_000 });

const READER = grantedPermissions([PERMISSION.employeeRead, PERMISSION.disciplineRead]);
const HR = grantedPermissions([PERMISSION.employeeRead, PERMISSION.disciplineRead, PERMISSION.disciplineRecord]);

function mockApi(extra: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 8 });
  const db = createDisciplineDb({ people });
  const files = createFilesDb();
  linkDisciplineFiles(db, files);
  const asked: URLSearchParams[] = [];
  const watch = http.get('*/v1/discipline/log', ({ request }) => {
    asked.push(new URL(request.url).searchParams);
    return undefined;
  });
  const client = createMockApiClient([...extra, watch, ...createPeopleHandlers(people), ...createFilesHandlers(files), ...createDisciplineHandlers(db)]);
  return { client, db, people, files, asked };
}

const rows = () => within(screen.getByRole('table', { name: 'Recorded violations' })).getAllByRole('row').slice(1);

beforeEach(() => {
  keepSearch('');
  window.history.replaceState(null, '', '/discipline/violations');
});

describe('the filters in the address', () => {
  const employee = 'e1000000-0000-4000-8000-000000000001';

  it('goes there and back, without the name that was searched for', () => {
    keepSearch('سارة');
    const filters = { ...NO_LOG_FILTERS, q: 'سارة', state: 'OPEN' as const, category: 'WORK_HOURS', employee, from: '2026-12-01', sort: 'NAME' as const, order: 'ASC' as const };
    const address = logSearch(filters);
    expect(decodeURIComponent(address)).not.toContain('سارة');
    expect(readLogFilters(address)).toEqual(filters);
    expect(foldedFilters(filters)).toBe(3);
    expect(logSearch(NO_LOG_FILTERS)).toBe('');
  });

  it('leaves out what it does not know and an end before its beginning', () => {
    expect(readLogFilters('?state=GONE&severity=X&employee=1&from=2026-12-09&to=2026-12-01&sort=Y')).toEqual({ ...NO_LOG_FILTERS, from: '2026-12-09' });
  });

  it('asks the server in the language of the reader, with western digits', () => {
    expect(logQuery({ ...NO_LOG_FILTERS, q: ' ١٢ ', sort: 'NAME' }, 'ar')).toEqual({ q: '12', sort: 'NAME_AR', order: 'DESC' });
    expect(logQuery({ ...NO_LOG_FILTERS, sort: 'NAME' }, 'en').sort).toBe('NAME_EN');
  });

  it('says why a violation stands where it stands', () => {
    expect(reasonOfState({ state: 'OPEN', status: 'PENDING_APPROVAL', exempted_at: null })).toBe('PENDING');
    expect(reasonOfState({ state: 'OPEN', status: 'APPROVED', exempted_at: null })).toBe('OBJECTION');
    expect(reasonOfState({ state: 'EXPIRED', status: 'APPROVED', exempted_at: null })).toBe('EXPIRED');
    expect(reasonOfState({ state: 'CLOSED', status: 'REJECTED', exempted_at: null })).toBe('REJECTED');
    expect(reasonOfState({ state: 'EXEMPTED', status: 'APPROVED', exempted_at: '2026-12-01T00:00:00Z' })).toBe('EXEMPTED');
    expect(reasonOfState({ state: 'EXEMPTED', status: 'APPROVED', exempted_at: null })).toBe('OBJECTION_ACCEPTED');
  });
});

describe('the violation log', () => {
  it('searches, filters and sorts at the server, and every filter can be taken back', async () => {
    const { client, people, asked } = mockApi();
    const { user } = renderScreen(<ViolationsPage />, { client, permissions: READER, locale: 'en' });
    await screen.findByRole('table', { name: 'Recorded violations' });
    expect(screen.getByText(/Violations recorded so far: 3/)).toBeInTheDocument();

    await user.type(screen.getByRole('searchbox', { name: 'Search' }), people.employees[1]!.employee_code);
    await waitFor(() => expect(rows()).toHaveLength(1));
    expect(asked.at(-1)!.get('q')).toBe(people.employees[1]!.employee_code);
    expect(window.location.search).toBe('?searched=1');
    await user.click(screen.getByRole('button', { name: 'Clear the filter' }));
    await waitFor(() => expect(rows()).toHaveLength(3));

    await user.click(screen.getByRole('button', { name: 'Filter' }));
    await user.selectOptions(screen.getByLabelText('Category'), 'WORK_HOURS');
    await user.selectOptions(screen.getByLabelText('Severity'), 'HIGH');
    expect(await screen.findByText('No violations match this filter')).toBeInTheDocument();
    expect(asked.at(-1)!.get('category')).toBe('WORK_HOURS');
    expect(asked.at(-1)!.get('severity')).toBe('HIGH');
    expect(screen.getByRole('button', { name: 'Filter (2)' })).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Clear the filter' }));
    await waitFor(() => expect(rows()).toHaveLength(3));

    // The category is a column of its own, not only a filter.
    expect(screen.getByRole('columnheader', { name: 'Category' })).toBeInTheDocument();
    expect(screen.getAllByRole('cell', { name: 'Working hours' }).length).toBeGreaterThan(0);
    await user.click(within(screen.getByRole('columnheader', { name: 'Employee' })).getByRole('button'));
    await waitFor(() => expect(asked.at(-1)!.get('sort')).toBe('NAME_EN'));
    expect(asked.at(-1)!.get('order')).toBe('ASC');
    await waitFor(() => expect(screen.getByRole('columnheader', { name: 'Employee' })).toHaveAttribute('aria-sort', 'ascending'));
  });

  it('offers recording only to who may record', async () => {
    const { client } = mockApi();
    const { unmount } = renderScreen(<ViolationsPage />, { client, permissions: READER, locale: 'en' });
    await screen.findByRole('table', { name: 'Recorded violations' });
    expect(screen.queryByRole('button', { name: 'Record a violation' })).toBeNull();
    expect(screen.queryByRole('link', { name: 'Objections' })).toBeNull();
    unmount();
    renderScreen(<ViolationsPage />, { client, permissions: HR, locale: 'en' });
    expect(await screen.findByRole('button', { name: 'Record a violation' })).toBeInTheDocument();
  });
});

describe('what the log says more (T-0327)', () => {
  it('has a tab for the expired ones, and the counts of the categories choose one', async () => {
    const { client, db, asked } = mockApi();
    db.violations[0]!.expires_on = addDays(db.today, -1);
    const { user } = renderScreen(<ViolationsPage />, { client, permissions: READER, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Expired (1)' }));
    await waitFor(() => expect(rows()).toHaveLength(1));
    expect(asked.at(-1)!.get('state')).toBe('EXPIRED');
    expect(within(rows()[0]!).getByText('Not counted for repetition')).toBeInTheDocument();
    expect(within(rows()[0]!).getByText(/^Counted until/)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: /^All/ }));
    const category = await screen.findByRole('button', { name: 'Working hours (3)' });
    await user.click(category);
    await waitFor(() => expect(asked.at(-1)!.get('category')).toBe('WORK_HOURS'));
    expect(category).toHaveAttribute('aria-pressed', 'true');
  });

  it('names a severity in the words of the company, and by its place in the list', async () => {
    const { client, db } = mockApi();
    db.severities.push({ code: 'GRAVE', name_ar: 'جسيمة', name_en: 'Grave', position: 40, active: false });
    db.log.get(db.violations[0]!.id)!.severity = 'GRAVE';
    const { user } = renderScreen(<ViolationsPage />, { client, permissions: READER, locale: 'en' });
    expect((await screen.findAllByText('Grave')).length).toBeGreaterThan(0);
    // Switched off, it can still be looked for.
    await user.click(screen.getByRole('button', { name: 'Filter' }));
    expect(within(screen.getByLabelText('Severity')).getByRole('option', { name: 'Grave' })).toBeInTheDocument();
  });
});

describe('one violation in the log', () => {
  it('stands at its place among the filtered ones, with the way to the next', async () => {
    const { client, db } = mockApi();
    window.history.replaceState(null, '', `/discipline/violations/${db.violations[2]!.id}?state=OPEN`);
    renderScreen(<ViolationPage id={db.violations[2]!.id} />, { client, permissions: READER, locale: 'en' });
    expect(await screen.findByText('1 of 2')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Previous violation' })).toBeDisabled();
    expect(screen.getByRole('link', { name: 'Next violation' })).toHaveAttribute('href', `/discipline/violations/${db.violations[1]!.id}?state=OPEN`);
    expect(screen.getByRole('link', { name: 'Back to violations' })).toHaveAttribute('href', '/discipline/violations?state=OPEN');
  });

  it('shows the files, and lets only who may record add one while it is open to that', async () => {
    const { client, db, files } = mockApi();
    const open = db.violations[1]!;
    seedFile(files, 'discipline_violation', open.id, { name: 'gate-log.pdf' });
    const { unmount } = renderScreen(<ViolationPage id={open.id} />, { client, permissions: READER, locale: 'en' });
    expect((await screen.findAllByText('gate-log.pdf')).length).toBeGreaterThan(0);
    expect(document.querySelector('input[type="file"]')).toBeNull();
    expect(screen.getByText(/The employee sees neither/)).toBeInTheDocument();
    unmount();
    renderScreen(<ViolationPage id={open.id} />, { client, permissions: HR, locale: 'en' });
    await screen.findAllByText('gate-log.pdf');
    expect(document.querySelector('input[type="file"]')).not.toBeNull();
  });
});
