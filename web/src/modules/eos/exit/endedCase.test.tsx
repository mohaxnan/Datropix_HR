import { screen } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { describe, expect, it } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { ExitRoutePage } from './ExitRoutePage';

describe('a second case after a completed one', () => {
  it('is not offered, and the completed one is not called open', async () => {
    const people = createPeopleDb({ count: 3 });
    const employee = people.employees[0]!;
    window.history.replaceState(null, '', `/eos/exits/new?employee=${employee.id}`);
    const client = createMockApiClient([
      http.get('*/v1/leave/me', () => HttpResponse.json({ employee_id: null, requestable_types: [] })),
      http.get('*/v1/people/employees/:id/exit-case', () => HttpResponse.json({ id: 'c1', employee_id: employee.id, status: 'COMPLETED' })),
      ...createPeopleHandlers(people),
    ]);
    renderScreen(<ExitRoutePage />, { client, permissions: grantedPermissions([PERMISSION.employeeRead, PERMISSION.eosExitRead, PERMISSION.eosExitManage]), locale: 'en' });
    expect(await screen.findByText('The employee already has a completed exit case')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Open the completed case' })).toHaveAttribute('href', '/eos/exits/c1');
    expect(screen.queryByText(/open case/)).toBeNull();
  });
});
