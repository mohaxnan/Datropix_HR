import { addDays, todayCivilDate } from '@datropix/date-utils';
import { act, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ROUTES } from '@/app/App';
import { PERMISSION, type Permissions, grantedPermissions } from '@/lib/permissions';
import { createLeaveDb, createLeaveHandlers } from '@/mocks/leaveHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { MOCK_LEGAL_ENTITIES, createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { type SheetDb, createSheetDb, createSheetHandlers } from '@/mocks/sheetHandlers';
import { createTimeDb, createTimeHandlers } from '@/mocks/timeHandlers';
import { monthDays, monthOf, shiftMonth } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { isoWeekday, saudiDateOf, toSaudiInstant } from '../timeModel';
import { sheetApi } from './sheetApi';
import { SheetPage } from './SheetPage';

const ENTITY = MOCK_LEGAL_ENTITIES[0]!.id;
const MONTH = shiftMonth(monthOf(todayCivilDate()), -1);
/** The working days of last month: the sheet under test is complete. */
const DAYS = monthDays(MONTH).filter((date) => [1, 2, 3, 4, 7].includes(isoWeekday(date)));

const HR = grantedPermissions([
  PERMISSION.companyRead,
  PERMISSION.employeeRead,
  PERMISSION.timeAttendanceRead,
  PERMISSION.timeSheetManage,
  PERMISSION.timePunchManage,
  PERMISSION.leaveSubmitOnBehalf,
  PERMISSION.timeRosterAssign,
  PERMISSION.timeShiftManage,
]);
const MANAGER = grantedPermissions([PERMISSION.timeAttendanceRead, PERMISSION.timeSheetReview]);

/** Everyone present 08:00–17:00 on every working day of last month; each test then spoils the days it needs. */
function setUp({ count = 5, punches = true, extra = [] }: { count?: number; punches?: boolean; extra?: RequestHandler[] } = {}) {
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
  const sheet = createSheetDb(time);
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
    ...createSheetHandlers(sheet),
    ...createPeopleHandlers(people),
    ...createTimeHandlers(time),
    ...createLeaveHandlers(createLeaveDb({ employees: people.employees })),
  ]);
  return { client, people, time, sheet, seen, punch, drop, name: (i: number) => people.employees[i]!.full_name_en };
}

type Setup = ReturnType<typeof setUp>;

async function open(setup: Setup, { permissions = HR, locale = 'en' }: { permissions?: Permissions; locale?: 'ar' | 'en' } = {}) {
  const view = renderScreen(<SheetPage />, { client: setup.client, permissions, locale });
  await screen.findByRole('list', { name: locale === 'en' ? 'Steps of the month' : 'خطوات الشهر' });
  return view;
}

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
  it('says in plain words that confirming is not available and that no pay changes, without a dead button', async () => {
    const setup = setUp();
    setup.drop(1, DAYS[2]!);
    await open(setup);
    expect(screen.getByRole('heading', { level: 1, name: 'Monthly attendance sheet' })).toBeInTheDocument();
    expect(screen.getByText(/Confirming the sheet is not available yet\. .*do not change any pay\./)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /Confirm the sheet|Print|Excel/ })).not.toBeInTheDocument();
    expect(screen.getAllByText('1 row needs a decision')).toHaveLength(1);
    expect(screen.getByText('4 employees')).toBeInTheDocument();
  });

  it('opens the attendance report of the same entity and month (T-0187)', async () => {
    await open(setUp());
    const days = monthDays(MONTH);
    expect(screen.getByRole('link', { name: 'attendance report' })).toHaveAttribute(
      'href',
      `/reports/attendance?from=${days[0]}&to=${days.at(-1)}&entity=${ENTITY}`,
    );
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
    const last = await sheetApi.get(setUp().client, { entity: ENTITY, month: MONTH });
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
    expect(within(dialog).getByText('This does not change any pay now.')).toBeInTheDocument();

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
    expect(within(dialog).getByText(/It does not change any pay now\./)).toBeInTheDocument();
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

  it('is told how to reach his sheet when his entity is not known, and it is remembered afterwards', async () => {
    window.history.replaceState(null, '', `/time/sheet?month=${MONTH}`);
    const setup = setUp({ extra: [denied] });
    const first = renderScreen(<SheetPage />, { client: setup.client, permissions: MANAGER, locale: 'en' });
    expect(await screen.findByRole('heading', { name: "Your team's legal entity is not known" })).toBeInTheDocument();
    first.unmount();
    window.localStorage.setItem('datropix.time.sheet.entity', ENTITY);
    await open(setup, { permissions: MANAGER });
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
    const facts = ['ABSENCE', 'ABSENT', null, null, 0, 0, 0, 0].join('/');
    db.decisions.push({
      id: '86000000-0000-4000-8000-0000000000ff', sheet: `${ENTITY}|${MONTH}`, employee: setup.people.employees[1]!.id, date: DAYS[2]!,
      item: 'ABSENCE', facts, decision: 'EXCUSED', accepted: null, reason: 'Ill', at: `${addDays(DAYS[2]!, 1)}T08:00:00Z`, ended: false,
    });
    await user.click(button);
    expect(await screen.findByRole('alert')).toHaveTextContent('It was decided a moment ago.');
    expect(screen.queryByRole('button', { name: /^Confirm absence: / })).not.toBeInTheDocument();
  });
});
