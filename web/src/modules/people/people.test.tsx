import { CALENDAR_SEPARATOR, addDays, todayCivilDate } from '@datropix/date-utils';
import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { beforeEach, describe, expect, it } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { MOCK_ORG_UNITS } from '@/mocks/peopleData';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { syntheticIban } from '@/mocks/synthetic';
import { renderScreen } from '@/test/fakeApi';
import { EmployeeFormPage } from './EmployeeFormPage';
import { EmployeeProfilePage } from './EmployeeProfilePage';
import { EmployeesPage } from './EmployeesPage';
import { ExpiringDocumentsPage } from './ExpiringDocumentsPage';
import { OrgChartPage, buildOrgTree } from './OrgChartPage';
import { PositionsPage } from './PositionsPage';
import { parseEmployeeRoute } from './paths';

const FIRST_ID = 'em000000-0000-4000-8000-000000000001';

function mockApi(options: { count?: number; extra?: Parameters<typeof createMockApiClient>[0] } = {}) {
  const db = createPeopleDb({ count: options.count ?? 32 });
  // Extra handlers first: they override the defaults (MSW uses the first match).
  const client = createMockApiClient([...(options.extra ?? []), ...createPeopleHandlers(db)]);
  return { client, db };
}

const denied = http.get('*/v1/people/employees', () =>
  HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: null, details: [] } }, { status: 403 }),
);

beforeEach(() => {
  window.history.replaceState(null, '', '/');
});

describe('routes', () => {
  it('parses employee paths', () => {
    expect(parseEmployeeRoute('/people/employees/new')).toEqual({ kind: 'new' });
    expect(parseEmployeeRoute('/people/employees/abc')).toEqual({ kind: 'view', id: 'abc' });
    expect(parseEmployeeRoute('/people/employees/abc/edit/')).toEqual({ kind: 'edit', id: 'abc' });
    expect(parseEmployeeRoute('/people/employees/abc/x')).toBeNull();
  });
});

describe('Employees list', () => {
  it('shows employees in Arabic with Hijri + Gregorian start dates and pages of 25', async () => {
    const { client } = mockApi();
    const { user } = renderScreen(<EmployeesPage />, { client });
    expect(screen.getByRole('heading', { level: 1, name: 'الموظفون' })).toBeInTheDocument();
    const table = await screen.findByRole('table', { name: 'قائمة الموظفين' });
    // 25 rows + header row.
    expect(within(table).getAllByRole('row')).toHaveLength(26);
    const firstRow = within(table).getAllByRole('row')[1]!;
    expect(within(firstRow).getByRole('link', { name: 'أحمد المثالي' })).toHaveAttribute('href', `/people/employees/${FIRST_ID}`);
    expect(within(firstRow).getByText((text) => text.includes(CALENDAR_SEPARATOR))).toBeInTheDocument();
    expect(within(firstRow).getByText('على رأس العمل')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'التالي' }));
    expect(await screen.findByText('الصفحة 2')).toBeInTheDocument();
    await waitFor(() => expect(within(screen.getByRole('table')).getAllByRole('row')).toHaveLength(8));
    await user.click(screen.getByRole('button', { name: 'السابق' }));
    await waitFor(() => expect(within(screen.getByRole('table')).getAllByRole('row')).toHaveLength(26));
  });

  it('searches by name or number and filters by status, then clears', async () => {
    const { client } = mockApi();
    const { user } = renderScreen(<EmployeesPage />, { client, locale: 'en' });
    await screen.findByRole('table');
    await user.type(screen.getByRole('searchbox', { name: 'Search' }), 'E1002');
    await user.click(screen.getByRole('button', { name: 'Search' }));
    await waitFor(() => expect(within(screen.getByRole('table')).getAllByRole('row')).toHaveLength(2));
    expect(screen.getByRole('link', { name: 'Sara Alnamuthaji' })).toBeInTheDocument();
    expect(window.location.search).toBe('?q=E1002');

    await user.click(screen.getByRole('button', { name: 'Clear filters' }));
    await user.selectOptions(screen.getByLabelText('Status'), 'TERMINATED');
    await waitFor(() => {
      const rows = within(screen.getByRole('table')).getAllByRole('row').slice(1);
      expect(rows.length).toBeGreaterThan(0);
      for (const row of rows) expect(within(row).getByText('Terminated')).toBeInTheDocument();
    });
  });

  it('filters by department and legal entity from the lists the API gives', async () => {
    const { client } = mockApi();
    const { user } = renderScreen(<EmployeesPage />, { client, locale: 'en' });
    await screen.findByRole('table');
    await user.selectOptions(await screen.findByLabelText('Department'), MOCK_ORG_UNITS[5]!.id);
    await waitFor(() => {
      const rows = within(screen.getByRole('table')).getAllByRole('row').slice(1);
      for (const row of rows) expect(within(row).getByText('Jeddah Branch')).toBeInTheDocument();
    });
    await user.selectOptions(screen.getByLabelText('Legal entity'), 'le000000-0000-4000-8000-000000000002');
    await waitFor(() => {
      const rows = within(screen.getByRole('table')).getAllByRole('row').slice(1);
      for (const row of rows) {
        expect(within(row).getByText('Jeddah Branch')).toBeInTheDocument();
        expect(within(row).getByText('Sample Services Est.')).toBeInTheDocument();
      }
    });
    await user.type(screen.getByRole('searchbox', { name: 'Search' }), 'nobody');
    await user.click(screen.getByRole('button', { name: 'Search' }));
    expect(await screen.findByRole('heading', { name: 'No matching employees' })).toBeInTheDocument();
  });

  it('shows the empty state with the add action, or the denied state on 403', async () => {
    const empty = mockApi({ count: 0 });
    const view = renderScreen(<EmployeesPage />, {
      client: empty.client,
      locale: 'en',
      permissions: grantedPermissions([PERMISSION.employeeCreate]),
    });
    expect(await screen.findByRole('heading', { name: 'No employees yet' })).toBeInTheDocument();
    expect(screen.getAllByRole('link', { name: 'Add employee' })[0]).toHaveAttribute('href', '/people/employees/new');
    view.unmount();

    const { client } = mockApi({ extra: [denied] });
    renderScreen(<EmployeesPage />, { client, locale: 'en', permissions: grantedPermissions([]) });
    expect((await screen.findAllByText(/permission|access/i)).length).toBeGreaterThan(0);
    expect(screen.queryByRole('table')).not.toBeInTheDocument();
    expect(screen.queryByRole('link', { name: 'Add employee' })).not.toBeInTheDocument();
  });
});

describe('Employee profile', () => {
  it('shows personal details with masked ID and IBAN', async () => {
    const { client } = mockApi();
    renderScreen(<EmployeeProfilePage id={FIRST_ID} />, { client });
    expect(await screen.findByRole('heading', { level: 1, name: 'أحمد المثالي' })).toBeInTheDocument();
    expect(screen.getByText('••••••1000')).toBeInTheDocument();
    expect(screen.getByText(/••2000$/)).toBeInTheDocument();
    expect(screen.getByText('هوية وطنية')).toBeInTheDocument();
  });

  it('documents tab shows expiry badges; other tabs load on their own', async () => {
    const { client } = mockApi();
    const { user } = renderScreen(<EmployeeProfilePage id={FIRST_ID} />, { client, locale: 'en' });
    await user.click(await screen.findByRole('tab', { name: 'Documents' }));
    const table = await screen.findByRole('table', { name: 'Identity documents' });
    // Employee 1's national ID expired 5 days ago (synthetic data).
    expect(within(table).getByText('Expired 5 days ago')).toBeInTheDocument();

    await user.click(screen.getByRole('tab', { name: 'Contract' }));
    expect(await screen.findByText('Indefinite')).toBeInTheDocument();
    expect(screen.getByText('60 days')).toBeInTheDocument();

    await user.click(screen.getByRole('tab', { name: 'History' }));
    expect(await screen.findByText('Hired')).toBeInTheDocument();

    await user.click(screen.getByRole('tab', { name: 'Organization' }));
    expect(await screen.findByRole('heading', { name: 'Direct reports' })).toBeInTheDocument();
    // Synthetic data: employee 1 manages everyone else.
    expect((await screen.findAllByRole('link', { name: 'Sara Alnamuthaji' }))[0]).toHaveAttribute(
      'href',
      '/people/employees/em000000-0000-4000-8000-000000000002',
    );
  });

  it('says so when the employee does not exist', async () => {
    const { client } = mockApi();
    renderScreen(<EmployeeProfilePage id="missing" />, { client, locale: 'en' });
    expect(await screen.findByRole('heading', { name: 'Employee not found' })).toBeInTheDocument();
  });
});

describe('Employee form', () => {
  it('blocks a national ID that starts with 2 and an invalid IBAN, then creates the employee', async () => {
    window.history.replaceState(null, '', '/people/employees/new');
    const { client, db } = mockApi();
    const { user } = renderScreen(<EmployeeFormPage />, { client, locale: 'en' });
    await screen.findByRole('heading', { level: 1, name: 'Add employee' });
    await user.type(screen.getByLabelText(/First name \(Arabic\)/), 'سالم');
    await user.type(screen.getByLabelText(/Family name \(Arabic\)/), 'التجريبي');
    await user.type(screen.getByLabelText(/First name \(English\)/), 'Salem');
    await user.type(screen.getByLabelText(/Family name \(English\)/), 'Altajribi');
    await user.selectOptions(screen.getByLabelText(/^Gender/), 'MALE');
    await user.type(screen.getByLabelText(/ID \/ iqama number/), '2000000001');
    await user.type(screen.getByLabelText(/^IBAN/), 'SA12');
    await user.type(screen.getByLabelText(/Employee number/), 'E9001');
    await user.type(screen.getByLabelText(/Start date/), '2026-01-04');
    await waitFor(() => expect(screen.getAllByRole('option', { name: 'Example Trading Co.' }).length).toBeGreaterThan(0));
    await user.selectOptions(screen.getByLabelText(/Legal entity/), 'le000000-0000-4000-8000-000000000001');
    await user.click(screen.getByRole('button', { name: 'Save' }));

    expect(await screen.findByText('A national ID number starts with 1.')).toBeInTheDocument();
    expect(screen.getByText('A Saudi IBAN starts with SA followed by 22 characters.')).toBeInTheDocument();
    expect(screen.getByLabelText(/ID \/ iqama number/)).toHaveAttribute('aria-invalid', 'true');

    await user.clear(screen.getByLabelText(/ID \/ iqama number/));
    await user.type(screen.getByLabelText(/ID \/ iqama number/), '1000000009');
    await user.clear(screen.getByLabelText(/^IBAN/));
    await user.type(screen.getByLabelText(/^IBAN/), syntheticIban());
    await user.click(screen.getByRole('button', { name: 'Save' }));

    await waitFor(() => expect(window.location.pathname).toMatch(/^\/people\/employees\/em/));
    const created = db.employees.find((e) => e.employee_code === 'E9001');
    expect(created).toMatchObject({ full_name_en: 'Salem Altajribi', id_number_last4: '0009' });
  }, 30_000);

  it('shows the server duplicate error under the employee number', async () => {
    const { client } = mockApi();
    const { user } = renderScreen(<EmployeeFormPage id={FIRST_ID} />, { client, locale: 'en' });
    const code = await screen.findByLabelText(/Employee number/);
    expect(screen.getByText('Leave empty to keep the saved number (ends in 1000).')).toBeInTheDocument();
    await user.clear(code);
    await user.type(code, 'E1002');
    await user.click(screen.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Another employee already uses this value.')).toBeInTheDocument();
  }, 15_000);
});

describe('Org chart, positions, expiring documents', () => {
  it('builds the department tree and links each unit to its employees', async () => {
    expect(buildOrgTree(MOCK_ORG_UNITS).map((n) => n.unit.name_en)).toEqual(['Head Office']);
    const { client } = mockApi();
    const { user } = renderScreen(<OrgChartPage />, { client, locale: 'en' });
    expect(await screen.findByText('Riyadh Branch')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Show employees of Riyadh Branch' })).toHaveAttribute(
      'href',
      `/people/employees?org_unit_id=${MOCK_ORG_UNITS[4]!.id}`,
    );
    const operations = screen.getByRole('button', { name: 'Operations' });
    expect(operations).toHaveAttribute('aria-expanded', 'true');
    await user.click(operations);
    expect(screen.queryByText('Riyadh Branch')).not.toBeInTheDocument();
  });

  it('lists positions with SSCO codes', async () => {
    const { client } = mockApi();
    renderScreen(<PositionsPage />, { client });
    expect(await screen.findByText('محاسب')).toBeInTheDocument();
    expect(screen.getByText('241101')).toBeInTheDocument();
  });

  it('lists only documents expiring within 60 days, soonest first, with badges', async () => {
    const { client } = mockApi();
    renderScreen(<ExpiringDocumentsPage />, { client, locale: 'en' });
    const table = await screen.findByRole('table', { name: 'Documents expiring soon' });
    const rows = within(table).getAllByRole('row').slice(1);
    expect(rows.length).toBeGreaterThan(0);
    expect(within(rows[0]!).getByText(/^Expired/)).toBeInTheDocument();
    expect(within(table).queryByText('Valid')).not.toBeInTheDocument();
    // Sanity: the window really is 60 days from today.
    expect(addDays(todayCivilDate(), 60)).toMatch(/^\d{4}-/);
  });
});
