import { screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, type Permissions, grantedPermissions } from '@/lib/permissions';
import { confirmSheet, scopeOf } from '@/mocks/sheetHandlers';
import { renderScreen } from '@/test/fakeApi';
import { TIME_PATHS, readIssuesQuery } from '../../paths';
import { sheetApi } from '../sheetApi';
import { DAYS, ENTITY, HR, MONTH, type Setup, setUp } from '../sheetTestKit';
import { IssuesBoardPage } from './IssuesBoardPage';

/** The daily issues board (T-0256 S2) over the mock sheet of last month: the whole month is shown first. */

const KEY = { entity: ENTITY, month: MONTH, group: null };
const VIEWER = grantedPermissions([PERMISSION.timeAttendanceRead, PERMISSION.employeeRead]);

async function openBoard(setup: Setup, { permissions = HR, locale = 'en' }: { permissions?: Permissions; locale?: 'ar' | 'en' } = {}) {
  const view = renderScreen(<IssuesBoardPage />, { client: setup.client, permissions, locale });
  await screen.findByRole('heading', { level: 1, name: locale === 'en' ? 'Daily attendance decisions' : 'قرارات الحضور اليومية' }, { timeout: 15_000 });
  await waitFor(() => expect(screen.queryAllByTestId('loading-skeleton')).toHaveLength(0), { timeout: 15_000 });
  return view;
}

const list = () => screen.getByRole('list', { name: 'Daily attendance decisions' });
const rowOf = (name: string) => within(list()).getAllByRole('listitem').find((item) => within(item).queryByText(name))!;
const actionCalls = (setup: Setup) => setup.seen.filter((call) => call.method === 'POST' && call.path.endsWith('/board/actions'));

/** Employee `i` came at 08:35 (35 minutes late) and, when `early`, left at 16:30. */
function lateDay(setup: Setup, i: number, date: string, early = false) {
  setup.drop(i, date, 'IN');
  setup.punch(i, date, '08:35', 'IN');
  if (early) {
    setup.drop(i, date, 'OUT');
    setup.punch(i, date, '16:30', 'OUT');
  }
}

beforeEach(() => {
  window.localStorage.clear();
  window.history.replaceState(null, '', TIME_PATHS.issues({ entity: ENTITY, month: MONTH }));
});
afterEach(() => {
  vi.restoreAllMocks();
});

describe('the board', () => {
  it('lists the issues of the days shown by kind, with a count on each kind, and opens one kind', async () => {
    const setup = setUp();
    setup.drop(1, DAYS[2]!);
    lateDay(setup, 2, DAYS[3]!);
    setup.drop(4, DAYS[4]!, 'OUT');
    const { user } = await openBoard(setup);
    const kinds = screen.getByRole('group', { name: 'Kinds of issues' });
    // Waiting for a decision: the absence and the missing punch; the late day is counted by company policy.
    expect(within(kinds).getByRole('button', { name: 'All (2)' })).toHaveAttribute('aria-pressed', 'true');
    expect(within(kinds).getByRole('button', { name: 'Absence (1)' })).toBeInTheDocument();
    expect(within(kinds).getByRole('button', { name: 'Late arrival (0)' })).toBeInTheDocument();
    expect(within(list()).getAllByRole('listitem')).toHaveLength(2);

    await user.click(within(kinds).getByRole('button', { name: 'Missing punch (1)' }));
    await waitFor(() => expect(within(list()).getAllByRole('listitem')).toHaveLength(1));
    expect(within(list()).getByText(setup.name(4))).toBeInTheDocument();

    await user.selectOptions(screen.getByLabelText('State'), '');
    await user.click(within(kinds).getByRole('button', { name: /^Late arrival/ }));
    const late = await screen.findByText(setup.name(2));
    const row = late.closest('li')!;
    expect(within(row).getByText('Counted')).toBeInTheDocument();
    expect(within(row).getByText(/^Deducted by company policy: 35 minutes/)).toBeInTheDocument();
    expect(within(row).getByRole('link', { name: `Open attendance: ${setup.name(2)}` })).toHaveAttribute(
      'href',
      TIME_PATHS.employeeMonth(setup.people.employees[2]!.id, MONTH),
    );
  });

  it('on a day exempt from deductions it says so and offers nothing (T-0284)', async () => {
    const setup = setUp();
    setup.time.deductionExempt = (id) => id === setup.people.employees[1]!.id;
    setup.drop(1, DAYS[2]!);
    const { user } = await openBoard(setup);
    await user.selectOptions(screen.getByLabelText('State'), '');
    const row = (await screen.findByText(setup.name(1))).closest('li')!;
    expect(within(row).getByText('Waived')).toBeInTheDocument();
    expect(within(row).getByText('Nothing is deducted for attendance: exempt from attendance deductions on this day.')).toBeInTheDocument();
    expect(within(row).queryByRole('button')).toBeNull();
    expect(within(row).queryByRole('checkbox')).toBeNull();
  });

  it('waives several issues at once with a reason, and the monthly sheet shows the same decisions', async () => {
    const setup = setUp();
    // Employee 3 is not on this sheet in the mock company.
    [1, 2, 4].forEach((i) => setup.drop(i, DAYS[2]!));
    const { user } = await openBoard(setup);
    await user.click(screen.getByRole('checkbox', { name: 'Select all rows shown' }));
    const bar = screen.getByRole('group', { name: 'Actions on the selected rows' });
    expect(within(bar).getByText('3 selected')).toBeInTheDocument();
    await user.click(within(bar).getByRole('button', { name: 'Waive (3)' }));
    const dialog = await screen.findByRole('dialog', { name: 'Waive · chosen: 3' });
    expect(within(dialog).getByText('Days: 1 · Employees: 3')).toBeInTheDocument();
    // The reason is required with a waiver.
    await user.click(within(dialog).getByRole('button', { name: 'Waive' }));
    expect(await within(dialog).findByText('Write the reason.')).toBeInTheDocument();
    expect(actionCalls(setup)).toHaveLength(0);
    await user.type(within(dialog).getByLabelText(/Reason/), 'Sandstorm, roads closed');
    await user.click(within(dialog).getByRole('button', { name: 'Waive' }));
    expect(await screen.findByText('Waive · done on every issue sent: 3')).toBeInTheDocument();
    expect(actionCalls(setup)[0]!.body).toMatchObject({ action: 'WAIVE', reason: 'Sandstorm, roads closed' });

    const decided = await sheetApi.items(setup.client, KEY, { state: 'DECIDED' });
    expect(decided.data!.items.map((item) => item.decision?.decision)).toEqual(['EXCUSED', 'EXCUSED', 'EXCUSED']);
    expect(decided.data!.items.every((item) => item.decision?.reason === 'Sandstorm, roads closed')).toBe(true);
    expect(await screen.findByText('Nothing waits for a decision in these days')).toBeInTheDocument();
  });

  it('keeps the people of one work location, and the counts follow (T-0254 board add-on)', async () => {
    const setup = setUp();
    setup.sheet.placeOf = (id) => setup.people.job.places.get(id) ?? null;
    // Employees 1 and 4 work at two different places, employee 2 has none on his record.
    [1, 2, 4].forEach((i) => setup.drop(i, DAYS[2]!));
    const { user } = await openBoard(setup);
    const kinds = screen.getByRole('group', { name: 'Kinds of issues' });
    expect(within(kinds).getByRole('button', { name: 'All (3)' })).toBeInTheDocument();
    const place = screen.getByLabelText('Place of work');
    // A closed place stays in the list: people may still carry it.
    expect(within(place).getByRole('option', { name: 'Example warehouse (closed)' })).toBeInTheDocument();
    await user.selectOptions(place, 'Head office');
    await waitFor(() => expect(within(list()).getAllByRole('listitem')).toHaveLength(1));
    expect(within(list()).getByText(setup.name(4))).toBeInTheDocument();
    expect(within(kinds).getByRole('button', { name: 'All (1)' })).toBeInTheDocument();
    await user.selectOptions(place, 'Jeddah branch');
    await waitFor(() => expect(within(list()).getByText(setup.name(1))).toBeInTheDocument());
    expect(within(list()).getAllByRole('listitem')).toHaveLength(1);
  });

  it('u695-1: says how many chosen issues an action leaves as they are', async () => {
    const setup = setUp();
    setup.drop(1, DAYS[2]!);
    lateDay(setup, 2, DAYS[3]!);
    const { user } = await openBoard(setup);
    await user.selectOptions(screen.getByLabelText('State'), '');
    await waitFor(() => expect(within(list()).getAllByRole('listitem')).toHaveLength(2));
    await user.click(screen.getByRole('checkbox', { name: 'Select all rows shown' }));
    const bar = screen.getByRole('group', { name: 'Actions on the selected rows' });
    await user.click(within(bar).getByRole('button', { name: 'Count the absence (1)' }));
    const dialog = await screen.findByRole('dialog');
    expect(within(dialog).getByText('«Count the absence» does not apply to 1, so they stay as they are.')).toBeInTheDocument();
    expect(within(dialog).queryByText(/next batch/)).not.toBeInTheDocument();
  });

  it('shows a decision taken on the monthly sheet, and undo there opens it again', async () => {
    const setup = setUp();
    setup.drop(1, DAYS[2]!);
    const open = await sheetApi.items(setup.client, KEY, { type: 'ABSENCE' });
    const item = open.data!.items[0]!;
    await sheetApi.decide(setup.client, KEY, [{ employee_id: item.employee.id, work_date: item.work_date, decision: 'CONFIRMED', facts_key: item.facts_key }]);
    const { user } = await openBoard(setup);
    expect(screen.getByText('Nothing waits for a decision in these days')).toBeInTheDocument();
    await user.selectOptions(screen.getByLabelText('State'), 'APPLIED');
    const row = (await screen.findByText(setup.name(1))).closest('li')!;
    expect(within(row).getByText(/^Absence confirmed\./)).toBeInTheDocument();
    await user.click(within(row).getByRole('button', { name: 'Undo the decision' }));
    const dialog = await screen.findByRole('dialog');
    expect(within(dialog).queryByLabelText(/Reason/)).not.toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'Undo the decision' }));
    expect(await screen.findByText('Undo the decision · done on every issue sent: 1')).toBeInTheDocument();
    expect(setup.sheet.decisions[0]!.ended).toBe(true);
    const again = await sheetApi.items(setup.client, KEY, { type: 'ABSENCE', state: 'OPEN' });
    expect(again.data!.items).toHaveLength(1);
  });

  it('q687-4: before waiving a late day it lists every minute of that day the waiver covers', async () => {
    const setup = setUp();
    lateDay(setup, 2, DAYS[3]!, true);
    const { user } = await openBoard(setup);
    await user.selectOptions(screen.getByLabelText('State'), 'APPLIED');
    const row = (await screen.findByText(setup.name(2))).closest('li')!;
    await user.click(within(row).getByRole('button', { name: 'Waive the minutes' }));
    const dialog = await screen.findByRole('dialog');
    expect(within(dialog).getByText(/^Waiving a late arrival, early leave or short hours waives every minute of that day/)).toBeInTheDocument();
    const day = within(dialog).getByRole('listitem');
    expect(day).toHaveTextContent(/Late arrival 35 minutes/);
    expect(day).toHaveTextContent(/Early leave/);
    await user.type(within(dialog).getByLabelText(/Reason/), 'Hospital visit');
    await user.click(within(dialog).getByRole('button', { name: 'Waive the minutes' }));
    expect(await screen.findByText('Waive the minutes · done on every issue sent: 1')).toBeInTheDocument();
    expect(setup.sheet.decisions.map((decision) => decision.decision)).toEqual(['WAIVED']);
  });

  it('q687-7: one issue refused is shown with its reason, as clearly as many', async () => {
    const setup = setUp();
    setup.drop(1, DAYS[2]!);
    const { user } = await openBoard(setup);
    await user.click(within(rowOf(setup.name(1))).getByRole('button', { name: 'Count the absence' }));
    const dialog = await screen.findByRole('dialog');
    // He did come after all: the day is no longer an absence when the answer is saved.
    setup.punch(1, DAYS[2]!, '08:00', 'IN');
    setup.punch(1, DAYS[2]!, '17:00', 'OUT');
    await user.click(within(dialog).getByRole('button', { name: 'Count the absence' }));
    const result = await screen.findByRole('region', { name: 'Result of the last action' });
    expect(within(result).getByText('Count the absence · not done. The reason is below.')).toBeInTheDocument();
    const refused = within(result).getByRole('list', { name: 'Not done' });
    expect(within(refused).getByRole('listitem')).toHaveTextContent(/Absence: This action does not apply to this issue any more\./);
    await waitFor(() => expect(result).toHaveFocus());
    expect(setup.sheet.decisions).toHaveLength(0);
  });

  it('turns read only when the sheet is confirmed while a dialog is open', async () => {
    const setup = setUp();
    setup.drop(1, DAYS[2]!);
    const { user } = await openBoard(setup);
    await user.click(within(rowOf(setup.name(1))).getByRole('button', { name: 'Count the absence' }));
    const dialog = await screen.findByRole('dialog');
    confirmSheet(setup.sheet, scopeOf(setup.sheet, ENTITY, MONTH), false, null);
    await user.click(within(dialog).getByRole('button', { name: 'Count the absence' }));
    expect(await screen.findByText(/^The sheet was confirmed meanwhile, so nothing changed\. The board now only shows\./)).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByRole('button', { name: 'Count the absence' })).not.toBeInTheDocument());
    expect(screen.queryByRole('button', { name: 'Mark the days shown ready' })).not.toBeInTheDocument();
  });
});

describe('ready for payroll', () => {
  it('q687-3: marking the month skips the days with open rows and says why, also rows the board does not list', async () => {
    const setup = setUp();
    setup.drop(1, DAYS[2]!);
    // Overtime waits for a decision on the monthly sheet: not an issue of this board.
    setup.drop(2, DAYS[3]!, 'OUT');
    setup.punch(2, DAYS[3]!, '19:00', 'OUT');
    const { user } = await openBoard(setup);
    const section = screen.getByRole('region', { name: 'Ready for payroll' });
    expect(within(section).getByText('Ready days: 0 · Days with open rows: 2')).toBeInTheDocument();
    // The mark shows once the sheet said the reader reaches everyone.
    await user.click(await within(section).findByRole('button', { name: 'Mark the days shown ready' }));
    expect(await within(section).findByText('Days left unmarked: 2')).toBeInTheDocument();
    expect(within(section).getByText(/^They still hold open rows on the monthly sheet\..*overtime to decide/)).toBeInTheDocument();
    expect(within(section).getByText(/^Days marked ready: \d+\./)).toBeInTheDocument();
    expect(setup.sheet.readyMarks.get(`${ENTITY}|${MONTH}`)?.has(DAYS[2]!)).toBe(false);
    expect(setup.sheet.readyMarks.get(`${ENTITY}|${MONTH}`)?.has(DAYS[1]!)).toBe(true);

    // The overtime day: the board lists nothing for it, the sheet still holds its open row.
    const show = within(section).getAllByRole('button', { name: /^Show .* on the board$/ });
    expect(show).toHaveLength(2);
    await user.click(show[1]!);
    expect(await screen.findByText('Nothing waits for a decision in these days')).toBeInTheDocument();
    expect(within(section).getByRole('link', { name: 'Open the monthly sheet' })).toHaveAttribute('href', TIME_PATHS.sheet(ENTITY, MONTH));
  });

  it('u695-5: removing the ready mark asks first and names how many days it clears', async () => {
    const setup = setUp();
    const { user } = await openBoard(setup);
    const section = screen.getByRole('region', { name: 'Ready for payroll' });
    const clear = await within(section).findByRole('button', { name: 'Remove the ready mark from the days shown' });
    expect(clear).toBeDisabled();
    await user.click(within(section).getByRole('button', { name: 'Mark the days shown ready' }));
    const marked = setup.sheet.readyMarks.get(`${ENTITY}|${MONTH}`)!.size;
    expect(marked).toBeGreaterThan(0);
    await waitFor(() => expect(clear).toBeEnabled());
    await user.click(clear);
    const dialog = await screen.findByRole('dialog', { name: 'Remove the ready mark?' });
    expect(within(dialog).getByText(new RegExp(`^The ready mark is removed from days: ${marked} `))).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'Cancel' }));
    expect(setup.sheet.readyMarks.get(`${ENTITY}|${MONTH}`)!.size).toBe(marked);
    await user.click(clear);
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Remove the mark' }));
    expect(await within(section).findByText(`Ready marks removed: ${marked}.`)).toBeInTheDocument();
    expect(setup.sheet.readyMarks.get(`${ENTITY}|${MONTH}`)!.size).toBe(0);
  });

  it('a reader without reach over everyone sees a notice and no mark', async () => {
    const setup = setUp();
    setup.drop(1, DAYS[2]!);
    setup.sheet.narrowReach = true;
    await openBoard(setup);
    expect(await screen.findByText(/^You see the issues of the employees within your access only\./)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Mark the days shown ready' })).not.toBeInTheDocument();
  });
});

describe('rights', () => {
  it('a reader who may only view gets no choice and no action, only the link to the day', async () => {
    const setup = setUp();
    setup.drop(1, DAYS[2]!);
    setup.sheet.boardViewOnly = true;
    await openBoard(setup, { permissions: VIEWER });
    expect(screen.getByText(/^You can view these issues\./)).toBeInTheDocument();
    const row = rowOf(setup.name(1));
    expect(within(row).queryByRole('checkbox')).not.toBeInTheDocument();
    expect(within(row).queryByRole('button')).not.toBeInTheDocument();
    expect(within(row).getByRole('link', { name: `Open attendance: ${setup.name(1)}` })).toBeInTheDocument();
    expect(screen.queryByRole('checkbox', { name: 'Select all rows shown' })).not.toBeInTheDocument();
  });

  it('the caller\'s own day carries no action and says who decides it', async () => {
    const setup = setUp();
    setup.drop(0, DAYS[2]!);
    await openBoard(setup);
    const row = rowOf(setup.name(0));
    expect(within(row).queryByRole('button')).not.toBeInTheDocument();
    expect(within(row).getByText(/^This is your own record\./)).toBeInTheDocument();
  });

  it('a confirmed month only shows', async () => {
    const setup = setUp();
    setup.drop(1, DAYS[2]!);
    confirmSheet(setup.sheet, scopeOf(setup.sheet, ENTITY, MONTH), false, null);
    await openBoard(setup);
    expect(await screen.findByText(/^The sheet of this month is confirmed, so the board only shows\./)).toBeInTheDocument();
    expect(screen.queryByRole('checkbox')).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Count the absence' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Mark the days shown ready' })).not.toBeInTheDocument();
  });
});

describe('Arabic and the address', () => {
  it('reads in Arabic, right to left words included', async () => {
    const setup = setUp();
    setup.drop(1, DAYS[2]!);
    await openBoard(setup, { locale: 'ar' });
    const kinds = screen.getByRole('group', { name: 'أنواع الملاحظات' });
    expect(within(kinds).getByRole('button', { name: 'الكل (1)' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'قبول العذر' })).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'جاهزية الأيام للرواتب' })).toBeInTheDocument();
  });

  it('keeps the days and the person in the address, and ignores days outside the month', () => {
    const query = readIssuesQuery(`?entity=${ENTITY}&month=${MONTH}&from=${DAYS[0]}&to=1999-01-01&employee=not-an-id`);
    expect(query).toEqual({ entity: ENTITY, month: MONTH, group: null, from: DAYS[0], to: null, employee: null });
    expect(TIME_PATHS.issues({ entity: ENTITY, month: MONTH, from: DAYS[0], to: DAYS[0] })).toBe(
      `/time/issues?entity=${ENTITY}&month=${MONTH}&from=${DAYS[0]}&to=${DAYS[0]}`,
    );
  });
});
