import { screen, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { describe, expect, it, vi } from 'vitest';
import { createLeaveDb, createLeaveHandlers, seed } from '@/mocks/leaveHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { renderScreen } from '@/test/fakeApi';
import type { EntitlementEmployee } from './EmployeeEntitlementPanel';
import { EmployeeLeaveHistory } from './EmployeeLeaveHistory';

vi.setConfig({ testTimeout: 30_000 });

const year = new Date().getFullYear();

function mockApi() {
  const people = createPeopleDb({ count: 4 });
  const [person, other] = people.employees;
  const db = createLeaveDb({ employees: people.employees, withRequests: false });
  seed(db, person!.id, 'ANNUAL', `${year - 1}-02-01`, `${year - 1}-02-04`, 'APPROVED');
  seed(db, person!.id, 'SICK', `${year - 1}-03-01`, `${year - 1}-03-02`, 'REJECTED');
  seed(db, person!.id, 'ANNUAL', `${year + 1}-02-01`, `${year + 1}-02-02`, 'PENDING');
  seed(db, other!.id, 'ANNUAL', `${year - 1}-05-01`, `${year - 1}-05-03`, 'APPROVED');
  const file: EntitlementEmployee = { id: person!.id, name: person!.full_name_en, hireDate: person!.hire_date, endDate: null, active: true, self: false };
  return { client: createMockApiClient(createLeaveHandlers(db)), file };
}

const rows = () => within(screen.getByRole('table', { name: 'Leave history' })).getAllByRole('row').slice(1);

describe('Leave history in the employee file (T-0200)', () => {
  it('shows only his requests, in parts, with the days per type', async () => {
    const api = mockApi();
    const { user } = renderScreen(<EmployeeLeaveHistory employee={api.file} />, { client: api.client, locale: 'en' });
    expect(await screen.findByRole('button', { name: 'All (3)' })).toHaveAttribute('aria-pressed', 'true');
    expect(rows()).toHaveLength(3);
    const totals = within(screen.getByRole('table', { name: 'Days of leave' })).getAllByRole('row');
    expect(totals).toHaveLength(2);

    await user.click(screen.getByRole('button', { name: 'Upcoming (1)' }));
    expect(rows()).toHaveLength(1);
    await user.click(screen.getByRole('button', { name: 'Rejected and cancelled (1)' }));
    expect(rows()).toHaveLength(1);
    await user.click(screen.getByRole('button', { name: 'Current (0)' }));
    expect(screen.getByText('There is no leave in this part.')).toBeInTheDocument();
  });

  it('filters by year and type, and clears', async () => {
    const api = mockApi();
    const { user } = renderScreen(<EmployeeLeaveHistory employee={api.file} />, { client: api.client, locale: 'en' });
    await user.selectOptions(await screen.findByRole('combobox', { name: 'Gregorian year' }), String(year - 1));
    expect(screen.getByRole('button', { name: 'All (2)' })).toBeInTheDocument();
    expect(screen.getByRole('table', { name: `Days of leave in ${year - 1}` })).toBeInTheDocument();
    await user.selectOptions(screen.getByRole('combobox', { name: 'Leave type' }), 'SICK');
    expect(screen.getByRole('button', { name: 'All (1)' })).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Clear the filters' }));
    expect(screen.getByRole('button', { name: 'All (3)' })).toBeInTheDocument();
  });

  it('says in Arabic when there is none, and when the reader may not see it', async () => {
    const api = mockApi();
    const none = createMockApiClient([http.get('*/v1/leave/requests', () => HttpResponse.json({ items: [], page: { has_more: false, next_cursor: null } }))]);
    const empty = renderScreen(<EmployeeLeaveHistory employee={api.file} />, { client: none });
    expect(await screen.findByText('لم يُسجَّل لهذا الموظف أي طلب إجازة.')).toBeInTheDocument();
    empty.unmount();
    const denied = createMockApiClient([
      http.get('*/v1/leave/requests', () => HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'FORBIDDEN', request_id: null, details: [] } }, { status: 403 })),
    ]);
    renderScreen(<EmployeeLeaveHistory employee={api.file} />, { client: denied });
    expect(await screen.findByText('ليست لديك صلاحية الاطلاع على إجازات هذا الموظف.')).toBeInTheDocument();
  });
});
