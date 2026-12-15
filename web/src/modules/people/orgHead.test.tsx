import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it } from 'vitest';
import { departmentHeadFor, headOf, unitsWithoutHead } from '@/mocks/departmentHeads';
import { MOCK_ME } from '@/mocks/approvalsHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { MOCK_ORG_UNITS, createPeopleDb, employeeId } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { renderScreen } from '@/test/fakeApi';
import { OrgChartPage } from './OrgChartPage';
import { chooseHead, orgHeadServerErrors, toOrgHeadInput, validateOrgHead } from './orgForms';

const TODAY = '2026-12-15';
const [HEAD_OFFICE, HR, FINANCE, OPERATIONS, RIYADH, JEDDAH] = MOCK_ORG_UNITS.map((unit) => unit.id) as [string, string, string, string, string, string];

function mockApi(extra: RequestHandler[] = []) {
  const db = createPeopleDb({ count: 12 });
  const client = createMockApiClient([...extra, ...createPeopleHandlers(db)]);
  return { client, db };
}

beforeEach(() => {
  window.history.replaceState(null, '', '/');
});

describe('head rules of the mock (same as the server)', () => {
  it('says why a unit has no head and which unit above covers it', () => {
    const db = createPeopleDb({ count: 12 });
    expect(unitsWithoutHead(db).map((unit) => [unit.name_en, unit.issue, unit.covered_by_org_unit_id])).toEqual([
      ['Finance', 'NO_HEAD', HEAD_OFFICE],
      ['Jeddah Branch', 'NO_USER', OPERATIONS],
      ['Riyadh Branch', 'INACTIVE', OPERATIONS],
    ]);
    db.heads.clear();
    expect(unitsWithoutHead(db).every((unit) => unit.covered_by_org_unit_id === null)).toBe(true);
  });

  it('passes the requester on the way up and ends a loop', () => {
    const db = createPeopleDb({ count: 12 });
    // Employee 0 (the signed-in user) heads HR himself: his own request goes to the unit above.
    expect(departmentHeadFor(db, MOCK_ME, MOCK_ME)?.employee.id).toBe(employeeId(1));
    // A colleague in HR gets him.
    db.employees[5]!.org_unit_id = HR;
    expect(departmentHeadFor(db, employeeId(5), 'someone-else')?.membershipId).toBe(MOCK_ME);
    db.heads.clear();
    db.orgUnits.find((unit) => unit.id === HEAD_OFFICE)!.parent_id = HR;
    expect(departmentHeadFor(db, employeeId(5), 'someone-else')).toBeNull();
  });
});

describe('head form rules', () => {
  it('starts a new head today, keeps the recorded date of the same one, and clears with null', () => {
    const db = createPeopleDb({ count: 12 });
    const unit = { ...MOCK_ORG_UNITS[3]!, head: headOf(db, OPERATIONS) };
    expect(chooseHead(unit, employeeId(4), TODAY)).toEqual({ employee_id: employeeId(4), since: TODAY });
    expect(chooseHead(unit, employeeId(2), TODAY).since).toBe(unit.head!.since);
    expect(toOrgHeadInput(chooseHead(unit, '', TODAY))).toEqual({ employee_id: null });
    expect(validateOrgHead({ employee_id: 'x', since: '' }, TODAY).since).toBe('people:form.error.required');
    expect(validateOrgHead({ employee_id: 'x', since: '2026-12-16' }, TODAY).since).toBe('people:orgForm.error.head_since_future');
  });

  it('maps every server code to its own field', () => {
    const key = (field: 'employee_id' | 'since', code: string) => orgHeadServerErrors([{ field, code }])[field];
    const keys = [
      key('employee_id', 'NOT_FOUND'),
      key('employee_id', 'INACTIVE'),
      key('since', 'IN_THE_FUTURE'),
      key('since', 'BEFORE_HIRE_DATE'),
      key('since', 'NOT_ALLOWED'),
    ];
    expect(new Set(keys).size).toBe(5);
    expect(keys).not.toContain('people:form.error.invalid');
  });
});

describe('org chart with heads', () => {
  it('shows the head on the chart and lists the units without one, with the reason and the covering unit', async () => {
    const { client } = mockApi();
    renderScreen(<OrgChartPage />, { client });
    const tree = within(await screen.findByRole('list', { name: 'شجرة الإدارات' }));
    expect(tree.getByText('سارة النموذجي')).toBeInTheDocument();
    expect(tree.getByText('بلا رئيس')).toBeInTheDocument();
    const list = await screen.findByRole('region', { name: 'أقسام بلا رئيس يمكنه الاعتماد: 3' });
    const rows = within(list).getAllByRole('listitem');
    expect(rows[0]).toHaveTextContent('المالية');
    expect(rows[0]).toHaveTextContent('بلا رئيس');
    expect(rows[0]).toHaveTextContent('يغطيه رئيس الإدارة العامة');
    expect(rows[1]).toHaveTextContent('الرئيس بلا حساب دخول');
    expect(rows[2]).toHaveTextContent('الرئيس لم يعد على رأس العمل');
  });

  it('sets a head from the list with the keyboard, then the unit leaves the list and the confirmation has the focus', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<OrgChartPage />, { client, locale: 'en' });
    const button = await screen.findByRole('button', { name: 'Set the head of Finance' });
    button.focus();
    await user.keyboard('{Enter}');
    const dialog = within(await screen.findByRole('dialog', { name: 'Edit Finance' }));
    const select = dialog.getByLabelText('Department head');
    await waitFor(() => expect(within(select).getAllByRole('option').length).toBeGreaterThan(5));
    expect(dialog.queryByLabelText(/^Head since/)).not.toBeInTheDocument();
    await user.selectOptions(select, employeeId(6));
    const since = dialog.getByLabelText(/^Head since/);
    expect(since).not.toHaveValue('');
    await user.clear(since);
    await user.type(since, '2024-03-01');
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Department saved.')).toBeInTheDocument();
    expect(db.heads.get(FINANCE)).toEqual({ employee_id: employeeId(6), since: '2024-03-01' });
    expect(await screen.findByRole('region', { name: 'Departments without a head who can approve: 2' })).toBeInTheDocument();
    await waitFor(() => expect(screen.getByText('Department saved.').closest('[role="status"]')).toHaveFocus());
  });

  it('warns about a head without an account in the dialog, and clears a head', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<OrgChartPage />, { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Edit Jeddah Branch' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'Edit Jeddah Branch' }));
    expect(dialog.getByText(/has no sign-in account/)).toBeInTheDocument();
    await user.selectOptions(dialog.getByLabelText('Department head'), 'No head');
    expect(dialog.queryByLabelText(/^Head since/)).not.toBeInTheDocument();
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(db.heads.has(JEDDAH)).toBe(false));
    await waitFor(() => expect(screen.getByRole('button', { name: 'Edit Jeddah Branch' })).toHaveFocus());
  });

  it('keeps an inactive head visible, and shows the server codes next to their fields', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<OrgChartPage />, { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Edit Riyadh Branch' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'Edit Riyadh Branch' }));
    const select = dialog.getByLabelText('Department head');
    expect(select).toHaveValue(employeeId(5));
    // Another date for the one who left: refused on the employee.
    const since = dialog.getByLabelText(/^Head since/);
    await user.clear(since);
    await user.type(since, '2021-01-01');
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(await dialog.findByText('This employee is not active. Choose another one.')).toBeInTheDocument();
    expect(select).toHaveAttribute('aria-invalid', 'true');
    await waitFor(() => expect(select).toHaveFocus());

    // A date before he was hired: refused on the date.
    await user.selectOptions(select, employeeId(8));
    const start = dialog.getByLabelText(/^Head since/);
    await user.clear(start);
    await user.type(start, '2019-01-01');
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(await dialog.findByText('The date is before this employee was hired.')).toBeInTheDocument();
    expect(start).toHaveAttribute('aria-invalid', 'true');
    expect(db.heads.get(RIYADH)!.employee_id).toBe(employeeId(5));
  });

  it('says so when a new unit is saved but its head is refused, and does not create it twice', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<OrgChartPage />, { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Add department' }));
    const dialog = within(await screen.findByRole('dialog', { name: 'Add department' }));
    await user.type(dialog.getByLabelText(/Name \(Arabic\)/), 'المستودع');
    await user.type(dialog.getByLabelText(/Name \(English\)/), 'Warehouse');
    const select = dialog.getByLabelText('Department head');
    await waitFor(() => expect(within(select).getAllByRole('option').length).toBeGreaterThan(5));
    await user.selectOptions(select, employeeId(4));
    // He leaves while the dialog is open.
    db.employees[4]!.status = 'INACTIVE';
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(await dialog.findByText('The department is saved, but its head is not saved yet.')).toBeInTheDocument();
    await user.selectOptions(select, employeeId(6));
    await user.click(dialog.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Department added.')).toBeInTheDocument();
    const created = db.orgUnits.filter((unit) => unit.name_en === 'Warehouse');
    expect(created).toHaveLength(1);
    expect(db.heads.get(created[0]!.id)?.employee_id).toBe(employeeId(6));
  });

  it('still shows the chart when the list fails, and offers no buttons to a reader', async () => {
    const { client } = mockApi([http.get('*/v1/people/org-units/without-head', () => HttpResponse.error())]);
    renderScreen(<OrgChartPage />, { client, locale: 'en', permissions: grantedPermissions([PERMISSION.employeeRead]) });
    expect(await screen.findByText(/departments without a head could not be shown/)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument();
    expect(screen.getByRole('list', { name: 'Department tree' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^Edit/ })).not.toBeInTheDocument();
  });
});
