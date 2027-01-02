import { http, HttpResponse, type RequestHandler } from 'msw';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { type LoansDb, createLoansDb, createLoansHandlers } from '@/mocks/loansHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { losingAnswers } from '@/test/lostAnswers';

/** Every loans permission: what the company's HR admin holds. */
export const ALL = grantedPermissions([
  PERMISSION.employeeRead,
  PERMISSION.loansRead,
  PERMISSION.loansRequest,
  PERMISSION.loansRequestOnBehalf,
  PERMISSION.loansManage,
  PERMISSION.loansDisburse,
]);
/** And the right that no ready role but the company owner's holds. */
export const FORGIVES = grantedPermissions([PERMISSION.employeeRead, PERMISSION.loansRead, PERMISSION.loansManage, PERMISSION.loansForgive]);

/** Signed in as someone without a loan in the list: an HR person acting on others. */
export const HR = { meIndex: 7 };

/** The loans mock with its people; `meIndex` = whose account is signed in (default: the owner of the first loan). */
export function mockApi(extra: RequestHandler[] = [], { linked = true, meIndex = 0, lost = () => false }: { linked?: boolean; meIndex?: number; lost?: (request: Request) => boolean } = {}) {
  const people = createPeopleDb({ count: 8 });
  const db: LoansDb = createLoansDb({ people });
  db.meEmployeeId = people.employees[meIndex]!.id;
  const me = http.get('*/v1/leave/me', () => HttpResponse.json({ employee_id: linked ? db.meEmployeeId : null }));
  const client = createMockApiClient(losingAnswers([...extra, me, ...createPeopleHandlers(people), ...createLoansHandlers(db)], lost));
  return { client, db, people };
}
