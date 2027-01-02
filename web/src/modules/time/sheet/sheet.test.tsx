import { addDays } from '@datropix/date-utils';
import { act, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ROUTES } from '@/app/pages';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import type { SheetDb } from '@/mocks/sheetHandlers';
import { storeOvertimeRequest } from '@/mocks/overtimeRequestHandlers';
import { storeShortAbsence } from '@/mocks/shortAbsenceHandlers';
import { shiftMonth } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { saudiDateOf, toSaudiInstant } from '../timeModel';
import { sheetApi } from './sheetApi';
import { SheetPage } from './SheetPage';
import { DAYS, ENTITY, HR, MANAGER, MONTH, type Setup, open, setUp } from './sheetTestKit';

const setWide = (wide: boolean) =>
  vi.spyOn(window, 'matchMedia').mockImplementation(
    (query) =>
      ({ matches: wide, media: query, addEventListener: () => undefined, removeEventListener: () => undefined }) as unknown as MediaQueryList,
  );
const rowOf = (name: string) => screen.getAllByRole('listitem').filter((item) => item.dataset.row !== undefined && within(item).queryByText(name));
const decisions = (setup: Setup) => setup.seen.filter((call) => call.method === 'POST' && call.path.endsWith('/decisions'));

beforeEach(() => {
  window.localStorage.clear();
  window.history.replaceState(null, '', `/time/sheet?entity=${ENTITY}&month=${MONTH}`);
});
afterEach(() => {
  vi.restoreAllMocks();
});

describe('the page', () => {
  it('says in plain words that the pay run takes its numbers from here', async () => {
    const setup = setUp();
    setup.drop(1, DAYS[2]!);
    await open(setup);
    expect(screen.getByRole('heading', { level: 1, name: 'Monthly attendance sheet' })).toBeInTheDocument();
    expect(screen.getByText(/^The pay run takes its attendance numbers from this sheet once it is confirmed: an excused absence is not deducted/)).toBeInTheDocument();
    const steps = within(screen.getByRole('list', { name: 'Steps of the month' })).getAllByRole('listitem');
    expect(steps.map((step) => step.textContent)).toEqual([
      expect.stringContaining('Current step'),
      expect.stringContaining('Next step'),
      expect.stringContaining('Calculate payroll from the sheet Next step'),
    ]);
    expect(screen.getAllByText('1 row needs a decision')).toHaveLength(1);
    expect(screen.getByText('4 employees')).toBeInTheDocument();
  });

  it('tells HR not to enter accepted overtime again, and a manager only where pay comes from', async () => {
    const first = await open(setUp());
    expect(screen.getByText(/^Do not enter overtime you accept here in the pay run too/)).toBeInTheDocument();
    // HR of attendance without access to payroll gets no link that would refuse him.
    expect(screen.queryByRole('link', { name: 'Open the payroll runs' })).not.toBeInTheDocument();
    first.unmount();
    const second = await open(setUp(), { permissions: grantedPermissions([PERMISSION.timeAttendanceRead, PERMISSION.timeSheetManage, PERMISSION.payrollRunRead]) });
    expect(screen.getByRole('link', { name: 'Open the payroll runs' })).toHaveAttribute('href', '/payroll/runs');
    second.unmount();
    await open(setUp(), { permissions: MANAGER });
    expect(screen.getByText(/^The pay run takes its attendance numbers from this sheet/)).toBeInTheDocument();
    expect(screen.queryByText(/^Do not enter overtime/)).not.toBeInTheDocument();
  });

  it.each([
    ['LIVE', /attendance as it is at calculation time, so it does not take its numbers from this sheet/, /An absence you excuse is still deducted there/],
    ['NONE', /attendance does not affect pay, so your decisions on the days of this sheet change no pay/, /^Add overtime you want to pay to the pay run yourself/],
  ] as const)('a company that chose %s reads that the sheet changes no pay, and what to enter itself (T-0149)', async (source, truth, todo) => {
    const setup = setUp();
    setup.sheet.policy.attendance_source = source;
    await open(setup);
    expect(screen.getByText(truth)).toBeInTheDocument();
    expect(screen.getByText(todo)).toBeInTheDocument();
    expect(screen.getByRole('list', { name: 'Steps of the month' })).toHaveTextContent('The run does not take attendance from the sheet');
  });

  it('a run that was sent: the page does not claim which numbers it used', async () => {
    const setup = setUp();
    setup.sheet.payRuns.set(`${ENTITY}|${MONTH}`, 'LOCKED');
    await open(setup);
    expect(screen.getByText(/was already sent, so nothing on this sheet changes its numbers/)).toBeInTheDocument();
    expect(screen.queryByText(/^Do not enter overtime/)).not.toBeInTheDocument();
  });

  it('reads in Arabic', async () => {
    const setup = setUp();
    setup.drop(1, DAYS[2]!);
    await open(setup, { locale: 'ar' });
    expect(screen.getByRole('heading', { level: 1, name: 'كشف الحضور الشهري' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'يحتاج قرارك (1)' })).toHaveAttribute('aria-expanded', 'true');
    expect(await screen.findByRole('button', { name: /^تأكيد الغياب: / })).toHaveTextContent('تأكيد الغياب');
    expect(screen.getByText('سطر واحد يحتاج قرارًا')).toBeInTheDocument();
  });

  it('the old summary address leads to the sheet of the same month', async () => {
    window.history.replaceState(null, '', `/time/summary?month=${MONTH}`);
    const Old = ROUTES['/time/summary']!;
    renderScreen(<Old />, { client: setUp().client });
    await waitFor(() => expect(window.location.pathname + window.location.search).toBe(`/time/sheet?month=${MONTH}`));
  });

  it('opens on last month, and on this month once last month is confirmed', async () => {
    window.history.replaceState(null, '', `/time/sheet?entity=${ENTITY}`);
    const heading = (month: string) =>
      new Intl.DateTimeFormat('en', { month: 'long', year: 'numeric', timeZone: 'UTC' }).format(new Date(`${month}-01T00:00:00Z`));
    const first = await open(setUp());
    expect(screen.getByRole('heading', { level: 2, name: heading(MONTH) })).toBeInTheDocument();
    first.unmount();
    window.history.replaceState(null, '', `/time/sheet?entity=${ENTITY}`);
    const last = await sheetApi.get(setUp().client, { entity: ENTITY, month: MONTH, group: null });
    const confirmed = http.get(`*/v1/time/sheets/:entity/${MONTH}`, () => HttpResponse.json({ ...last.data!, status: 'CONFIRMED' }));
    await open(setUp({ extra: [confirmed] }));
    expect(await screen.findByRole('heading', { level: 2, name: heading(shiftMonth(MONTH, 1)) })).toBeInTheDocument();
  });

  it('sends someone who reaches only himself to his own record', async () => {
    const setup = setUp({
      extra: [http.get('*/v1/time/sheets/:entity/:month', () => HttpResponse.json({ error: { code: 'FORBIDDEN', message: '', request_id: null, details: [] } }, { status: 403 }))],
    });
    renderScreen(<SheetPage />, { client: setup.client });
    await waitFor(() => expect(window.location.pathname + window.location.search).toBe(`/time/attendance?month=${MONTH}`));
  });

  it('shows no absences when the month has no punch at all, only the way to import them', async () => {
    const setup = setUp({ punches: false });
    await open(setup);
    expect(screen.getByRole('heading', { name: 'There are no punches in this month' })).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Import punches' })).toHaveAttribute('href', '/time/punches');
    expect(screen.queryByRole('button', { name: /Confirm absence/ })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^Needs your decision/ })).not.toBeInTheDocument();
  });

  it('shows the error of the sheet and reads it again on request', async () => {
    let calls = 0;
    const setup = setUp({
      extra: [
        http.get('*/v1/time/sheets/:entity/:month', () => {
          calls += 1;
          return calls === 1 ? HttpResponse.json({ error: { code: 'INTERNAL', message: '', request_id: null, details: [] } }, { status: 500 }) : undefined;
        }),
      ],
    });
    const { user } = renderScreen(<SheetPage />, { client: setup.client, permissions: HR, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: /try again|retry/i }));
    expect(await screen.findByText('Nothing needs your decision.')).toBeInTheDocument();
  });
});

describe('one decision', () => {
  it('confirms an absence, moves the focus to the next row, and takes it back', async () => {
    const setup = setUp();
    setup.drop(1, DAYS[2]!);
    setup.drop(2, DAYS[3]!);
    const { user } = await open(setup);
    const main = await screen.findAllByRole('button', { name: /^Confirm absence: / });
    expect(main).toHaveLength(2);
    await user.click(main[0]!);

    expect(await screen.findByText(new RegExp(`^Saved: Absence confirmed · ${setup.name(1)}`))).toBeInTheDocument();
    expect(rowOf(setup.name(1))).toHaveLength(0);
    await waitFor(() => expect(screen.getByRole('button', { name: /^Confirm absence: / })).toHaveFocus());
    expect(await screen.findByText('1 row needs a decision')).toBeInTheDocument();
    expect(screen.queryByText('The sheet data changed')).not.toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'Undo' }));
    expect(await screen.findByText('Undone. The row is back in the list.')).toBeInTheDocument();
    await waitFor(() => expect(rowOf(setup.name(1))).toHaveLength(1));
  });

  it('keeps the row and the choice visible when the day changed meanwhile', async () => {
    const setup = setUp();
    setup.drop(1, DAYS[2]!, 'OUT');
    const { user } = await open(setup);
    await screen.findByText('Missing punch · In 08:00');
    // Somebody corrects the check-in between reading and deciding.
    setup.time.punches.find((row) => row.employee_id === setup.people.employees[1]!.id && saudiDateOf(row.punched_at) === DAYS[2])!.punched_at =
      new Date(toSaudiInstant(DAYS[2]!, '08:07')).toISOString();
    await user.click(screen.getByRole('button', { name: /^Other options: / }));
    await user.click(await screen.findByRole('menuitem', { name: 'Keep the day as it is' }));

    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent('The day changed after you opened the page. You chose: Keep the day as it is.');
    expect(screen.getByText('Missing punch · In 08:07')).toBeInTheDocument();
    // The same choice on the new facts is saved.
    await user.click(screen.getByRole('button', { name: /^Other options: / }));
    await user.click(await screen.findByRole('menuitem', { name: 'Keep the day as it is' }));
    expect(await screen.findByText(/^Saved: Day kept as it is/)).toBeInTheDocument();
    expect(setup.sheet.decisions).toHaveLength(1);
  });

  it('settles a missing punch as not worked only with a reason, after saying what it costs', async () => {
    const setup = setUp();
    setup.drop(1, DAYS[2]!, 'OUT');
    const { user } = await open(setup);
    await user.click(await screen.findByRole('button', { name: /^Other options: / }));
    await user.click(await screen.findByRole('menuitem', { name: 'Did not work this day' }));
    const dialog = within(await screen.findByRole('dialog', { name: /^Did not work this day: / }));
    expect(dialog.getByText(/the wage of this day is deducted/)).toBeInTheDocument();
    await user.click(dialog.getByRole('button', { name: 'Did not work this day' }));
    expect(dialog.getByText('Write the reason.')).toBeInTheDocument();
    await user.type(dialog.getByLabelText(/Reason/), 'Left after an hour{Enter}');
    expect(await screen.findByText(/^Saved: Day not worked/)).toBeInTheDocument();
    expect(setup.sheet.decisions[0]).toMatchObject({ decision: 'NOT_WORKED', reason: 'Left after an hour' });
  });

  it('asks for the reason of an excuse and keeps it when the day changed while the dialog was open', async () => {
    const setup = setUp();
    setup.punch(1, DAYS[2]!, '20:00', 'OUT');
    const { user } = await open(setup);
    await user.click(await screen.findByRole('button', { name: /^Other options: / }));
    await user.click(await screen.findByRole('menuitem', { name: 'Refuse the hours' }));
    const dialog = await screen.findByRole('dialog', { name: new RegExp(`^Refuse the hours: ${setup.name(1)}`) });
    expect(within(dialog).getByText(/If these hours were worked on assignment/)).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'Refuse the hours' }));
    expect(within(dialog).getByText('Write the reason.')).toBeInTheDocument();
    expect(decisions(setup)).toHaveLength(0);

    setup.punch(1, DAYS[2]!, '21:00', 'OUT');
    await user.type(within(dialog).getByLabelText(/Reason/), 'Not assigned{Enter}');
    expect(await within(dialog).findByText(/This day changed after you opened it\. It now reads: Overtime 4 hours/)).toBeInTheDocument();
    expect(within(dialog).getByLabelText(/Reason/)).toHaveValue('Not assigned');
    await user.click(within(dialog).getByRole('button', { name: 'Refuse the hours' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    expect(setup.sheet.decisions[0]).toMatchObject({ decision: 'REFUSED', reason: 'Not assigned' });
  });

  it('accepts only a part of the overtime, never more than computed', async () => {
    const setup = setUp();
    setup.punch(1, DAYS[2]!, '19:00', 'OUT');
    const { user } = await open(setup);
    await user.click(await screen.findByRole('button', { name: /^Other options: / }));
    await user.click(await screen.findByRole('menuitem', { name: 'Accept part' }));
    const dialog = await screen.findByRole('dialog');
    await user.type(within(dialog).getByLabelText(/Accepted minutes/), '121');
    await user.type(within(dialog).getByLabelText(/Reason/), 'Break');
    await user.click(within(dialog).getByRole('button', { name: 'Accept part' }));
    expect(within(dialog).getByText('Enter a whole number from 1 to the computed minutes.')).toBeInTheDocument();
    await user.clear(within(dialog).getByLabelText(/Accepted minutes/));
    await user.type(within(dialog).getByLabelText(/Accepted minutes/), '٩٠');
    await user.click(within(dialog).getByRole('button', { name: 'Accept part' }));
    expect(await screen.findByText(/^Saved: Accepted 1 hour 30 minutes/)).toBeInTheDocument();
    expect(setup.sheet.decisions[0]).toMatchObject({ accepted: 90, reason: 'Break' });
  });

  it('adds the missing time as a punch with the reason, and the day is judged again', async () => {
    const setup = setUp();
    setup.drop(1, DAYS[2]!, 'OUT');
    const { user } = await open(setup);
    await user.click(await screen.findByRole('button', { name: /^Add the missing time: / }));
    const dialog = await screen.findByRole('dialog');
    expect(within(dialog).getByLabelText('Check-in time')).toHaveValue('08:00');
    expect(within(dialog).getByLabelText('Check-in time')).toHaveAttribute('readonly');
    await user.type(within(dialog).getByLabelText(/Check-out time/), '17:00');
    await user.type(within(dialog).getByLabelText(/Reason/), 'Device was off');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await screen.findByText(/^The time is added and the day is judged again/)).toBeInTheDocument();
    expect(await screen.findByText('Nothing needs your decision.')).toBeInTheDocument();
    expect(setup.seen.find((call) => call.method === 'POST' && call.path === '/v1/time/punches')!.body).toEqual({
      employee_id: setup.people.employees[1]!.id,
      punched_at: `${DAYS[2]}T17:00:00+03:00`,
      direction: 'OUT',
      note: 'Device was off',
    });
  });

  it('opens the leave form with the person and the day filled in', async () => {
    const setup = setUp();
    setup.drop(1, DAYS[2]!);
    const { user } = await open(setup);
    await user.click(await screen.findByRole('button', { name: /^Other options: / }));
    await user.click(await screen.findByRole('menuitem', { name: 'Record leave for this person' }));
    const dialog = await screen.findByRole('dialog', { name: new RegExp(setup.name(1)) });
    expect(dialog.querySelector('input[name="start_date"]')).toHaveValue(DAYS[2]);
    expect(dialog.querySelector('input[name="end_date"]')).toHaveValue(DAYS[2]);
  });

  it.each([
    // Mock people alternate: employee 2 is a man, employee 1 a woman.
    { who: 2, offered: /Paternity leave/, hidden: [/Maternity leave/, /Iddah/] },
    { who: 1, offered: /Maternity leave/, hidden: [/Paternity leave/] },
  ])('offers only the types employee $who may take (u645-12)', async ({ who, offered, hidden }) => {
    const setup = setUp();
    setup.drop(who, DAYS[2]!);
    const { user } = await open(setup);
    await user.click(await screen.findByRole('button', { name: /^Other options: / }));
    await user.click(await screen.findByRole('menuitem', { name: 'Record leave for this person' }));
    const dialog = await screen.findByRole('dialog', { name: new RegExp(setup.name(who)) });
    expect(within(dialog).getByRole('option', { name: offered })).toBeInTheDocument();
    for (const name of hidden) expect(within(dialog).queryByRole('option', { name })).toBeNull();
  });

  it('offers nothing on the own record and says who decides it', async () => {
    const setup = setUp();
    setup.drop(0, DAYS[2]!);
    const { user } = await open(setup);
    expect(await screen.findByText('This is your own record. A colleague with access or the account owner decides it.')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^Confirm absence: / })).not.toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Absence without leave (1)' }));
    await screen.findByText('Showing 1 of 1');
    expect(screen.getByRole('checkbox')).toBeDisabled();
    expect(screen.queryByRole('checkbox', { name: 'Select all rows shown' })).not.toBeInTheDocument();
  });

  it('lets the account owner decide his own row, and says whose decision it was', async () => {
    const setup = setUp({ owner: true });
    setup.drop(0, DAYS[2]!);
    const { user } = await open(setup);
    expect(await screen.findByText(/^This is your own record\. You may decide it as the account owner/)).toBeInTheDocument();
    await user.click(await screen.findByRole('button', { name: /^Confirm absence: / }));
    expect(await screen.findByText('Nothing needs your decision.')).toBeInTheDocument();
    await user.selectOptions(screen.getAllByRole('combobox', { name: 'Status' })[0]!, 'DECIDED');
    expect(await screen.findByText(new RegExp(`^The account owner's decision on his own record: ${setup.name(0)}, `))).toBeInTheDocument();
  });

  it('offers no decision to someone who may only look', async () => {
    const setup = setUp();
    setup.drop(1, DAYS[2]!);
    await open(setup, { permissions: grantedPermissions([PERMISSION.companyRead, PERMISSION.timeAttendanceRead]) });
    expect(screen.getByText('You can view only. Deciding needs access to manage the sheet.')).toBeInTheDocument();
    await waitFor(() => expect(rowOf(setup.name(1))).toHaveLength(1));
    expect(screen.queryByRole('button', { name: /^(Confirm absence|Other options)/ })).not.toBeInTheDocument();
  });
});

describe('several rows at once', () => {
  it('shows a summary first, then the result of each row; a refused row stays ticked with its reason', async () => {
    const setup = setUp();
    setup.drop(1, DAYS[2]!);
    setup.drop(2, DAYS[3]!);
    setup.drop(4, DAYS[4]!);
    const { user } = await open(setup);
    await user.click(await screen.findByRole('button', { name: 'Absence without leave (3)' }));
    await user.click(await screen.findByRole('checkbox', { name: 'Select all rows shown' }));
    expect(screen.getByText('3 selected')).toBeInTheDocument();
    await user.click(within(screen.getByRole('group', { name: 'Actions on the selected rows' })).getByRole('button', { name: 'Confirm absence' }));
    const dialog = await screen.findByRole('dialog', { name: 'Confirm absence: 3 rows' });
    expect(within(dialog).getByText('Confirm absence: 3 days, 3 employees.')).toBeInTheDocument();
    expect(within(dialog).getByText('The pay run takes its attendance numbers from this sheet once it is confirmed.')).toBeInTheDocument();

    // One of them punches outside the allowed time meanwhile: his day is another one now.
    setup.punch(2, DAYS[3]!, '12:00', 'IN');
    await user.click(within(dialog).getByRole('button', { name: 'Confirm absence' }));
    expect(await screen.findByText(/^Saved 2, not saved 1\./)).toBeInTheDocument();
    expect(decisions(setup)).toHaveLength(1);
    expect(setup.sheet.decisions).toHaveLength(2);

    await user.click(screen.getByRole('button', { name: 'Undo' }));
    expect(await screen.findByText('Undone. The row is back in the list.')).toBeInTheDocument();
    expect(setup.sheet.decisions.every((row) => row.ended)).toBe(true);
  });

  it('keeps a row refused for another reason ticked, with the reason on it', async () => {
    const setup = setUp();
    setup.drop(1, DAYS[2]!);
    setup.drop(2, DAYS[3]!);
    const { user } = await open(setup);
    await user.click(await screen.findByRole('button', { name: 'Absence without leave (2)' }));
    await user.click(await screen.findByRole('checkbox', { name: 'Select all rows shown' }));
    // The second person moves out of reach between reading and saving.
    setup.sheet.time.employees = setup.sheet.time.employees.filter((row) => row.id !== setup.people.employees[2]!.id);
    await user.click(within(screen.getByRole('group', { name: 'Actions on the selected rows' })).getByRole('button', { name: 'Confirm absence' }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Confirm absence' }));
    expect(await screen.findByText(/^Saved 1, not saved 1\./)).toBeInTheDocument();
  });

  it('asks a second time for a day on which the device may have been down', async () => {
    const setup = setUp();
    [0, 1, 2, 4].forEach((employee) => setup.drop(employee, DAYS[2]!));
    const { user } = await open(setup);
    expect(screen.getByText(/More than half of the employees have no punches on/)).toBeInTheDocument();
    await user.click(await screen.findByRole('button', { name: 'Absence without leave (4)' }));
    await user.click(await screen.findByRole('checkbox', { name: 'Select all rows shown' }));
    expect(screen.getByText('3 selected')).toBeInTheDocument();
    await user.click(within(screen.getByRole('group', { name: 'Actions on the selected rows' })).getByRole('button', { name: 'Confirm absence' }));
    const dialog = await screen.findByRole('dialog');
    await user.click(within(dialog).getByRole('button', { name: 'Confirm absence' }));
    expect(await within(dialog).findByRole('alert')).toHaveTextContent('Make sure the employees really did not attend.');
    expect(decisions(setup)).toHaveLength(0);
    await user.click(within(dialog).getByRole('button', { name: 'Yes, confirm absence' }));
    expect(await screen.findByText('Saved 3')).toBeInTheDocument();
  });

  it('pages a large month and never sends more than 200 rows', async () => {
    const setup = setUp({ count: 90 });
    const inEntity = setup.people.employees.map((row, i) => ({ row, i })).filter(({ row, i }) => row.legal_entity_id === ENTITY && row.hire_date <= DAYS[2]! && (row.end_date ?? '9') > DAYS[6]! && i > 0);
    DAYS.slice(2, 7).forEach((date) => inEntity.forEach(({ i }) => setup.drop(i, date, 'OUT')));
    const total = inEntity.length * 5;
    expect(total).toBeGreaterThan(200);
    const { user } = await open(setup);
    expect(await screen.findByText(`Showing 50 of ${total}`)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: `Missing punch (${total})` }));
    await user.click(await screen.findByRole('checkbox', { name: 'Select all rows shown' }));
    await user.click(screen.getByRole('button', { name: 'Select the first 200' }));
    expect(await screen.findByText('200 selected')).toBeInTheDocument();
    await user.click(within(screen.getByRole('group', { name: 'Actions on the selected rows' })).getByRole('button', { name: 'Keep the day as it is' }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Keep the day as it is' }));
    expect(await screen.findByText('Saved 200')).toBeInTheDocument();
    expect((decisions(setup)[0]!.body as { decisions: unknown[] }).decisions).toHaveLength(200);
  }, 60_000);
});

describe('a person exempt from attendance deductions (T-0284)', () => {
  it('nothing waits for a decision; his late day says that nothing is deducted, and cannot be waived', async () => {
    const setup = setUp();
    setup.time.deductionExempt = (id) => id === setup.people.employees[1]!.id;
    setup.drop(1, DAYS[2]!);
    setup.drop(1, DAYS[3]!, 'IN');
    setup.punch(1, DAYS[3]!, '08:35', 'IN');
    const { user } = await open(setup);
    expect(screen.queryByText('1 row needs a decision')).toBeNull();
    await user.click(screen.getByRole('button', { name: 'Settled by company policy (1)' }));
    expect(await screen.findByText('Nothing is deducted for attendance: exempt from attendance deductions on this day.')).toBeInTheDocument();
    expect(screen.queryByText(/^Effect by policy/)).toBeNull();
    expect(screen.queryByRole('button', { name: /^Waive/ })).toBeNull();
  });
});

describe('company policy', () => {
  it('says what policy does with a late day and waives it with a reason', async () => {
    const setup = setUp();
    setup.drop(1, DAYS[2]!, 'IN');
    setup.punch(1, DAYS[2]!, '08:35', 'IN');
    const { user } = await open(setup);
    expect(screen.getByText(/The company has not set a policy for: early leave · short hours · missing punch\./)).toBeInTheDocument();
    const section = screen.getByRole('button', { name: 'Settled by company policy (1)' });
    expect(section).toHaveAttribute('aria-expanded', 'false');
    await user.click(section);
    expect(await screen.findByText('Effect by policy: Deducted: 35 minutes')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: /^Waive this day: / }));
    const dialog = await screen.findByRole('dialog');
    await user.type(within(dialog).getByLabelText(/Reason/), 'Road closed');
    await user.click(within(dialog).getByRole('button', { name: 'Waive this day' }));
    expect(await screen.findByText('Effect by policy: This day is waived')).toBeInTheDocument();
    expect(screen.getByText('Reason: Road closed')).toBeInTheDocument();
  });
});

describe('all employees and the side panel', () => {
  it('lists everyone with totals, opens a month, leaves him out with a reason and puts him back', async () => {
    setWide(true);
    const setup = setUp();
    setup.drop(1, DAYS[2]!);
    const { user } = await open(setup);
    await user.click(screen.getByRole('button', { name: 'All employees (4)' }));
    const table = await screen.findByRole('table', { name: 'All employees' });
    const row = within(table).getByRole('row', { name: new RegExp(setup.name(1)) });
    expect(within(row).getByText('Needs a decision (1)')).toBeInTheDocument();
    await user.click(within(row).getByRole('button', { name: `Open the month of ${setup.name(1)}` }));

    const panel = await screen.findByRole('dialog', { name: setup.name(1) });
    expect(await within(panel).findByRole('button', { name: /^Confirm absence: / })).toBeInTheDocument();
    await user.click(await within(panel).findByRole('button', { name: 'Leave out of the sheet' }));
    const dialog = await screen.findByRole('dialog', { name: `Leave ${setup.name(1)} out of the sheet` });
    expect(within(dialog).getByText(/^The salary is paid with no effect from attendance/)).toBeInTheDocument();
    expect(within(dialog).queryByText(/changes no pay/)).toBeNull();
    await user.type(within(dialog).getByLabelText(/Reason/), 'File is late');
    await user.click(within(dialog).getByRole('button', { name: 'Leave out of the sheet' }));
    expect(await within(panel).findByText('Left out of the sheet. Reason: File is late')).toBeInTheDocument();
    expect(within(panel).queryByRole('button', { name: /^Confirm absence: / })).not.toBeInTheDocument();
    await user.click(within(panel).getByRole('button', { name: 'Put back on the sheet' }));
    expect(await within(panel).findByRole('button', { name: /^Confirm absence: / })).toBeInTheDocument();
  });

  it('decides a day inside the panel and shows the decision there', async () => {
    const setup = setUp();
    setup.drop(1, DAYS[2]!);
    const { user } = await open(setup);
    await user.click(await screen.findByRole('button', { name: `Open the month of ${setup.name(1)}` }));
    const panel = await screen.findByRole('dialog', { name: setup.name(1) });
    await user.click(await within(panel).findByRole('button', { name: /^Confirm absence: / }));
    expect(await within(panel).findByText('Decision: Absence confirmed')).toBeInTheDocument();
    expect(within(panel).getByRole('button', { name: /^Undo: / })).toBeInTheDocument();
    await user.click(within(panel).getByRole('button', { name: 'Close' }));
    expect(await screen.findByText('Nothing needs your decision.')).toBeInTheDocument();
  });

  it('uses cards at phone width', async () => {
    setWide(false);
    const setup = setUp();
    const { user } = await open(setup);
    await user.click(screen.getByRole('button', { name: 'All employees (4)' }));
    const cards = await screen.findByRole('list', { name: 'All employees' });
    expect(within(cards).getAllByRole('listitem')).toHaveLength(4);
    expect(screen.queryByRole('table')).not.toBeInTheDocument();
  });
});

describe('the manager', () => {
  const denied = http.get('*/v1/tenancy/legal-entities', () =>
    HttpResponse.json({ error: { code: 'FORBIDDEN', message: '', request_id: null, details: [] } }, { status: 403 }),
  );

  it('gives his answer, adds a note, and marks his team as reviewed; he decides nothing', async () => {
    const setup = setUp({ extra: [denied] });
    setup.drop(1, DAYS[2]!);
    const { user } = await open(setup, { permissions: MANAGER });
    expect(screen.getByText('You review your own team. HR makes the final decision.')).toBeInTheDocument();
    const group = await screen.findByRole('group', { name: new RegExp(`^Your answer for ${setup.name(1)}`) });
    expect(screen.queryByRole('button', { name: /^Confirm absence/ })).not.toBeInTheDocument();
    await user.click(within(group).getByRole('button', { name: 'Did not attend' }));
    await waitFor(() => expect(within(group).getByRole('button', { name: 'Did not attend' })).toHaveAttribute('aria-pressed', 'true'));

    await user.click(within(group).getByRole('button', { name: /^Add a note: / }));
    const dialog = await screen.findByRole('dialog');
    await user.type(within(dialog).getByLabelText('Note for HR'), 'Called him');
    await user.click(within(dialog).getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Note: Called him')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'My team is reviewed' }));
    expect(await screen.findByText(/^You finished reviewing your team on/)).toBeInTheDocument();
    expect(decisions(setup)).toHaveLength(0);
  });

  it('finds his only sheet without any permission on the company', async () => {
    window.history.replaceState(null, '', `/time/sheet?month=${MONTH}`);
    const setup = setUp({ extra: [denied], count: 3 });
    await open(setup, { permissions: MANAGER });
    expect(screen.queryByRole('combobox', { name: 'Legal entity' })).not.toBeInTheDocument();
    expect(setup.seen.some((call) => call.path.endsWith('/legal-entities'))).toBe(false);
  });

  it('chooses between several sheets, each with where it stands', async () => {
    window.history.replaceState(null, '', `/time/sheet?month=${MONTH}`);
    const setup = setUp({ extra: [denied] });
    const { user } = renderScreen(<SheetPage />, { client: setup.client, permissions: MANAGER, locale: 'en' });
    expect(await screen.findByRole('heading', { name: 'Choose a sheet' })).toBeInTheDocument();
    const links = screen.getAllByRole('link', { name: /^Open the sheet of / });
    expect(links).toHaveLength(2);
    expect(within(links[0]!.closest('li')!).getByText('Open')).toBeInTheDocument();
    expect(within(links[0]!.closest('li')!).getByText('4 employees')).toBeInTheDocument();
    await user.click(links[0]!);
    expect(await screen.findByRole('list', { name: 'Steps of the month' })).toBeInTheDocument();
    expect(window.location.search).toBe(`?entity=${ENTITY}&month=${MONTH}`);
  });

  it('does not open another sheet in place of one that does not exist in this month', async () => {
    window.history.replaceState(null, '', `/time/sheet?entity=99999999-9999-4999-8999-999999999999&month=${MONTH}`);
    renderScreen(<SheetPage />, { client: setUp({ count: 3 }).client, permissions: MANAGER, locale: 'en' });
    expect(await screen.findByRole('heading', { name: 'Choose a sheet' })).toBeInTheDocument();
  });

  it('says what is missing, and shows his own record, when neither list is his; a known link still opens', async () => {
    window.history.replaceState(null, '', `/time/sheet?month=${MONTH}`);
    const noList = http.get('*/v1/time/sheets', () =>
      HttpResponse.json({ error: { code: 'FORBIDDEN', message: '', request_id: null, details: [] } }, { status: 403 }),
    );
    const setup = setUp({ extra: [denied, noList] });
    const first = renderScreen(<SheetPage />, { client: setup.client, permissions: MANAGER, locale: 'en' });
    expect(await screen.findByRole('heading', { name: 'Your access does not include attendance sheets' })).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Open my attendance record' })).toHaveAttribute('href', '/time/attendance');
    first.unmount();
    window.localStorage.setItem('datropix.time.sheet.entity', ENTITY);
    await open(setup, { permissions: MANAGER });
  });

  it('says that nobody is his in a month without a sheet', async () => {
    const none = http.get('*/v1/time/sheets', () => HttpResponse.json({ items: [] }));
    renderScreen(<SheetPage />, { client: setUp({ extra: [none] }).client, permissions: MANAGER, locale: 'en' });
    expect(await screen.findByRole('heading', { name: 'There is no sheet for you in this month' })).toBeInTheDocument();
  });
});

describe('others working on the same sheet', () => {
  it('says that the data changed and reads it again only when asked', async () => {
    const setup = setUp();
    setup.drop(1, DAYS[2]!);
    const { user } = await open(setup);
    await waitFor(() => expect(rowOf(setup.name(1))).toHaveLength(1));
    setup.drop(2, DAYS[3]!);
    act(() => void document.dispatchEvent(new Event('visibilitychange')));
    expect(await screen.findByText('The sheet data changed')).toBeInTheDocument();
    expect(rowOf(setup.name(2))).toHaveLength(0);
    await user.click(screen.getByRole('button', { name: 'Refresh' }));
    await waitFor(() => expect(rowOf(setup.name(2))).toHaveLength(1));
    expect(screen.queryByText('The sheet data changed')).not.toBeInTheDocument();
  });

  it('a decision made by someone else is shown on the row, not lost', async () => {
    const setup = setUp();
    setup.drop(1, DAYS[2]!);
    const { user } = await open(setup);
    const button = await screen.findByRole('button', { name: /^Confirm absence: / });
    const db: SheetDb = setup.sheet;
    // The mock's facts key; the last part is an approved overtime request ('-' = none, T-0207).
    const facts = ['ABSENCE', 'ABSENT', null, null, 0, 0, 0, 0, '-'].join('/');
    db.decisions.push({
      id: '86000000-0000-4000-8000-0000000000ff', sheet: `${ENTITY}|${MONTH}`, employee: setup.people.employees[1]!.id, date: DAYS[2]!,
      item: 'ABSENCE', facts, decision: 'EXCUSED', accepted: null, reason: 'Ill', at: `${addDays(DAYS[2]!, 1)}T08:00:00Z`, ended: false,
    });
    await user.click(button);
    expect(await screen.findByRole('alert')).toHaveTextContent('It was decided a moment ago.');
    expect(screen.queryByRole('button', { name: /^Confirm absence: / })).not.toBeInTheDocument();
  });
});

describe('short absences on the sheet (T-0207)', () => {
  /** Everybody works 08:00–17:00; this person leaves at `out` with an approval from 15:00 to 17:00. */
  function withAbsence(out: string | null, status: 'PENDING' | 'APPROVED' = 'APPROVED') {
    const setup = setUp();
    const date = DAYS[2]!;
    setup.drop(1, date, 'OUT');
    if (out) setup.punch(1, date, out, 'OUT');
    else setup.drop(1, date);
    const row = storeShortAbsence(
      setup.time,
      setup.people.employees[1]!,
      { work_date: date, starts_at: toSaudiInstant(date, '15:00'), ends_at: toSaudiInstant(date, '17:00'), reason: 'x' },
      { minutes: 120, month_minutes: 0, limit_minutes: null },
    );
    Object.assign(row, { status, approval_request_id: '88000000-0000-4000-8000-00000000abcd' });
    return setup;
  }

  it('a day it settled stays in the list: the approved hours beside the punches, the request, and nothing to excuse', async () => {
    const setup = withAbsence('15:00');
    const { user } = await open(setup);
    await user.click(screen.getByRole('button', { name: 'Settled by company policy (1)' }));
    expect(await screen.findByText(/^Settled by an approved short absence/)).toBeInTheDocument();
    const row = rowOf(setup.name(1))[0]!;
    expect(row).toHaveTextContent('Approved short absence: 15:00 – 17:00');
    expect(row).toHaveTextContent('Punches: In 08:00 · Out 15:00');
    expect(row).toHaveTextContent('The short absence covers 2 hours');
    expect(row).toHaveTextContent('Not counted, covered by an approved short absence');
    expect(within(row).getByRole('link', { name: /^Open the request: / })).toHaveAttribute('href', '/requests/88000000-0000-4000-8000-00000000abcd');
    expect(within(row).queryByRole('button', { name: /^Waive this day/ })).not.toBeInTheDocument();
  });

  it('left earlier than approved: both stand side by side, and the rest still counts', async () => {
    const setup = withAbsence('14:00');
    const { user } = await open(setup);
    await user.click(screen.getByRole('button', { name: 'Settled by company policy (1)' }));
    await waitFor(() => expect(rowOf(setup.name(1))).toHaveLength(1));
    const row = rowOf(setup.name(1))[0]!;
    expect(row).toHaveTextContent('Left early 1 hour');
    expect(row).toHaveTextContent('Punches: In 08:00 · Out 14:00');
    expect(row).toHaveTextContent('The short absence covers 2 hours');
  });

  it('without any punch the day stays an absence for HR, with the request beside it', async () => {
    const setup = withAbsence(null);
    await open(setup);
    await waitFor(() => expect(rowOf(setup.name(1))).toHaveLength(1));
    const row = rowOf(setup.name(1))[0]!;
    expect(row).toHaveTextContent('The day has no punch at all, so it stays an absence and you decide it.');
    expect(within(row).getByRole('button', { name: /^Confirm absence: / })).toBeInTheDocument();
  });

  it('one that waits is shown as waiting and covers nothing', async () => {
    const setup = withAbsence('15:00', 'PENDING');
    const { user } = await open(setup);
    await user.click(screen.getByRole('button', { name: 'Settled by company policy (1)' }));
    await waitFor(() => expect(rowOf(setup.name(1))).toHaveLength(1));
    const row = rowOf(setup.name(1))[0]!;
    expect(row).toHaveTextContent('Short absence waiting for approval: 15:00 – 17:00');
    expect(row).toHaveTextContent('Left early 2 hours');
    expect(row).not.toHaveTextContent('covers');
  });
});

describe('overtime requests on the sheet (T-0207 slice 2)', () => {
  const REQUEST = '89000000-0000-4000-8000-00000000abcd';
  /** Person `who` leaves at `out` on `date`, with a request of `minutes` in that state. */
  function withRequest(setup: Setup, who: number, date: string, out: string, minutes: number | null, status: 'APPROVED' | 'REJECTED' | 'PENDING' = 'APPROVED') {
    setup.drop(who, date, 'OUT');
    setup.punch(who, date, out, 'OUT');
    if (minutes === null) return;
    const row = storeOvertimeRequest(setup.time, setup.people.employees[who]!, { work_date: date, minutes, reason: 'Stock count' }, null);
    Object.assign(row, { status, approval_request_id: REQUEST });
  }

  it('worked more than approved: both side by side, "accept" takes the approved hour without a reason', async () => {
    const setup = setUp();
    withRequest(setup, 1, DAYS[2]!, '19:00', 60);
    const { user } = await open(setup);
    await waitFor(() => expect(rowOf(setup.name(1))).toHaveLength(1));
    const row = rowOf(setup.name(1))[0]!;
    expect(row).toHaveTextContent('Approved overtime request: 1 hour');
    expect(row).toHaveTextContent('Worked 2 hours · approved 1 hour');
    expect(row).toHaveTextContent('Offered to accept: 1 hour');
    expect(row).toHaveTextContent('1 hour worked above the approval; accepted only with a reason.');
    expect(within(row).getByRole('link', { name: /^Open the request: / })).toHaveAttribute('href', `/requests/${REQUEST}`);
    await user.click(within(row).getByRole('button', { name: /^Accept 1 hour: / }));
    expect(await screen.findByText(/^Saved: Accepted 1 hour/)).toBeInTheDocument();
    expect(decisions(setup)[0]!.body).toMatchObject({ decisions: [{ decision: 'ACCEPTED', accepted_minutes: 60 }] });
    expect(decisions(setup)[0]!.body).not.toHaveProperty('decisions.0.reason');
  });

  it('a part starts at the offer: as it is no reason is needed, all the worked hours need one', async () => {
    const setup = setUp();
    withRequest(setup, 1, DAYS[2]!, '19:00', 60);
    const { user } = await open(setup);
    await user.click(await screen.findByRole('button', { name: /^Other options: / }));
    await user.click(await screen.findByRole('menuitem', { name: 'Accept part' }));
    const dialog = await screen.findByRole('dialog');
    expect(within(dialog).getByLabelText(/Accepted minutes/)).toHaveValue('60');
    expect(within(dialog).getByText('From 1 to 120 minutes. 60 minutes are offered; any other number needs a reason.')).toBeInTheDocument();
    await user.clear(within(dialog).getByLabelText(/Accepted minutes/));
    await user.type(within(dialog).getByLabelText(/Accepted minutes/), '120');
    await user.click(within(dialog).getByRole('button', { name: 'Accept part' }));
    expect(within(dialog).getByText('Write the reason.')).toBeInTheDocument();
    expect(decisions(setup)).toHaveLength(0);
    await user.type(within(dialog).getByLabelText(/Reason/), 'Asked to stay for the audit');
    await user.click(within(dialog).getByRole('button', { name: 'Accept part' }));
    expect(await screen.findByText(/^Saved: Accepted 2 hours/)).toBeInTheDocument();
    expect(setup.sheet.decisions[0]).toMatchObject({ accepted: 120, reason: 'Asked to stay for the audit' });
  });

  it('in bulk every row takes its own offer', async () => {
    const setup = setUp();
    withRequest(setup, 1, DAYS[2]!, '19:00', 60);
    withRequest(setup, 2, DAYS[3]!, '18:30', null);
    const { user } = await open(setup);
    await user.click(await screen.findByRole('button', { name: 'Overtime (2)' }));
    await user.click(await screen.findByRole('checkbox', { name: 'Select all rows shown' }));
    await user.click(within(screen.getByRole('group', { name: 'Actions on the selected rows' })).getByRole('button', { name: 'Accept the hours' }));
    const dialog = await screen.findByRole('dialog');
    expect(within(dialog).getByText('Total to accept: 2 hours 30 minutes')).toBeInTheDocument();
    expect(within(dialog).getByText(/^On days with an approved overtime request only the offer is accepted/)).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'Accept the hours' }));
    expect(await screen.findByText(/^Saved 2/)).toBeInTheDocument();
    const sent = (decisions(setup)[0]!.body as { decisions: Array<{ employee_id: string; accepted_minutes: number }> }).decisions;
    expect(Object.fromEntries(sent.map((row) => [row.employee_id, row.accepted_minutes]))).toEqual({
      [setup.people.employees[1]!.id]: 60,
      [setup.people.employees[2]!.id]: 90,
    });
  });

  it('a refused request stays in sight beside the worked hours; the decision is still HR\'s', async () => {
    const setup = setUp();
    withRequest(setup, 1, DAYS[2]!, '19:00', 120, 'REJECTED');
    await open(setup);
    await waitFor(() => expect(rowOf(setup.name(1))).toHaveLength(1));
    const row = rowOf(setup.name(1))[0]!;
    expect(row).toHaveTextContent('Rejected overtime request: 2 hours');
    expect(row).toHaveTextContent('The request was rejected; the decision on the worked hours is yours.');
    expect(within(row).getByRole('button', { name: /^Accept the hours: / })).toBeInTheDocument();
  });
});
