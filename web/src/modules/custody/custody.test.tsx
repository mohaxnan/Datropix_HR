import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { type CustodyDb, createCustodyDb, createCustodyHandlers } from '@/mocks/custodyHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { AssetsPage } from './AssetsPage';
import { CustodyClearanceNotice, EmployeeCustodyTab, MyCustodyPage } from './EmployeeCustody';

vi.setConfig({ testTimeout: 20_000 });

const HR = grantedPermissions([PERMISSION.employeeRead, 
  PERMISSION.custodyAssetRead,
  PERMISSION.custodyAssetManage,
  PERMISSION.custodyAssignmentRead,
  PERMISSION.custodyAssignmentManage,
]);
const EMPLOYEE = grantedPermissions([PERMISSION.employeeRead, PERMISSION.custodyAssignmentRead]);

function mockApi(extra: RequestHandler[] = [], { linked = true }: { linked?: boolean } = {}) {
  const people = createPeopleDb({ count: 8 });
  const db: CustodyDb = createCustodyDb({ people });
  const me = http.get('*/v1/leave/me', () => HttpResponse.json({ employee_id: linked ? db.meEmployeeId : null }));
  const client = createMockApiClient([...extra, me, ...createPeopleHandlers(people), ...createCustodyHandlers(db)]);
  return { client, db, people };
}

beforeEach(() => {
  window.history.replaceState(null, '', '/');
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe('Custody catalog', () => {
  it('lists the assets with their holder and filters by status', async () => {
    const { client, people } = mockApi();
    const { user } = renderScreen(<AssetsPage />, { client, permissions: HR });
    expect(await screen.findByRole('heading', { level: 1, name: 'العهد' })).toBeInTheDocument();
    const table = await screen.findByRole('table', { name: 'أصول العهد' });
    expect(within(table).getAllByRole('row')).toHaveLength(1 + 5);
    expect(await within(table).findAllByRole('link', { name: people.employees[0]!.full_name_ar })).toHaveLength(2);
    expect(within(table).getByText('مستبعد')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'مسلّم لموظف' }));
    await waitFor(() => expect(within(screen.getByRole('table', { name: 'أصول العهد' })).getAllByRole('row')).toHaveLength(1 + 3));
  });

  it('adds an asset after checking the form', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<AssetsPage />, { client, permissions: HR, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Add an asset' }));
    const dialog = await screen.findByRole('dialog', { name: 'Add an asset' });
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(within(dialog).getAllByText('This field is required.')).toHaveLength(3);

    await user.type(within(dialog).getByLabelText(/^Asset number/), 'IT-0100');
    await user.selectOptions(within(dialog).getByLabelText(/^Category/), 'LAPTOP');
    await user.type(within(dialog).getByLabelText(/^Description/), 'Test laptop');
    await user.type(within(dialog).getByLabelText(/^Book value/), '3,500.50');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(db.assets).toHaveLength(6));
    expect(db.assets[5]).toMatchObject({ asset_code: 'IT-0100', category: 'LAPTOP', value: 350_050, status: 'AVAILABLE' });
    expect(await screen.findByText('Test laptop was added.')).toBeInTheDocument();
  });

  it('shows a duplicate asset number on the field', async () => {
    const { client } = mockApi();
    const { user } = renderScreen(<AssetsPage />, { client, permissions: HR, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Add an asset' }));
    const dialog = await screen.findByRole('dialog', { name: 'Add an asset' });
    await user.type(within(dialog).getByLabelText(/^Asset number/), 'IT-0001');
    await user.selectOptions(within(dialog).getByLabelText(/^Category/), 'PHONE');
    await user.type(within(dialog).getByLabelText(/^Description/), 'Another');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await within(dialog).findByText('Another asset already has this asset number.')).toBeInTheDocument();
  });

  it('hands an available asset to an employee', async () => {
    const { client, db, people } = mockApi();
    const { user } = renderScreen(<AssetsPage />, { client, permissions: HR, locale: 'en' });
    const table = await screen.findByRole('table', { name: 'Custody assets' });
    const card = within(table).getByRole('rowheader', { name: /Building access|بطاقة دخول/ }).closest('tr')!;
    await user.click(within(card).getByRole('button', { name: 'Hand over' }));
    const dialog = await screen.findByRole('dialog', { name: /Hand over/ });
    await waitFor(() => expect(within(dialog).getAllByRole('option').length).toBeGreaterThan(3));
    await user.selectOptions(within(dialog).getByLabelText(/^Employee/), people.employees[3]!.id);
    await user.click(within(dialog).getByRole('checkbox', { name: /signed the paper receipt form/ }));
    await user.click(within(dialog).getByRole('button', { name: 'Hand over' }));
    await waitFor(() => expect(db.assignments).toHaveLength(4));
    expect(db.assignments[3]).toMatchObject({ employee_id: people.employees[3]!.id, acknowledged_via: 'SIGNED_FORM', condition_out: 'GOOD' });
    expect(db.assets.find((asset) => asset.asset_code === 'AC-0007')!.status).toBe('ASSIGNED');
  });

  it('records a lost item on return and the asset becomes available', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<AssetsPage />, { client, permissions: HR });
    const table = await screen.findByRole('table', { name: 'أصول العهد' });
    const car = within(table).getByRole('rowheader', { name: /سيارة خدمة/ }).closest('tr')!;
    await user.click(within(car).getByRole('button', { name: 'إرجاع' }));
    const dialog = await screen.findByRole('dialog', { name: 'إرجاع سيارة خدمة' });
    await user.selectOptions(within(dialog).getByLabelText(/الحالة عند الإرجاع/), 'LOST');
    expect(within(dialog).getByRole('note')).toHaveTextContent('لا يُخصم شيء من الموظف تلقائيًا');
    expect(within(dialog).getByText('60,000.00')).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'سجّل الإرجاع' }));
    expect(await screen.findByText('سُجّل سيارة خدمة مفقودًا. استبعده من قائمة العهد.')).toBeInTheDocument();
    expect(db.assignments[2]).toMatchObject({ status: 'RETURNED', condition_in: 'LOST' });
    expect(db.assets.find((asset) => asset.asset_code === 'CAR-01')!.status).toBe('AVAILABLE');
  });

  it('retires an available asset', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<AssetsPage />, { client, permissions: HR, locale: 'en' });
    const table = await screen.findByRole('table', { name: 'Custody assets' });
    const card = within(table).getByRole('rowheader', { name: /بطاقة دخول/ }).closest('tr')!;
    await user.click(within(card).getByRole('button', { name: 'Retire' }));
    const dialog = await screen.findByRole('dialog', { name: /^Retire/ });
    await user.click(within(dialog).getByRole('button', { name: 'Retire the asset' }));
    await waitFor(() => expect(db.assets.find((asset) => asset.asset_code === 'AC-0007')!.status).toBe('RETIRED'));
  });

  it('offers no write actions without the permissions', async () => {
    const { client } = mockApi();
    renderScreen(<AssetsPage />, { client, permissions: grantedPermissions([PERMISSION.employeeRead, PERMISSION.custodyAssetRead]) });
    await screen.findByRole('table', { name: 'أصول العهد' });
    expect(screen.queryByRole('button', { name: 'إضافة أصل' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'تسليم' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'إرجاع' })).toBeNull();
  });

  it('shows the denied state on 403', async () => {
    const { client } = mockApi([
      http.get('*/v1/custody/assets', () => HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: null, details: [] } }, { status: 403 })),
    ]);
    renderScreen(<AssetsPage />, { client });
    expect(await screen.findByText('لا تملك صلاحية لعرض هذه الصفحة')).toBeInTheDocument();
  });

  it('shows the empty state', async () => {
    const { client, db } = mockApi();
    db.assets.splice(0, db.assets.length);
    renderScreen(<AssetsPage />, { client, permissions: HR });
    expect(await screen.findByText('لا توجد أصول بعد')).toBeInTheDocument();
  });
});

describe('My custody', () => {
  it('lists my items and acknowledges the receipt', async () => {
    const { client, db } = mockApi();
    const { user } = renderScreen(<MyCustodyPage />, { client, permissions: EMPLOYEE });
    const table = await screen.findByRole('table', { name: 'عهدتي' });
    expect(within(table).getAllByRole('row')).toHaveLength(1 + 2);
    expect(screen.getByText(/لديك عهد تنتظر إقرارك بالاستلام \(العدد: 1\)/)).toBeInTheDocument();
    await user.click(within(table).getByRole('button', { name: 'أقرّ بالاستلام' }));
    expect(await screen.findByText('شكرًا، سُجّل إقرارك باستلام حاسب محمول 14 بوصة.')).toBeInTheDocument();
    expect(db.assignments[0]).toMatchObject({ acknowledged: true, acknowledged_via: 'EMPLOYEE' });
    expect(within(screen.getByRole('table', { name: 'عهدتي' })).queryByRole('button', { name: 'أقرّ بالاستلام' })).toBeNull();
  });

  it('explains an account without an employee record', async () => {
    const { client } = mockApi([], { linked: false });
    renderScreen(<MyCustodyPage />, { client, permissions: EMPLOYEE });
    expect(await screen.findByText(/حسابك غير مربوط بملف موظف/)).toBeInTheDocument();
  });
});

describe('Employee custody tab', () => {
  it('shows the clearance, records the signed form and hands over an asset', async () => {
    const { client, db, people } = mockApi();
    db.meEmployeeId = ''; // HR is not the employee: acknowledging = the signed paper form
    const employee = people.employees[0]!;
    const { user } = renderScreen(<EmployeeCustodyTab employeeId={employee.id} />, { client, permissions: HR, locale: 'en' });
    expect(await screen.findByText('Items in custody: 2')).toBeInTheDocument();
    expect(screen.getByText('7,000.00')).toBeInTheDocument();
    const table = await screen.findByRole('table', { name: 'Employee custody' });
    await user.click(within(table).getByRole('button', { name: 'Record signed form' }));
    expect(await screen.findByText(/signed receipt form for .* was recorded/)).toBeInTheDocument();
    expect(db.assignments[0]).toMatchObject({ acknowledged_via: 'SIGNED_FORM' });

    await user.click(screen.getByRole('button', { name: 'Hand over custody' }));
    const dialog = await screen.findByRole('dialog', { name: 'Hand over custody' });
    expect(within(dialog).queryByLabelText(/^Employee/)).toBeNull();
    await waitFor(() => expect(within(dialog).getByRole('option', { name: /AC-0007/ })).toBeInTheDocument());
    await user.selectOptions(within(dialog).getByLabelText(/^Asset/), within(dialog).getByRole('option', { name: /AC-0007/ }));
    await user.click(within(dialog).getByRole('button', { name: 'Hand over' }));
    expect(await screen.findByText('Items in custody: 3')).toBeInTheDocument();
  });

  it('shows the empty state', async () => {
    const { client, people } = mockApi();
    renderScreen(<EmployeeCustodyTab employeeId={people.employees[5]!.id} />, { client, permissions: HR });
    expect(await screen.findByText('لا توجد عهد')).toBeInTheDocument();
    expect(screen.getByText('لا توجد عهدة قائمة على الموظف.')).toBeInTheDocument();
  });
});

describe('Clearance on the end-of-service settlement', () => {
  it('warns about un-returned custody', async () => {
    const { client, people } = mockApi();
    renderScreen(<CustodyClearanceNotice employeeId={people.employees[0]!.id} />, { client, permissions: HR });
    expect(await screen.findByText(/على الموظف عهد لم تُعَد بعد \(العدد: 2\)/)).toBeInTheDocument();
    expect(screen.getByText(/حاسب محمول 14 بوصة/)).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'افتح ملف الموظف لتسجيل الإرجاع' })).toHaveAttribute('href', `/people/employees/${people.employees[0]!.id}`);
  });

  it('confirms a cleared employee and stays silent on 403', async () => {
    const { client, people } = mockApi();
    const { unmount } = renderScreen(<CustodyClearanceNotice employeeId={people.employees[6]!.id} />, { client });
    expect(await screen.findByText(/لا توجد عهدة قائمة على الموظف/)).toBeInTheDocument();
    unmount();

    const denied = mockApi([
      http.get('*/v1/custody/employees/:id/clearance', () => HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: null, details: [] } }, { status: 403 })),
    ]);
    const { container } = renderScreen(<CustodyClearanceNotice employeeId={people.employees[0]!.id} />, { client: denied.client });
    await waitFor(() => expect(container.textContent).toBe(''));
  });
});
