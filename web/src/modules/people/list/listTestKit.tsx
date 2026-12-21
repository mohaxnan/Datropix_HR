import { screen, within } from '@testing-library/react';
import { type RequestHandler, http } from 'msw';
import type { Permissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { EmployeesPage } from '../EmployeesPage';

// Shared by the employee-list tests of T-0243 (W1–W3): the page on the mock API, and what it asked.

export type PeopleDb = ReturnType<typeof createPeopleDb>;

/** Every list / counts request's query, in the order sent. */
export function recorder() {
  const lists: URLSearchParams[] = [];
  const counts: URLSearchParams[] = [];
  const handlers: RequestHandler[] = [
    http.get('*/v1/people/employees', ({ request }) => {
      lists.push(new URL(request.url).searchParams);
      return undefined;
    }),
    http.get('*/v1/people/employees/counts', ({ request }) => {
      counts.push(new URL(request.url).searchParams);
      return undefined;
    }),
  ];
  return { lists, counts, handlers };
}

export async function openList({
  count = 12,
  extra = [],
  locale = 'ar',
  permissions,
  prepare,
  waitFor = 'table',
}: {
  count?: number;
  extra?: RequestHandler[];
  locale?: 'ar' | 'en';
  permissions?: Permissions;
  prepare?: (db: PeopleDb) => void;
  waitFor?: 'table' | 'none';
} = {}) {
  const db = createPeopleDb({ count });
  prepare?.(db);
  const client = createMockApiClient([...extra, ...createPeopleHandlers(db)]);
  const view = renderScreen(<EmployeesPage />, { client, locale, permissions });
  if (waitFor === 'table') await screen.findByRole('table');
  return { db, ...view };
}

export const codes = () => within(screen.getByRole('table')).queryAllByText(/^E\d{4}$/).map((cell) => cell.textContent);
export const heads = () => within(screen.getByRole('table')).getAllByRole('columnheader').map((cell) => cell.textContent);
/** The card buttons by their names ("label، number"). */
export const card = (name: string) => screen.getByRole('button', { name: new RegExp(`^${name}، \\d+$`) });
export const cardNumber = (name: string) => Number(card(name).textContent!.replace(/\D/g, ''));
