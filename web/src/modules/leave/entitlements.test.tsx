import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { type EntitlementDb, createEntitlementDb, createEntitlementHandlers } from '@/mocks/leaveEntitlementHandlers';
import { createLeaveDb, createLeaveHandlers } from '@/mocks/leaveHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { EmployeeEntitlementPanel, type EntitlementEmployee } from './EmployeeEntitlementPanel';
import { LeaveAdminPage } from './LeaveAdminPage';

vi.setConfig({ testTimeout: 30_000 });

const RECENT = '2025-02-01';

function mockApi({ empty = false }: { empty?: boolean } = {}) {
  const people = createPeopleDb({ count: 5 });
  // Two employees with under five years of service: the law gives them 21 days.
  people.employees[3]!.hire_date = RECENT;
  people.employees[4]!.hire_date = RECENT;
  const db: EntitlementDb = createEntitlementDb({ employees: people.employees, empty });
  const leave = createLeaveDb({ employees: people.employees, withRequests: false });
  const client = createMockApiClient([...createPeopleHandlers(people), ...createLeaveHandlers(leave), ...createEntitlementHandlers(db)]);
  return { client, db, employees: people.employees };
}

function fileOf(api: ReturnType<typeof mockApi>, index: number, extra: Partial<EntitlementEmployee> = {}): EntitlementEmployee {
  const person = api.employees[index]!;
  return { id: person.id, name: person.full_name_en, hireDate: person.hire_date, endDate: null, active: true, self: false, ...extra };
}

beforeEach(() => {
  window.history.replaceState(null, '', '/admin/leave?tab=entitlements');
});

describe('Company entitlements (T-0252 S1)', () => {
  it('lists the entitlements with the default and the increase, and adds one; below the law is refused as it is typed', async () => {
    const api = mockApi();
    const { user } = renderScreen(<LeaveAdminPage />, { client: api.client, locale: 'en' });
    const table = await screen.findByRole('table', { name: 'Annual leave entitlements' });
    const statutory = within(table).getByRole('row', { name: /Statutory/ });
    expect(statutory).toHaveTextContent('Default');
    expect(statutory).toHaveTextContent('30 days after 5 years, for every holder');
    expect(within(table).getByRole('row', { name: /Flat 21/ })).toHaveTextContent('No increase');

    await user.click(screen.getByRole('button', { name: 'Add an entitlement' }));
    const dialog = await screen.findByRole('dialog', { name: 'New entitlement' });
    await user.type(within(dialog).getByLabelText(/^Arabic name/), 'استحقاق المبيعات');
    await user.type(within(dialog).getByLabelText(/^English name/), 'Sales');
    const days = within(dialog).getByLabelText(/^Days a year \*/);
    await user.clear(days);
    await user.type(days, '20');
    expect(within(dialog).getByText('The labour law gives at least 21 days a year.')).toBeInTheDocument();
    const after = within(dialog).getByLabelText(/^Days a year from then on/);
    await user.clear(after);
    await user.type(after, '28');
    expect(within(dialog).getByText('The labour law gives at least 30 days after 5 years of service.')).toBeInTheDocument();
    const before = api.db.entitlements.length;
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(api.db.entitlements).toHaveLength(before);

    await user.clear(days);
    await user.type(days, '26');
    await user.clear(after);
    await user.type(after, '32');
    await user.click(within(dialog).getByRole('checkbox', { name: 'Default entitlement' }));
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await screen.findByText(/^Entitlement “Sales” added/)).toBeInTheDocument();
    expect(api.db.entitlements.at(-1)).toMatchObject({ days_per_year: 26, upgrade: { after_years: 5, days_per_year: 32, audience: null }, is_default: true });
    // One default only.
    expect(api.db.entitlements.filter((item) => item.is_default)).toHaveLength(1);
  });

  it('shows the empty state in Arabic with the law', async () => {
    const api = mockApi({ empty: true });
    renderScreen(<LeaveAdminPage />, { client: api.client });
    expect(await screen.findByText('لا توجد استحقاقات بعد')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'إضافة استحقاق' })).toBeInTheDocument();
  });

  it('reads without change buttons for a reader without leave.type.manage', async () => {
    const api = mockApi();
    renderScreen(<LeaveAdminPage />, { client: api.client, locale: 'en', permissions: grantedPermissions([PERMISSION.leaveRead]) });
    await screen.findByRole('table', { name: 'Annual leave entitlements' });
    expect(screen.queryByRole('button', { name: 'Add an entitlement' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Recalculate' })).not.toBeInTheDocument();
  });

  it('recalculates with a preview: before and after per employee, a drop marked, the refused list, then confirm', async () => {
    const api = mockApi();
    const [management, flat] = [api.db.entitlements[1]!, api.db.entitlements[2]!];
    // A recent employee on Management (30 days): switched off, he moves to the default (21) and his balance drops.
    api.db.rows.push({
      id: 'row-1',
      employee_id: api.employees[3]!.id,
      effective_from: RECENT,
      terms: { entitlement_id: management.id, days_per_year: 30, upgrade_after_years: null, upgrade_days: null },
      source: 'ASSIGNED',
      written_at: '2026-01-01T09:00:00Z',
    });
    management.active = false;
    // The default becomes a flat 21: whoever has five years is refused by the law.
    api.db.entitlements[0]!.is_default = false;
    flat.is_default = true;

    const { user } = renderScreen(<LeaveAdminPage />, { client: api.client, locale: 'en' });
    await screen.findByRole('table', { name: 'Annual leave entitlements' });
    await user.click(screen.getByRole('button', { name: 'Recalculate' }));
    const dialog = await screen.findByRole('dialog', { name: 'Recalculate entitlements' });
    await user.click(within(dialog).getByRole('button', { name: 'Preview the difference' }));
    const changes = await within(dialog).findByRole('table', { name: 'Changes per employee' });
    const moved = within(changes).getByRole('row', { name: new RegExp(api.employees[3]!.full_name_en) });
    expect(moved).toHaveTextContent('Flat 21');
    expect(moved).toHaveTextContent('Fewer days a year');
    expect(moved).toHaveTextContent('Available goes down');
    expect(within(dialog).getByText(/The available balance of 1 employee goes down/)).toBeInTheDocument();
    const refused = within(dialog).getByRole('heading', { name: '3 employees will not change' });
    expect(refused.parentElement).toHaveTextContent(api.employees[0]!.full_name_en);
    expect(refused.parentElement).toHaveTextContent('gives less than the labour law');
    expect(api.db.rows).toHaveLength(1);

    await user.click(within(dialog).getByRole('button', { name: 'Confirm and save 2 changes' }));
    expect(await screen.findByText(/^The entitlements of 2 employees were updated/)).toBeInTheDocument();
    expect(api.db.rows.filter((row) => row.source === 'RECALCULATED')).toHaveLength(2);
  });

  it('says a refusal of the recalculation as a sentence (q651-2: a locked pay run)', async () => {
    const api = mockApi();
    api.db.next = { status: 400, code: 'VALIDATION_FAILED', details: [{ field: 'effective_from', code: 'PAYROLL_LOCKED' }] };
    const { user } = renderScreen(<LeaveAdminPage />, { client: api.client });
    await screen.findByRole('table', { name: 'استحقاق الإجازة السنوية' });
    await user.click(screen.getByRole('button', { name: 'إعادة الاحتساب' }));
    const dialog = await screen.findByRole('dialog', { name: 'إعادة احتساب الاستحقاق' });
    await user.click(within(dialog).getByRole('button', { name: 'معاينة الفرق' }));
    expect(await within(dialog).findByRole('alert')).toHaveTextContent('التاريخ يقع في شهر رواتب مُقفل');
  });
});

describe('Entitlement on the employee file (T-0252 S1)', () => {
  it('shows today and the history, and assigns one; what is below the law for his service is not offered', async () => {
    const api = mockApi();
    const { user } = renderScreen(<EmployeeEntitlementPanel employee={fileOf(api, 0)} />, { client: api.client, locale: 'en' });
    expect(await screen.findByText('Earns 30 days a year today (after the labour-law minimum is applied).')).toBeInTheDocument();
    expect(screen.getByText(/No entitlement from the list was given/)).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'Give an entitlement' }));
    const dialog = await screen.findByRole('dialog', { name: `Give an entitlement to ${api.employees[0]!.full_name_en}` });
    const select = await within(dialog).findByLabelText(/^Entitlement/);
    expect(within(select).getByRole('option', { name: /Flat 21/ })).toBeDisabled();
    expect(within(select).getByRole('option', { name: /Flat 21/ })).toHaveTextContent('below the law for his service');
    expect(within(select).getByRole('option', { name: /Management/ })).toBeEnabled();
    await user.selectOptions(select, within(select).getByRole('option', { name: /Management/ }));
    await user.click(within(dialog).getByRole('button', { name: 'Give' }));
    expect(await screen.findByText('Entitlement “Management” given.')).toBeInTheDocument();
    const history = screen.getByRole('table', { name: 'Entitlement history' });
    expect(within(history).getByRole('row', { name: /Management/ })).toHaveTextContent('Given by hand');
  });

  it('says a server refusal in Arabic under the field (q651-2: ended employee)', async () => {
    const api = mockApi();
    api.db.next = { status: 400, code: 'VALIDATION_FAILED', details: [{ field: 'effective_from', code: 'AFTER_EMPLOYMENT_END' }] };
    const { user } = renderScreen(<EmployeeEntitlementPanel employee={fileOf(api, 3)} />, { client: api.client });
    await user.click(await screen.findByRole('button', { name: 'منح استحقاق' }));
    const dialog = await screen.findByRole('dialog');
    const select = await within(dialog).findByLabelText(/^الاستحقاق/);
    await user.selectOptions(select, within(select).getByRole('option', { name: /استحقاق ثابت/ }));
    await user.click(within(dialog).getByRole('button', { name: 'منح' }));
    await waitFor(() => expect(within(dialog).getAllByText('خدمة هذا الموظف منتهية، فلا يتغير استحقاقه.').length).toBeGreaterThan(0));
    expect(api.db.rows).toHaveLength(0);
  });

  it('says the #658 inactive-employee refusal (409 employee_id EMPLOYEE_INACTIVE) in English', async () => {
    const api = mockApi();
    api.db.next = { status: 409, code: 'CONFLICT', details: [{ field: 'employee_id', code: 'EMPLOYEE_INACTIVE' }] };
    const { user } = renderScreen(<EmployeeEntitlementPanel employee={fileOf(api, 3)} />, { client: api.client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Give an entitlement' }));
    const dialog = await screen.findByRole('dialog');
    const select = await within(dialog).findByLabelText(/^Entitlement/);
    await user.selectOptions(select, within(select).getByRole('option', { name: /Flat 21/ }));
    await user.click(within(dialog).getByRole('button', { name: 'Give' }));
    await waitFor(() =>
      expect(within(dialog).getAllByText('This employee is no longer active and his balance was counted in his settlement, so his entitlement does not change.').length).toBeGreaterThan(0),
    );
    expect(api.db.rows).toHaveLength(0);
  });

  it('offers no change on his own file (q651-6) and says why', async () => {
    const api = mockApi();
    renderScreen(<EmployeeEntitlementPanel employee={fileOf(api, 0, { self: true })} />, { client: api.client });
    expect(await screen.findByText(/لا يمكنك منح استحقاقك أو إعادة احتسابه بنفسك/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'منح استحقاق' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'إعادة احتساب' })).not.toBeInTheDocument();
  });

  it('recalculates one employee from his file with a preview', async () => {
    const api = mockApi();
    const { user } = renderScreen(<EmployeeEntitlementPanel employee={fileOf(api, 3)} />, { client: api.client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Recalculate' }));
    const dialog = await screen.findByRole('dialog', { name: `Recalculate the entitlement of ${api.employees[3]!.full_name_en}` });
    expect(within(dialog).queryByRole('radio')).not.toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'Preview the difference' }));
    const changes = await within(dialog).findByRole('table', { name: 'Changes per employee' });
    expect(within(changes).getByRole('row', { name: new RegExp(api.employees[3]!.full_name_en) })).toHaveTextContent('By the annual leave type');
    await user.click(within(dialog).getByRole('button', { name: 'Confirm and save 1 change' }));
    expect(await screen.findByText(/^The entitlement of 1 employee was updated/)).toBeInTheDocument();
    expect(await screen.findByRole('table', { name: 'Entitlement history' })).toHaveTextContent('By recalculation');
  });

  it('says in one line that the reader may not see it (403, u659-4)', async () => {
    const api = mockApi();
    const client = createMockApiClient([
      http.get('*/v1/leave/employees/:id/entitlements', () =>
        HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'FORBIDDEN', request_id: null, details: [] } }, { status: 403 }),
      ),
    ]);
    const { container } = renderScreen(<EmployeeEntitlementPanel employee={fileOf(api, 0)} />, { client });
    await waitFor(() => expect(container.querySelector('[aria-busy]')).toBeNull());
    expect(screen.queryByRole('heading', { name: 'استحقاق الإجازة السنوية' })).not.toBeInTheDocument();
    expect(screen.getByText('لا تملك صلاحية الاطلاع على استحقاق الإجازة لهذا الموظف.')).toBeInTheDocument();
  });

  it('offers no «منح» until the list is read (u659-5)', async () => {
    const api = mockApi();
    const client = createMockApiClient([
      http.get('*/v1/leave/entitlements', () => HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: null, details: [] } }, { status: 500 })),
      ...createEntitlementHandlers(api.db),
    ]);
    const { user } = renderScreen(<EmployeeEntitlementPanel employee={fileOf(api, 0)} />, { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Give an entitlement' }));
    const dialog = await screen.findByRole('dialog');
    await within(dialog).findByRole('button', { name: /try again/i });
    expect(within(dialog).queryByRole('button', { name: 'Give' })).toBeNull();
  });

  it('names the years in Arabic forms (u659-2): after one year, two years, 3 years, 12 years', async () => {
    const api = mockApi();
    const upgrade = (after_years: number) => ({ after_years, days_per_year: 30, audience: null });
    api.db.entitlements.push(
      { id: 'e-one', name_ar: 'سنة', name_en: 'One', days_per_year: 21, upgrade: upgrade(1), is_default: false, active: true, holder_count: 0 },
      { id: 'e-two', name_ar: 'سنتان', name_en: 'Two', days_per_year: 21, upgrade: upgrade(2), is_default: false, active: true, holder_count: 0 },
      { id: 'e-twelve', name_ar: 'اثنتا عشرة', name_en: 'Twelve', days_per_year: 21, upgrade: upgrade(12), is_default: false, active: true, holder_count: 0 },
    );
    renderScreen(<LeaveAdminPage />, { client: api.client });
    const table = await screen.findByRole('table', { name: 'استحقاق الإجازة السنوية' });
    expect(within(table).getByRole('row', { name: /^سنة/ })).toHaveTextContent('30 يومًا بعد سنة، لكل من يحمله');
    expect(within(table).getByRole('row', { name: /^سنتان/ })).toHaveTextContent('30 يومًا بعد سنتين، لكل من يحمله');
    expect(within(table).getByRole('row', { name: /^اثنتا عشرة/ })).toHaveTextContent('30 يومًا بعد 12 سنة، لكل من يحمله');
  });
});
