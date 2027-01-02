import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createBalanceYearDb, createBalanceYearHandlers, yearEndLine } from '@/mocks/leaveBalanceYearHandlers';
import { createEntitlementDb, createEntitlementHandlers } from '@/mocks/leaveEntitlementHandlers';
import { createLeaveDb, createLeaveHandlers } from '@/mocks/leaveHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPeopleDb } from '@/mocks/peopleData';
import { renderScreen } from '@/test/fakeApi';
import { EmployeeBalanceYearPanel } from './EmployeeBalanceYearPanel';
import type { EntitlementEmployee } from './EmployeeEntitlementPanel';
import { EmployeeLeaveTab } from './EmployeeLeaveTab';

vi.setConfig({ testTimeout: 30_000 });

function mockApi(before: Parameters<typeof createMockApiClient>[0] = []) {
  const people = createPeopleDb({ count: 4 });
  const person = people.employees[1]!;
  person.hire_date = '2024-09-15';
  const db = createBalanceYearDb({ employees: people.employees, today: '2027-05-10' });
  db.lines.set(person.id, [yearEndLine('2025-09-15', 12, 'CARRY_ALL'), yearEndLine('2026-09-15', 34, 'CARRY_UP_TO', 30)]);
  const client = createMockApiClient([
    ...before,
    ...createLeaveHandlers(createLeaveDb({ employees: people.employees, withRequests: false })),
    ...createEntitlementHandlers(createEntitlementDb({ employees: people.employees })),
    ...createBalanceYearHandlers(db),
  ]);
  const file: EntitlementEmployee = { id: person.id, name: person.full_name_en, hireDate: person.hire_date, endDate: null, active: true, self: false };
  return { client, db, person, file };
}

type User = ReturnType<typeof renderScreen>['user'];
async function open(user: User, index = 0) {
  await user.click((await screen.findAllByRole('button', { name: /^Correct the year end of/ }))[index]!);
  return within(await screen.findByRole('dialog'));
}
async function fill(user: User, dialog: Awaited<ReturnType<typeof open>>, days: string, reason: string) {
  const box = dialog.getByRole('textbox', { name: /Days that lapse/ });
  await user.clear(box);
  await user.type(box, days);
  await user.type(dialog.getByRole('textbox', { name: /Reason for the correction/ }), reason);
}

describe('Correct a written year end (T-0252)', () => {
  it('writes a correction, keeps the line and shows what stands now', async () => {
    const api = mockApi();
    const { user } = renderScreen(<EmployeeBalanceYearPanel employee={api.file} />, { client: api.client, locale: 'en' });
    const dialog = await open(user);
    expect(dialog.getByRole('textbox', { name: /Days that lapse/ })).toHaveValue('4');
    expect(dialog.queryByText(/The later year end on/)).toBeNull();
    expect(dialog.queryByText(/final settlement/)).toBeNull();
    await fill(user, dialog, '1.5', 'Agreed in writing');
    expect(dialog.getByText('32.5 days')).toBeInTheDocument();
    await user.click(dialog.getByRole('button', { name: 'Save the correction' }));

    expect(await screen.findByText(/^Year end on .+ corrected\. Carried: 32\.5 days, lapsed: 1\.5 days\.$/)).toBeInTheDocument();
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(api.db.corrected).toEqual([{ leave_type_code: 'ANNUAL', year_end: '2026-09-15', lapsed_x100: 150, reason: 'Agreed in writing' }]);
    const row = within(screen.getByRole('table', { name: 'Year-end history' })).getAllByRole('row')[1]!;
    expect(row).toHaveTextContent(/34 days.*32\.5 days.*First recorded: 30 days.*1\.5 days.*First recorded: 4 days/);
    expect(within(screen.getByRole('list', { name: 'Corrections, newest first' })).getByRole('listitem')).toHaveTextContent(/Corrected by .+Lapsed: 1\.5 days, carried: 32\.5 days\. .*Agreed in writing/);
  });

  it('says that a later year end is not worked out again', async () => {
    const api = mockApi();
    const { user } = renderScreen(<EmployeeBalanceYearPanel employee={api.file} />, { client: api.client, locale: 'en' });
    expect((await open(user, 1)).getByText(/^The later year end on .*2026.* is already recorded/)).toBeInTheDocument();
  });

  it('states no carried days on a later line once an earlier one is corrected', async () => {
    const api = mockApi();
    // 12 of the 34 came from the year before; all 34 were reset.
    api.db.lines.set(api.person.id, [yearEndLine('2025-09-15', 12, 'CARRY_ALL'), yearEndLine('2026-09-15', 34, 'RESET')]);
    const { user } = renderScreen(<EmployeeBalanceYearPanel employee={api.file} />, { client: api.client, locale: 'en' });
    const first = await open(user, 1);
    await fill(user, first, '12', 'Carried by mistake');
    await user.click(first.getByRole('button', { name: 'Save the correction' }));
    expect(await screen.findByText(/corrected\. Carried: 0 days, lapsed: 12 days\.$/)).toBeInTheDocument();
    const note = /^The balance and the carried days of this line were recorded before the year end on .*2025.* was corrected/;
    expect(screen.getAllByText(note)).toHaveLength(1);
    const later = screen.getAllByRole('row')[1]!;
    expect(within(later).getByText('Changed by the earlier correction')).toBeInTheDocument();
    expect(later).toHaveTextContent(/34 days/);

    const second = await open(user, 0);
    expect(second.getByText(note)).toBeInTheDocument();
    await fill(user, second, '22', 'After the year before');
    expect(second.queryByText(/Carried/)).toBeNull();
    expect(second.queryByText('12 days')).toBeNull();
    await user.click(second.getByRole('button', { name: 'Save the correction' }));
    const saved = await screen.findByText(/corrected\. Lapsed: 22 days\. Check the employee's balance/);
    expect(saved).not.toHaveTextContent(/Carried/);
    expect(within(screen.getAllByRole('list', { name: 'Corrections, newest first' })[0]!).getByRole('listitem')).not.toHaveTextContent(/, carried: /);
  });

  it('says after the service ended that a paid settlement does not change', async () => {
    const api = mockApi();
    const { user } = renderScreen(<EmployeeBalanceYearPanel employee={{ ...api.file, active: false, endDate: '2027-04-30' }} />, { client: api.client, locale: 'en' });
    expect((await open(user)).getByText(/final settlement is already paid, the correction changes the balance and not the amount paid/)).toBeInTheDocument();
  });

  it('sends nothing wrong, and says refusals of the server in words', async () => {
    const api = mockApi();
    const { user } = renderScreen(<EmployeeBalanceYearPanel employee={api.file} />, { client: api.client, locale: 'en' });
    const dialog = await open(user);
    await user.click(dialog.getByRole('button', { name: 'Save the correction' }));
    expect(dialog.getByText('This is the number that counts now; type the right one.')).toBeInTheDocument();
    expect(dialog.getByText('Type a reason of 3 to 300 characters.')).toBeInTheDocument();
    expect(api.db.corrected).toEqual([]);

    api.db.me = api.person.id;
    await fill(user, dialog, '0', 'Agreed');
    await user.click(dialog.getByRole('button', { name: 'Save the correction' }));
    expect(await dialog.findByRole('alert')).toHaveTextContent("You can't correct a year end of your own balance");
  });

  it('a lost answer is looked for, and the correction is not written twice', async () => {
    let lose = true;
    let readable = false;
    const api = mockApi([
      http.post('*/v1/leave/employees/:id/year-end-corrections', async ({ request }) => {
        if (!lose) return undefined;
        lose = false;
        const body = (await request.json()) as { lapsed_x100: number; reason: string };
        const lines = api.db.lines.get(api.person.id)!;
        api.db.lines.set(
          api.person.id,
          lines.map((line) =>
            line.year_end === '2026-09-15'
              ? {
                  ...line,
                  corrections: [
                    { lapsed_x100: body.lapsed_x100, kept_x100: 3400 - body.lapsed_x100, reason: body.reason, corrected_by_membership_id: 'hr', leave_request_id: null, corrected_at: '2027-05-10T09:00:00Z' },
                  ],
                }
              : line,
          ),
        );
        return HttpResponse.error();
      }),
      http.get('*/v1/leave/employees/:id/balance-year', () => (lose || readable ? undefined : HttpResponse.error())),
    ]);
    const { user } = renderScreen(<EmployeeBalanceYearPanel employee={api.file} />, { client: api.client, locale: 'en' });
    const dialog = await open(user);
    await fill(user, dialog, '0', 'Agreed');
    await user.click(dialog.getByRole('button', { name: 'Save the correction' }));
    expect(await dialog.findByRole('alert')).toHaveTextContent(/we don't know whether the correction was saved/);
    readable = true;
    await user.click(dialog.getByRole('button', { name: 'Save the correction' }));
    expect(await screen.findByText(/corrected\. Carried: 34 days, lapsed: None\./)).toBeInTheDocument();
    expect(api.db.corrected).toEqual([]);
    expect(api.db.lines.get(api.person.id)!.flatMap((line) => line.corrections)).toHaveLength(1);
  });

  it('offers no correction to a reader, on his own file, or where nothing was held; but after the service ended', async () => {
    const api = mockApi();
    const offers = () => screen.queryAllByRole('button', { name: /^تصحيح نهاية سنة/ }).length;
    const reader = renderScreen(<EmployeeBalanceYearPanel employee={api.file} />, { client: api.client, permissions: grantedPermissions([PERMISSION.leaveRead]) });
    await screen.findByRole('table');
    expect(offers()).toBe(0);
    reader.unmount();
    const own = renderScreen(<EmployeeBalanceYearPanel employee={{ ...api.file, self: true }} />, { client: api.client });
    await screen.findByRole('table');
    expect(offers()).toBe(0);
    own.unmount();
    api.db.lines.set(api.person.id, [yearEndLine('2025-09-15', 0, 'CARRY_ALL'), yearEndLine('2026-09-15', 34, 'RESET')]);
    renderScreen(<EmployeeBalanceYearPanel employee={{ ...api.file, active: false }} />, { client: api.client });
    await screen.findByRole('table');
    expect(offers()).toBe(1);
    expect(screen.getByText('لا رصيد يُصحَّح')).toBeInTheDocument();
  });

  it('names an automatic correction and a request that still waits', async () => {
    const api = mockApi();
    api.db.lines.set(api.person.id, [
      {
        ...yearEndLine('2026-09-15', 34, 'RESET'),
        pending_request_before: true,
        corrections: [{ lapsed_x100: 3000, kept_x100: 400, reason: 'LATE_APPROVAL', corrected_by_membership_id: null, leave_request_id: 'r', corrected_at: '2026-10-01T09:00:00Z' }],
      },
    ]);
    renderScreen(<EmployeeBalanceYearPanel employee={api.file} />, { client: api.client, locale: 'en' });
    expect(await screen.findByText(/^Automatic correction on .+Lapsed: 30 days, carried: 4 days\.$/)).toBeInTheDocument();
    expect(screen.queryByText(/LATE_APPROVAL/)).toBeNull();
    expect(screen.getByText(/starts before this year end is still waiting/)).toBeInTheDocument();
  });

  it('reads the balance cards of the file again after a correction', async () => {
    let reads = 0;
    const api = mockApi([
      http.get('*/v1/leave/employees/:id/balances', () => {
        reads += 1;
        return undefined;
      }),
    ]);
    const { user } = renderScreen(<EmployeeLeaveTab employee={api.file} />, { client: api.client, locale: 'en' });
    const dialog = await open(user);
    const before = reads;
    await fill(user, dialog, '0', 'Agreed');
    await user.click(dialog.getByRole('button', { name: 'Save the correction' }));
    await screen.findByText(/corrected\. Carried: 34 days/);
    await waitFor(() => expect(reads).toBe(before + 1));
  });
});
