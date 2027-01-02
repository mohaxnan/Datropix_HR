import { todayCivilDate } from '@datropix/date-utils';
import { screen, waitFor, within } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { monthOf, shiftMonth } from '@/modules/leave/leaveModel';
import { sheetApi } from './sheetApi';
import { DAYS, ENTITY, MONTH, type Setup, open, setUp } from './sheetTestKit';
import { openRowsOf } from './confirmModel';
import type { TimeSheet } from './sheetTypes';

// T-0231 1c: HR chooses the salary that takes a difference when more than one may; a month that closed meanwhile is read again.
vi.setConfig({ testTimeout: 30_000 });

const THIS_MONTH = monthOf(todayCivilDate());
const NEXT_MONTH = shiftMonth(THIS_MONTH, 1);
const inWords = (month: string) =>
  new Intl.DateTimeFormat('en', { month: 'long', year: 'numeric', timeZone: 'UTC' }).format(new Date(`${month}-01T00:00:00Z`));

/** Last month's sheet is confirmed and employee 1 was absent on a confirmed day; "today" is next month, so two salaries may take it. */
async function twoOpenMonths(): Promise<Setup> {
  const setup = setUp();
  const key = { entity: ENTITY, month: MONTH, group: null };
  const sheet = await sheetApi.get(setup.client, key);
  await sheetApi.confirm(setup.client, key, { facts_key: sheet.data!.facts_key! });
  setup.drop(1, DAYS[2]!);
  setup.time.today = `${NEXT_MONTH}-15`;
  window.history.replaceState(null, '', `/time/sheet?entity=${ENTITY}&month=${MONTH}`);
  return setup;
}

async function addDialog(setup: Setup) {
  const view = await open(setup);
  await view.user.click(await screen.findByRole('button', { name: new RegExp(`^Record for the ${inWords(THIS_MONTH)} salary: ${setup.name(1)}`) }));
  return { ...view, dialog: within(await screen.findByRole('dialog')) };
}

describe('the salary that takes a difference', () => {
  it('the earliest is chosen beforehand; another one is sent and kept', async () => {
    const setup = await twoOpenMonths();
    const { user, dialog } = await addDialog(setup);
    const choice = dialog.getByRole('combobox', { name: /^Salary that takes it/ });
    expect(choice).toHaveValue(THIS_MONTH);
    expect(within(choice).getAllByRole('option').map((option) => option.getAttribute('value'))).toEqual([THIS_MONTH, NEXT_MONTH]);
    await user.selectOptions(choice, NEXT_MONTH);
    await user.click(dialog.getByRole('button', { name: `Record for the ${inWords(NEXT_MONTH)} salary` }));
    await waitFor(() => expect(setup.sheet.differences[0]).toMatchObject({ status: 'ADDED', added_to_month: NEXT_MONTH }));
    const sent = setup.seen.find((call) => call.method === 'POST' && call.path.endsWith('/decide'));
    expect(sent?.body).toMatchObject({ action: 'ADD', salary_month: NEXT_MONTH });
  });

  it('a month that closed meanwhile: nothing is saved, the months are read again and HR chooses once more', async () => {
    const setup = await twoOpenMonths();
    const { user, dialog } = await addDialog(setup);
    await user.selectOptions(dialog.getByRole('combobox', { name: /^Salary that takes it/ }), NEXT_MONTH);
    setup.sheet.closedMonths = new Set([NEXT_MONTH]);
    await user.click(dialog.getByRole('button', { name: `Record for the ${inWords(NEXT_MONTH)} salary` }));
    expect(await dialog.findByText(/That salary no longer takes the difference/)).toBeInTheDocument();
    expect(setup.sheet.differences[0]).toMatchObject({ status: 'PENDING' });
    // One salary is left: nothing to choose, and it is the one named on the button.
    expect(dialog.queryByRole('combobox', { name: /^Salary that takes it/ })).toBeNull();
    await user.click(dialog.getByRole('button', { name: `Record for the ${inWords(THIS_MONTH)} salary` }));
    await waitFor(() => expect(setup.sheet.differences[0]).toMatchObject({ status: 'ADDED', added_to_month: THIS_MONTH }));
  });
});

describe('rows that may stay open (s3)', () => {
  const sheet = (open_items: number, must_items: number, stop = false) =>
    ({ counts: { open_items, must_items }, policy: { open_exceptions: stop ? 'STOP' : 'WARN' } }) as unknown as TimeSheet;
  it('only what stops the confirmation needs a decision; with STOP every open row does', () => {
    expect(openRowsOf(sheet(5, 2))).toEqual({ must: 2, mayStay: 3 });
    expect(openRowsOf(sheet(5, 2, true))).toEqual({ must: 5, mayStay: 0 });
    expect(openRowsOf(sheet(0, 0))).toEqual({ must: 0, mayStay: 0 });
  });
});
