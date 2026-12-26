import { todayCivilDate } from '@datropix/date-utils';
import { screen } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { PERMISSION, type Permissions, grantedPermissions } from '@/lib/permissions';
import { createLeaveDb, createLeaveHandlers } from '@/mocks/leaveHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { MOCK_LEGAL_ENTITIES, createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { createSheetBoardHandlers } from '@/mocks/sheetBoardHandlers';
import { createSheetDb, createSheetHandlers } from '@/mocks/sheetHandlers';
import { createTimeDb, createTimeHandlers, notChecked } from '@/mocks/timeHandlers';
import { SessionProvider } from '@/modules/auth/session';
import { monthDays, monthOf, shiftMonth } from '@/modules/leave/leaveModel';
import { testSession } from '@/test/apiStub';
import { renderScreen } from '@/test/fakeApi';
import { isoWeekday, saudiDateOf, toSaudiInstant } from '../timeModel';
import { SheetPage } from './SheetPage';

/** Shared set-up of the sheet's tests: a small made-up company and the mock sheet over it. */

export const ENTITY = MOCK_LEGAL_ENTITIES[0]!.id;
export const MONTH = shiftMonth(monthOf(todayCivilDate()), -1);
/** The working days of last month: the sheet under test is complete. */
export const DAYS = monthDays(MONTH).filter((date) => [1, 2, 3, 4, 7].includes(isoWeekday(date)));

export const HR = grantedPermissions([
  PERMISSION.companyRead,
  PERMISSION.employeeRead,
  PERMISSION.timeAttendanceRead,
  PERMISSION.timeSheetManage,
  PERMISSION.timeSheetConfirm,
  PERMISSION.timePunchManage,
  PERMISSION.leaveSubmitOnBehalf,
  PERMISSION.timeRosterAssign,
  PERMISSION.timeShiftManage,
]);
export const MANAGER = grantedPermissions([PERMISSION.timeAttendanceRead, PERMISSION.timeSheetReview]);

/** Everyone present 08:00–17:00 on every working day of last month; each test then spoils the days it needs. */
export function setUp({ count = 5, punches = true, owner = false, extra = [] }: { count?: number; punches?: boolean; /** The caller (employee 0) is the account owner. */ owner?: boolean; extra?: RequestHandler[] } = {}) {
  const people = createPeopleDb({ count });
  const time = createTimeDb({ employees: people.employees, withPunches: false });
  let n = 0;
  const punch = (employee: number, date: string, at: string, direction: 'IN' | 'OUT') => {
    n += 1;
    time.punches.push({
      id: `81000000-0000-4000-8000-${String(n).padStart(12, '0')}`,
      employee_id: people.employees[employee]!.id,
      punched_at: new Date(toSaudiInstant(date, at)).toISOString(),
      direction,
      source: 'IMPORT',
      recorded_by_membership_id: null,
      note: null,
      created_at: '2026-12-01T07:00:00Z',
      ...notChecked(),
    });
  };
  if (punches) {
    people.employees.forEach((_, employee) =>
      DAYS.forEach((date) => {
        punch(employee, date, '08:00', 'IN');
        punch(employee, date, '17:00', 'OUT');
      }),
    );
  }
  const sheet = createSheetDb(time, { owner });
  const drop = (employee: number, date: string, direction?: 'IN' | 'OUT') => {
    time.punches = time.punches.filter(
      (row) =>
        row.employee_id !== people.employees[employee]!.id ||
        saudiDateOf(row.punched_at) !== date ||
        (direction !== undefined && row.direction !== direction),
    );
  };
  const seen: Array<{ method: string; path: string; body: unknown }> = [];
  const client = createMockApiClient([
    http.all('*', async ({ request }) => {
      const text = await request.clone().text();
      seen.push({ method: request.method, path: new URL(request.url).pathname, body: text ? JSON.parse(text) : undefined });
      return undefined;
    }),
    ...extra,
    http.get('*/v1/auth/session', () => HttpResponse.json(testSession())),
    ...createSheetHandlers(sheet),
    ...createSheetBoardHandlers(sheet),
    ...createPeopleHandlers(people),
    ...createTimeHandlers(time),
    ...createLeaveHandlers(createLeaveDb({ employees: people.employees })),
  ]);
  return { client, people, time, sheet, seen, punch, drop, name: (i: number) => people.employees[i]!.full_name_en };
}

export type Setup = ReturnType<typeof setUp>;

export async function open(setup: Setup, { permissions = HR, locale = 'en' }: { permissions?: Permissions; locale?: 'ar' | 'en' } = {}) {
  const page = setup.sheet.owner ? <SessionProvider><SheetPage /></SessionProvider> : <SheetPage />;
  const view = renderScreen(page, { client: setup.client, permissions, locale });
  // A month of 90 people takes the mock more than the usual second on a busy machine.
  await screen.findByRole('list', { name: locale === 'en' ? 'Steps of the month' : 'خطوات الشهر' }, { timeout: 15_000 });
  return view;
}
