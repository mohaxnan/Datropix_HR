import { CALENDAR_SEPARATOR } from '@datropix/date-utils';
import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { MOCK_LEGAL_ENTITIES, MOCK_ORG_UNITS, createPeopleDb, employeeId } from '@/mocks/peopleData';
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

const FIRST_ID = employeeId(0);
const WRITER = grantedPermissions([PERMISSION.employeeRead, PERMISSION.employeeWrite]);

function mockApi(options: { count?: number; extra?: RequestHandler[] } = {}) {
  const db = createPeopleDb({ count: options.count ?? 32 });
  // Extra handlers first: they override the defaults (MSW uses the first match).
  const client = createMockApiClient([...(options.extra ?? []), ...createPeopleHandlers(db)]);
  return { client, db };
}

function rows() {
  return within(screen.getByRole('table')).getAllByRole('row').slice(1);
}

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
    await screen.findByRole('table', { name: 'قائمة الموظفين' });
    expect(rows()).toHaveLength(25);
    const first = rows()[0]!;
    expect(within(first).getByRole('link', { name: 'أحمد المثالي' })).toHaveAttribute('href', `/people/employees/${FIRST_ID}`);
    expect(within(first).getByText((text) => text.includes(CALENDAR_SEPARATOR))).toBeInTheDocument();
    expect(within(first).getByText('على رأس العمل')).toBeInTheDocument();
    expect(within(first).getByText('الموارد البشرية')).toBeInTheDocument();
    expect(await within(first).findByText('شركة المثال للتجارة')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'التالي' }));
    expect(await screen.findByText('الصفحة 2')).toBeInTheDocument();
    await waitFor(() => expect(rows()).toHaveLength(7));
    await user.click(screen.getByRole('button', { name: 'السابق' }));
    await waitFor(() => expect(rows()).toHaveLength(25));
  }, 20_000);

  it('searches by name or number and filters by status, then clears', async () => {
    const { client } = mockApi();
    const { user } = renderScreen(<EmployeesPage />, { client, locale: 'en' });
    await screen.findByRole('table');
    await user.type(screen.getByRole('searchbox', { name: 'Search' }), 'E1002');
    await user.click(screen.getByRole('button', { name: 'Search' }));
    await waitFor(() => expect(rows()).toHaveLength(1));
    expect(screen.getByRole('link', { name: 'Sara Alnamuthaji' })).toBeInTheDocument();
    expect(window.location.search).toBe('?q=E1002');

    await user.click(screen.getByRole('button', { name: 'Clear filters' }));
    await user.selectOptions(screen.getByLabelText('Situation'), 'TERMINATED');
    await waitFor(() => {
      expect(rows().length).toBe(5);
      for (const row of rows()) expect(within(row).getByText('Service ended')).toBeInTheDocument();
    });
  });

  it('filters by department (with sub-units) and legal entity; says when nothing matches', async () => {
    const { client } = mockApi();
    const { user } = renderScreen(<EmployeesPage />, { client, locale: 'en' });
    await screen.findByRole('table');
    await waitFor(() => expect(screen.getAllByRole('option', { name: 'Jeddah Branch' }).length).toBe(1));
    await user.selectOptions(screen.getByLabelText('Department'), MOCK_ORG_UNITS[5]!.id);
    await user.selectOptions(screen.getByLabelText('Legal entity'), MOCK_LEGAL_ENTITIES[1]!.id);
    await waitFor(() => {
      expect(rows().length).toBeGreaterThan(0);
      for (const row of rows()) {
        expect(within(row).getByText('Jeddah Branch')).toBeInTheDocument();
        expect(within(row).getByText('Sample Services Est.')).toBeInTheDocument();
      }
    });
    await user.type(screen.getByRole('searchbox', { name: 'Search' }), 'nobody');
    await user.click(screen.getByRole('button', { name: 'Search' }));
    expect(await screen.findByRole('heading', { name: 'No matching employees' })).toBeInTheDocument();
  }, 20_000);

  it('opens with the org chart filter from the URL (unit and every unit below it)', async () => {
    window.history.replaceState(null, '', `/people/employees?org_unit_id=${MOCK_ORG_UNITS[3]!.id}`);
    const { client } = mockApi();
    renderScreen(<EmployeesPage />, { client, locale: 'en' });
    await screen.findByRole('table');
    // Synthetic data: 18 of 32 employees sit in Operations, Riyadh Branch or Jeddah Branch.
    expect(rows()).toHaveLength(18);
    expect(screen.queryByText('Human Resources', { selector: 'td' })).not.toBeInTheDocument();
  });

  it('shows the empty state with the add action, or the denied state on 403', async () => {
    const empty = mockApi({ count: 0 });
    const view = renderScreen(<EmployeesPage />, { client: empty.client, locale: 'en', permissions: WRITER });
    expect(await screen.findByRole('heading', { name: 'No employees yet' })).toBeInTheDocument();
    expect(screen.getAllByRole('link', { name: 'Add employee' })[0]).toHaveAttribute('href', '/people/employees/new');
    view.unmount();

    const denied = http.get('*/v1/people/employees', () =>
      HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: null, details: [] } }, { status: 403 }),
    );
    const { client } = mockApi({ extra: [denied] });
    renderScreen(<EmployeesPage />, { client, locale: 'en', permissions: grantedPermissions([]) });
    expect((await screen.findAllByText(/permission|access/i)).length).toBeGreaterThan(0);
    expect(screen.queryByRole('table')).not.toBeInTheDocument();
    expect(screen.queryByRole('link', { name: 'Add employee' })).not.toBeInTheDocument();
  });
});

describe('Employee profile', () => {
  it('shows personal details with masked ID and IBAN, Hijri birth date', async () => {
    const { client } = mockApi();
    window.history.replaceState(null, '', '/?tab=personal');
    renderScreen(<EmployeeProfilePage id={FIRST_ID} />, { client });
    expect(await screen.findByRole('heading', { level: 1, name: 'أحمد المثالي' })).toBeInTheDocument();
    expect(screen.getByText('••••••0000')).toBeInTheDocument();
    expect(screen.getByText('••••••7519')).toBeInTheDocument();
    expect(screen.queryByText('1100000000')).not.toBeInTheDocument();
    expect(screen.getByText(/السعودية/)).toBeInTheDocument();
  });

  it('documents tab shows expiry badges; other tabs load on their own', async () => {
    const { client } = mockApi();
    const { user } = renderScreen(<EmployeeProfilePage id={employeeId(1)} />, { client, locale: 'en' });
    await user.click(await screen.findByRole('tab', { name: 'Documents' }));
    const table = await screen.findByRole('table', { name: 'Identity documents' });
    // Employee 2's national ID expires in 12 days (synthetic data).
    expect(within(table).getByText('Expires in 12 days')).toBeInTheDocument();

    await user.click(screen.getByRole('tab', { name: 'Contract' }));
    expect(await screen.findByText('Indefinite')).toBeInTheDocument();
    expect(screen.getByText(/10,600\.00/)).toBeInTheDocument();

    await user.click(screen.getByRole('tab', { name: 'History' }));
    expect(await screen.findByText('Hired')).toBeInTheDocument();

    await user.click(screen.getByRole('tab', { name: 'Job and work location' }));
    expect(await screen.findByRole('link', { name: 'Ahmad Almithali' })).toHaveAttribute('href', `/people/employees/${FIRST_ID}`);
    expect(await screen.findByText('Finance')).toBeInTheDocument();
  }, 20_000);

  it('ends employment through the deactivate dialog', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<EmployeeProfilePage id={FIRST_ID} />, { client, locale: 'en', permissions: WRITER });
    await user.click(await screen.findByRole('button', { name: 'End employment' }));
    const dialog = await screen.findByRole('dialog');
    const date = within(dialog).getByLabelText(/Last working day/);
    await user.clear(date);
    await user.type(date, '2026-12-31');
    await user.click(within(dialog).getByRole('button', { name: 'End employment' }));
    expect(await screen.findByText('Employment ended.')).toBeInTheDocument();
    expect(db.employees[0]).toMatchObject({ status: 'INACTIVE', end_date: '2026-12-31' });
    expect(screen.queryByRole('button', { name: 'End employment' })).not.toBeInTheDocument();
  }, 20_000);

  it('the dialog that closes the file says that it opens no case, and leads to the case form who may open one (T-0290 W6)', async () => {
    for (const [codes, links] of [[[PERMISSION.employeeRead, PERMISSION.employeeWrite, PERMISSION.eosExitManage], 1], [[PERMISSION.employeeRead, PERMISSION.employeeWrite], 0]] as const) {
      const { client } = mockApi();
      const { user, unmount } = renderScreen(<EmployeeProfilePage id={FIRST_ID} />, { client, locale: 'en', permissions: grantedPermissions(codes) });
      await user.click(await screen.findByRole('button', { name: 'End employment' }));
      const dialog = within(await screen.findByRole('dialog'));
      expect(dialog.getByText(/It opens no exit case and no settlement/)).toBeInTheDocument();
      const found = dialog.queryAllByRole('link', { name: 'Open an exit case instead' });
      expect(found.map((link) => link.getAttribute('href'))).toEqual(links ? [`/eos/exits/new?employee=${FIRST_ID}`] : []);
      unmount();
    }
  }, 20_000);

  it('says so when the employee does not exist', async () => {
    const { client } = mockApi();
    renderScreen(<EmployeeProfilePage id="missing" />, { client, locale: 'en' });
    expect(await screen.findByRole('heading', { name: 'Employee not found' })).toBeInTheDocument();
  });
});

describe('Employee form', () => {
  it('blocks a national ID that starts with 2 and an invalid IBAN, then creates the employee', async () => {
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
    await user.selectOptions(screen.getByLabelText(/Legal entity/), MOCK_LEGAL_ENTITIES[0]!.id);
    await user.click(screen.getByRole('button', { name: 'Save' }));

    expect(await screen.findByText('A national ID number starts with 1.')).toBeInTheDocument();
    expect(screen.getByText('A Saudi IBAN starts with SA followed by 22 digits.')).toBeInTheDocument();
    expect(screen.getByLabelText(/ID \/ iqama number/)).toHaveAttribute('aria-invalid', 'true');

    await user.clear(screen.getByLabelText(/ID \/ iqama number/));
    await user.type(screen.getByLabelText(/ID \/ iqama number/), '1000000009');
    await user.clear(screen.getByLabelText(/^IBAN/));
    await user.type(screen.getByLabelText(/^IBAN/), syntheticIban());
    // The company's required field (T-0238 D3) is asked on adding too.
    await user.type(screen.getByLabelText(/Years of experience/), '3');
    await user.click(screen.getByRole('button', { name: 'Save' }));

    await waitFor(() => expect(window.location.pathname).toMatch(/^\/people\/employees\/0c/));
    expect(db.employees.find((e) => e.employee_code === 'E9001')).toMatchObject({
      full_name_en: 'Salem Altajribi',
      national_id: '1000000009',
      iqama_number: null,
      iban: syntheticIban(),
      nationality: 'SAU',
    });
  }, 30_000);

  it('prefills an edit and shows the server duplicate error under the field', async () => {
    const { client } = mockApi();
    const { user } = renderScreen(<EmployeeFormPage id={FIRST_ID} />, { client, locale: 'en' });
    const code = await screen.findByLabelText(/Employee number/);
    expect(code).toHaveValue('E1001');
    expect(screen.getByLabelText(/ID \/ iqama number/)).toHaveValue('1100000000');
    await user.clear(code);
    await user.type(code, 'E1002');
    await user.click(screen.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Another employee already uses this value.')).toBeInTheDocument();
    expect(code).toHaveAttribute('aria-invalid', 'true');
  }, 15_000);
});

describe('Org chart, positions, expiring documents', () => {
  it('builds the department tree and links each unit to its employees', async () => {
    expect(buildOrgTree(MOCK_ORG_UNITS).map((n) => n.unit.name_en)).toEqual(['Head Office']);
    const { client } = mockApi();
    const { user } = renderScreen(<OrgChartPage />, { client, locale: 'en' });
    // The same unit names appear in the list of units without a head above the tree.
    const tree = within(await screen.findByRole('list', { name: 'Department tree' }));
    expect(tree.getByText('Riyadh Branch')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Show employees of Riyadh Branch' })).toHaveAttribute(
      'href',
      `/people/employees?org_unit_id=${MOCK_ORG_UNITS[4]!.id}`,
    );
    const operations = screen.getByRole('button', { name: 'Operations' });
    expect(operations).toHaveAttribute('aria-expanded', 'true');
    await user.click(operations);
    expect(tree.queryByText('Riyadh Branch')).not.toBeInTheDocument();
  });

  it('lists positions with SSCO codes', async () => {
    const { client } = mockApi();
    renderScreen(<PositionsPage />, { client });
    expect(await screen.findByText('محاسب')).toBeInTheDocument();
    expect(screen.getByText('241101')).toBeInTheDocument();
  });

  it('lists documents expiring within 60 days, soonest first, with badges and "show more"', async () => {
    const { client } = mockApi({ count: 80 });
    const { user } = renderScreen(<ExpiringDocumentsPage />, { client, locale: 'en' });
    await screen.findByRole('table', { name: 'Documents expiring soon' });
    expect(rows()).toHaveLength(25);
    expect(within(rows()[0]!).getByText('Expired 5 days ago')).toBeInTheDocument();
    expect(screen.queryByText('Valid')).not.toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Show more' }));
    await waitFor(() => expect(rows().length).toBeGreaterThan(25));
  }, 20_000);
});
