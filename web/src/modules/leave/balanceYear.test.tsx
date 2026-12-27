import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { type BalanceYearDb, createBalanceYearDb, createBalanceYearHandlers, yearAround, yearEndLine } from '@/mocks/leaveBalanceYearHandlers';
import { createEntitlementDb, createEntitlementHandlers } from '@/mocks/leaveEntitlementHandlers';
import { createLeaveDb, createLeaveHandlers } from '@/mocks/leaveHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { renderScreen } from '@/test/fakeApi';
import { EmployeeBalanceYearPanel } from './EmployeeBalanceYearPanel';
import type { EntitlementEmployee } from './EmployeeEntitlementPanel';
import { EmployeeLeaveTab } from './EmployeeLeaveTab';

vi.setConfig({ testTimeout: 30_000 });

const TODAY = '2027-05-10';

function mockApi() {
  const people = createPeopleDb({ count: 4 });
  people.employees[1]!.hire_date = '2024-09-15';
  const db: BalanceYearDb = createBalanceYearDb({ employees: people.employees, today: TODAY });
  const leave = createLeaveDb({ employees: people.employees, withRequests: false });
  const client = createMockApiClient([
    ...createLeaveHandlers(leave),
    ...createEntitlementHandlers(createEntitlementDb({ employees: people.employees })),
    ...createBalanceYearHandlers(db),
  ]);
  return { client, db, employees: people.employees };
}

function fileOf(api: ReturnType<typeof mockApi>, index: number, extra: Partial<EntitlementEmployee> = {}): EntitlementEmployee {
  const person = api.employees[index]!;
  return { id: person.id, name: person.full_name_en, hireDate: person.hire_date, endDate: null, active: true, self: false, ...extra };
}

const forbidden = () => HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'FORBIDDEN', request_id: null, details: [] } }, { status: 403 });

describe('the mock leave year (as the server cuts it)', () => {
  it('finds the year around today for each kind', () => {
    expect(yearAround({ kind: 'JOINING_DATE' }, '2024-09-15', TODAY)).toEqual({ start: '2026-09-15', next: '2027-09-15' });
    expect(yearAround({ kind: 'CALENDAR' }, '2024-09-15', TODAY)).toEqual({ start: '2027-01-01', next: '2028-01-01' });
    expect(yearAround({ kind: 'CUSTOM', month: 7, day: 1 }, '2024-09-15', TODAY)).toEqual({ start: '2026-07-01', next: '2027-07-01' });
    expect(yearAround({ kind: 'JOINING_DATE' }, '2027-02-01', TODAY)).toEqual({ start: '2027-02-01', next: '2028-02-01' });
  });
});

describe('Employee leave year (T-0252 S3)', () => {
  it('shows the company year, the current year and the year-end history; HR gives him his own year', async () => {
    const api = mockApi();
    const person = api.employees[1]!;
    api.db.lines.set(person.id, [yearEndLine('2025-09-15', 12, 'CARRY_ALL'), yearEndLine('2026-09-15', 34, 'CARRY_UP_TO', 30)]);
    const { user } = renderScreen(<EmployeeBalanceYearPanel employee={fileOf(api, 1)} />, { client: api.client, locale: 'en' });
    expect(await screen.findByText("The company's year: from the hire date.")).toBeInTheDocument();
    expect(screen.getByText(/^Current year: .+ to .+$/)).toBeInTheDocument();
    // No settings answer here (no mock): the rule stays general (u675-3).
    expect(screen.getByText(/^The next year starts on .+; the year-end rule set in the company settings then applies to the balance\.$/)).toBeInTheDocument();
    const table = screen.getByRole('table', { name: 'Year-end history' });
    const rows = within(table).getAllByRole('row').slice(1);
    // Newest first, with what was held, carried and lapsed, and the rule.
    expect(rows[0]).toHaveTextContent(/34 days.*30 days.*4 days.*Carry up to 30 days/);
    expect(rows[1]).toHaveTextContent(/12 days.*12 days.*None.*Carry the whole balance/);

    await user.click(screen.getByRole('button', { name: 'Change the balance year' }));
    const dialog = await screen.findByRole('dialog', { name: `Balance year of ${person.full_name_en}` });
    expect(within(dialog).getByRole('radio', { name: "The company's year (from the hire date)" })).toBeChecked();
    expect(within(dialog).queryByRole('group', { name: 'First day of the balance year' })).toBeNull();
    await user.click(within(dialog).getByRole('radio', { name: 'From a set day each year' }));
    const start = within(dialog).getByRole('group', { name: 'First day of the balance year' });
    await user.selectOptions(within(start).getByRole('combobox', { name: 'Month' }), 'July');
    await user.click(within(dialog).getByRole('button', { name: 'Save the balance year' }));
    expect(await screen.findByText('Balance year saved: from 1 July each year. Year ends already recorded stay as they are.')).toBeInTheDocument();
    expect(api.db.sent).toEqual([{ own: { kind: 'CUSTOM', month: 7, day: 1 } }]);
    expect(screen.getByText("This employee's own year: from 1 July each year.")).toBeInTheDocument();
  });

  it('gives him the company year again with own: null', async () => {
    const api = mockApi();
    const person = api.employees[1]!;
    api.db.own.set(person.id, { kind: 'CALENDAR' });
    const { user } = renderScreen(<EmployeeBalanceYearPanel employee={fileOf(api, 1)} />, { client: api.client, locale: 'en' });
    expect(await screen.findByText("This employee's own year: calendar year (from 1 January).")).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Change the balance year' }));
    const dialog = await screen.findByRole('dialog');
    expect(within(dialog).getByRole('radio', { name: 'Calendar year (from 1 January)' })).toBeChecked();
    await user.click(within(dialog).getByRole('radio', { name: "The company's year (from the hire date)" }));
    await user.click(within(dialog).getByRole('button', { name: 'Save the balance year' }));
    expect(await screen.findByText("The company's year: from the hire date.")).toBeInTheDocument();
    expect(api.db.sent).toEqual([{ own: null }]);
    expect(api.db.own.has(person.id)).toBe(false);
  });

  it('offers no change on his own file, and says the server refusal OWN_BALANCE_YEAR in words', async () => {
    const api = mockApi();
    const own = renderScreen(<EmployeeBalanceYearPanel employee={fileOf(api, 0, { self: true })} />, { client: api.client });
    expect(await screen.findByText('لا يمكنك تغيير سنة رصيدك بنفسك؛ يغيّرها مستخدم آخر لديه صلاحية إدارة الإجازات.')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'تغيير سنة الرصيد' })).toBeNull();
    own.unmount();

    // The file does not know it is his (the server does): the refusal is said in a sentence, nothing is saved.
    api.db.me = api.employees[0]!.id;
    const { user } = renderScreen(<EmployeeBalanceYearPanel employee={fileOf(api, 0)} />, { client: api.client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Change the balance year' }));
    const dialog = await screen.findByRole('dialog');
    await user.click(within(dialog).getByRole('radio', { name: 'Calendar year (from 1 January)' }));
    await user.click(within(dialog).getByRole('button', { name: 'Save the balance year' }));
    expect(await within(dialog).findByRole('alert')).toHaveTextContent("You can't change your own balance year; another user who holds the leave management right changes it.");
    expect(api.db.own.size).toBe(0);
  });

  it('says a custom day refused by the server (own INVALID_VALUE) as a sentence', async () => {
    const api = mockApi();
    api.db.next = { status: 400, code: 'VALIDATION_FAILED', details: [{ field: 'own', code: 'INVALID_VALUE' }] };
    const { user } = renderScreen(<EmployeeBalanceYearPanel employee={fileOf(api, 1)} />, { client: api.client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Change the balance year' }));
    const dialog = await screen.findByRole('dialog');
    await user.click(within(dialog).getByRole('radio', { name: 'From a set day each year' }));
    await user.click(within(dialog).getByRole('button', { name: 'Save the balance year' }));
    expect(await within(dialog).findByRole('alert')).toHaveTextContent('Choose a day every year has (February up to 28).');
  });

  it('reads only, in Arabic, with an empty history and no change right', async () => {
    const api = mockApi();
    renderScreen(<EmployeeBalanceYearPanel employee={fileOf(api, 1)} />, {
      client: api.client,
      permissions: grantedPermissions([PERMISSION.leaveRead]),
    });
    expect(await screen.findByText('حسب سنة الشركة: من تاريخ التعيين.')).toBeInTheDocument();
    expect(screen.getByText('لم تُسجَّل نهاية سنة بعد. تُسجَّل تلقائيًا في أول يوم من كل سنة رصيد جديدة.')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'تغيير سنة الرصيد' })).toBeNull();
  });

  it('says in one line that the reader may not see it (403); the entitlement part stays', async () => {
    const api = mockApi();
    const denied = createMockApiClient([
      http.get('*/v1/leave/employees/:id/balance-year', forbidden),
      ...createEntitlementHandlers(createEntitlementDb({ employees: api.employees })),
      ...createLeaveHandlers(createLeaveDb({ employees: api.employees, withRequests: false })),
    ]);
    renderScreen(<EmployeeLeaveTab employee={fileOf(api, 1)} />, { client: denied });
    expect(await screen.findByText('ليست لديك صلاحية الاطلاع على سنة رصيد هذا الموظف.')).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'سنة رصيد الإجازة' })).toBeInTheDocument();
    await waitFor(() => expect(screen.getByRole('heading', { name: 'استحقاق الإجازة السنوية' })).toBeInTheDocument());
  });
});

describe('the leave year: reasons and described lists (T-0116 u675-4, -6, -10)', () => {
  it('says why the balance year cannot be changed on a file that is not in active service', async () => {
    const api = mockApi();
    renderScreen(<EmployeeBalanceYearPanel employee={fileOf(api, 1, { active: false })} />, { client: api.client });
    expect(await screen.findByText('لا تتغير سنة الرصيد لموظف ليس على رأس العمل.')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'تغيير سنة الرصيد' })).toBeNull();
  });

  it('gives no such reason to a reader who could not change it anyway', async () => {
    const api = mockApi();
    renderScreen(<EmployeeBalanceYearPanel employee={fileOf(api, 1, { active: false })} />, {
      client: api.client,
      permissions: grantedPermissions([PERMISSION.leaveRead]),
    });
    expect(await screen.findByText('حسب سنة الشركة: من تاريخ التعيين.')).toBeInTheDocument();
    expect(screen.queryByText('لا تتغير سنة الرصيد لموظف ليس على رأس العمل.')).toBeNull();
  });

  it('reads why February stops at 28 with the day list, and only in February', async () => {
    const api = mockApi();
    const { user } = renderScreen(<EmployeeBalanceYearPanel employee={fileOf(api, 1)} />, { client: api.client });
    await user.click(await screen.findByRole('button', { name: 'تغيير سنة الرصيد' }));
    const dialog = await screen.findByRole('dialog');
    await user.click(within(dialog).getByRole('radio', { name: 'من يوم محدد كل سنة' }));
    const [day, month] = within(dialog).getAllByRole('combobox') as [HTMLElement, HTMLElement];
    expect(day).not.toHaveAccessibleDescription();
    await user.selectOptions(month, '2');
    const note = within(dialog).getByText(/28/, { selector: 'p' });
    expect(day).toHaveAccessibleDescription(note.textContent!);
    expect(within(day).getAllByRole('option')).toHaveLength(28);
  });

  it('a file without a balance year does not repeat the heading as the title of the empty state', async () => {
    const api = mockApi();
    const missing = createMockApiClient([
      http.get('*/v1/leave/employees/:id/balance-year', () =>
        HttpResponse.json({ error: { code: 'NOT_FOUND', message: 'NOT_FOUND', request_id: null, details: [] } }, { status: 404 }),
      ),
    ]);
    renderScreen(<EmployeeBalanceYearPanel employee={fileOf(api, 1)} />, { client: missing });
    expect(await screen.findByText('سنة الرصيد غير متاحة لهذا الموظف.')).toBeInTheDocument();
    expect(screen.getByText('لا توجد سنة رصيد')).toBeInTheDocument();
    expect(screen.getAllByText('سنة رصيد الإجازة')).toHaveLength(1);
  });
});
