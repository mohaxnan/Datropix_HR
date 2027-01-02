import { addDays, formatCivilDate, todayCivilDate } from '@datropix/date-utils';
import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { DEFAULT_DATE_DISPLAY_SETTINGS } from '@/lib/date';
import { monthDays, monthOf, shiftMonth } from '@/modules/leave/leaveModel';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { renderScreen } from '@/test/fakeApi';
import { TIME_PATHS } from '../paths';
import { isoWeekday } from '../timeModel';
import { IssuesBoardPage } from './board/IssuesBoardPage';
import { sheetApi } from './sheetApi';
import { mayLeaveOut, waitingSheetOf } from './confirmModel';
import { chooseSheet, isNamedReviewer, lastSheetMonth, ownDays } from './sheetEntities';
import { SheetPage } from './SheetPage';
import type { TimeSheet } from './sheetTypes';
import { DAYS, ENTITY, HR, MANAGER, MONTH, type Setup, open, setUp } from './sheetTestKit';

/** The attendance sheet of a pay group with a cut-off day (T-0288): its own people, its own days. */

const GROUP = { id: '5a000000-0000-4000-8000-000000000001', name_ar: 'مجموعة المصنع', name_en: 'Factory group' };
const FROM = `${shiftMonth(MONTH, -1)}-26`;
const TO = `${MONTH}-25`;
/** The working days of the month before that belong to this sheet. */
const EARLIER = monthDays(shiftMonth(MONTH, -1)).filter((date) => date >= FROM && [1, 2, 3, 4, 7].includes(isoWeekday(date)));
const KEY = { entity: ENTITY, month: MONTH, group: GROUP.id };
const NAME = 'Factory group · Example Trading Co.';
const inWords = (date: string) => formatCivilDate(date, { ...DEFAULT_DATE_DISPLAY_SETTINGS, locale: 'en' });

/** Employees 1 and 2 are paid by the group; the others stay on the sheet of the legal entity. */
function withGroup(extra: Parameters<typeof setUp>[0] = {}): Setup {
  const setup = setUp(extra);
  setup.sheet.groupSheets.push({ entity: ENTITY, month: MONTH, group: GROUP, from: FROM, to: TO, people: [1, 2].map((i) => setup.people.employees[i]!.id) });
  for (const date of EARLIER) {
    for (const i of [1, 2]) {
      setup.punch(i, date, '08:00', 'IN');
      setup.punch(i, date, '17:00', 'OUT');
    }
  }
  return setup;
}
const go = (group: string | null) => window.history.replaceState(null, '', TIME_PATHS.sheet(ENTITY, MONTH, group));

beforeEach(() => {
  window.localStorage.clear();
  go(GROUP.id);
});
afterEach(() => {
  vi.restoreAllMocks();
});

describe('the sheet of a pay group', () => {
  it('has the group and its own days at the top, and only its people', async () => {
    const setup = withGroup();
    await open(setup);
    expect(screen.getByRole('combobox', { name: 'Legal entity' })).toHaveDisplayValue(NAME);
    expect(screen.getByText('2 employees')).toBeInTheDocument();
    expect(screen.getByText(`From ${inWords(FROM)} to ${inWords(TO)}`)).toBeInTheDocument();
  });

  it('asks for the sheet of the group in every call, and names the days again before it is confirmed', async () => {
    const asked: URL[] = [];
    const { user } = await open(
      withGroup({
        extra: [
          http.all('*/v1/time/sheets/:entity/:month*', ({ request }) => {
            asked.push(new URL(request.url));
            return undefined;
          }),
          http.all('*/v1/time/sheets/:entity/:month/*', ({ request }) => {
            asked.push(new URL(request.url));
            return undefined;
          }),
        ],
      }),
    );
    await user.click(screen.getByRole('button', { name: 'Confirm the sheet' }));
    const dialog = await screen.findByRole('dialog');
    expect((await within(dialog).findByText('Days of the sheet')).closest('div')).toHaveTextContent(inWords(FROM));
    await user.click(within(dialog).getByRole('button', { name: 'Confirm the sheet' }));
    await waitFor(() => expect(asked.some((url) => url.pathname.endsWith('/confirm'))).toBe(true));
    expect(asked.length).toBeGreaterThan(2);
    expect(asked.filter((url) => url.searchParams.get('pay_group_id') !== GROUP.id)).toEqual([]);
  });

  it('is confirmed apart: the sheet of the legal entity stays open, without the people of the group', async () => {
    const setup = withGroup();
    const sheet = await sheetApi.get(setup.client, KEY);
    expect((await sheetApi.confirm(setup.client, KEY, { facts_key: sheet.data!.facts_key! })).data?.status).toBe('CONFIRMED');
    const whole = (await sheetApi.get(setup.client, { ...KEY, group: null })).data!;
    expect([whole.status, whole.pay_group, whole.counts.employees]).toEqual(['OPEN', null, 2]);
  });

  it('stands beside the sheet of the legal entity in the list, with its days and its own link', async () => {
    window.history.replaceState(null, '', `/time/sheet?month=${MONTH}`);
    const setup = withGroup();
    renderScreen(<SheetPage />, { client: setup.client, permissions: HR, locale: 'en' });
    const link = await screen.findByRole('link', { name: (name) => name.includes(NAME) });
    expect(link).toHaveAttribute('href', TIME_PATHS.sheet(ENTITY, MONTH, GROUP.id));
    expect(link.closest('li')).toHaveTextContent(inWords(FROM));
    const whole = screen.getAllByRole('link').find((one) => one.getAttribute('href') === TIME_PATHS.sheet(ENTITY, MONTH));
    expect(whole!.closest('li')).not.toHaveTextContent('From');
  });

  it('opens the board on the days of the group, those of the month before too', async () => {
    window.history.replaceState(null, '', TIME_PATHS.issues({ entity: ENTITY, group: GROUP.id, month: MONTH }));
    const setup = withGroup();
    setup.drop(1, DAYS[2]!);
    setup.drop(2, EARLIER[0]!);
    setup.drop(3, DAYS[2]!);
    renderScreen(<IssuesBoardPage />, { client: setup.client, permissions: HR, locale: 'en' });
    const list = await screen.findByRole('list', { name: 'Daily attendance decisions' }, { timeout: 15_000 });
    expect(within(list).getAllByRole('listitem')).toHaveLength(2);
    expect(within(list).getByText(setup.name(2)).closest('li')).toHaveTextContent(inWords(EARLIER[0]!));
    expect(within(list).getByText(setup.name(1))).toBeInTheDocument();
    expect(within(list).queryByText(setup.name(3))).not.toBeInTheDocument();
  });
});

describe('which sheet and which month', () => {
  const row = (group: typeof GROUP | null, to = TO) => ({ id: ENTITY, name_ar: 'أ', name_en: 'A', group, sheet: { status: 'OPEN' as const, employees: 1, from: FROM, to } });

  it('opens what was asked for, never another sheet in its place', () => {
    expect(chooseSheet([row(null)], false, { id: ENTITY, group: GROUP.id })).toBeNull();
    expect(chooseSheet([row(null), row(GROUP)], false, { id: ENTITY, group: GROUP.id })).toEqual({ id: ENTITY, group: GROUP.id });
    expect(chooseSheet([row(null), row(GROUP)], false, null)).toBeNull();
  });

  it('offers the next month once the cut-off day of a group has passed', () => {
    const today = todayCivilDate();
    const now = monthOf(today);
    expect(lastSheetMonth([row(GROUP, addDays(today, -1))], now, today)).toBe(shiftMonth(now, 1));
    expect(lastSheetMonth([row(GROUP, today)], now, today)).toBe(now);
    expect(lastSheetMonth([row(null, addDays(today, -1))], now, today)).toBe(now);
  });

  it('says the days only when they are not those of the calendar month', () => {
    expect(ownDays('2026-11', { from: '2026-11-01', to: '2026-11-30' })).toBeNull();
    expect(ownDays('2026-11', { from: '2026-10-26', to: '2026-11-25' })).toEqual({ from: '2026-10-26', to: '2026-11-25' });
  });
});

describe('the named reviewer of a pay group', () => {
  const EMPLOYEE = grantedPermissions([PERMISSION.timeAttendanceRead]);

  it('decides and confirms on the sheet the server lists for him, without any right of the sheets', async () => {
    await open(withGroup(), { permissions: EMPLOYEE });
    expect(screen.getByRole('button', { name: 'Confirm the sheet' })).toBeInTheDocument();
  });

  it('who only reads attendance is no reviewer: no list of sheets, or the sheet of a legal entity', () => {
    const row = { id: ENTITY, name_ar: 'أ', name_en: 'A', group: GROUP, sheet: { status: 'OPEN' as const, employees: 1 } };
    expect(isNamedReviewer(row, EMPLOYEE)).toBe(true);
    expect(isNamedReviewer({ ...row, sheet: null }, EMPLOYEE)).toBe(false);
    expect(isNamedReviewer({ ...row, group: null }, EMPLOYEE)).toBe(false);
    expect(isNamedReviewer(row, MANAGER)).toBe(false);
  });
});

describe('leaving the whole sheet out of pay', () => {
  const askOut = async (setup: Setup) => {
    const { user } = await open(setup);
    await user.click(screen.getByRole('button', { name: 'Confirm the sheet' }));
    await user.click(await screen.findByRole('button', { name: 'Leave the whole sheet out of pay' }));
    return { user, dialog: screen.getByRole('dialog') };
  };

  it('is offered while rows are undecided, needs a reason, and says afterwards what it did', async () => {
    const setup = withGroup();
    setup.drop(1, DAYS[2]!);
    const { user, dialog } = await askOut(setup);
    expect(within(dialog).getByRole('heading', { name: /out of pay$/ })).toHaveFocus();
    expect(dialog).toHaveTextContent('Nobody on this sheet has absence or lateness deducted');
    const send = within(dialog).getByRole('button', { name: 'Leave the sheet out' });
    await user.click(send);
    expect(setup.seen.some(({ path }) => path.endsWith('/confirm'))).toBe(false);
    await user.type(within(dialog).getByLabelText(/^Reason for leaving it out/), 'The devices were down');
    await user.click(send);
    expect(await screen.findByText(/^The whole sheet was left out of pay/)).toBeInTheDocument();
    expect(setup.seen.find(({ path }) => path.endsWith('/confirm'))!.body).toEqual({ facts_key: expect.any(String), left_out: true, reason: 'The devices were down' });
    await user.click(screen.getByRole('button', { name: /Sheet history/ }));
    expect(await screen.findByText(/left out of pay$/)).toBeInTheDocument();
  });

  it('who stands on the sheet himself is told that somebody else has to do it', async () => {
    const setup = withGroup({
      extra: [http.post('*/v1/time/sheets/:entity/:month/confirm', () => HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: 'r', details: [{ field: 'left_out', code: 'OWN_RECORD' }] } }, { status: 403 }))],
    });
    const { user, dialog } = await askOut(setup);
    await user.type(within(dialog).getByLabelText(/^Reason for leaving it out/), 'The devices were down');
    await user.click(within(dialog).getByRole('button', { name: 'Leave the sheet out' }));
    expect(await screen.findByText(/^You are on this sheet yourself/)).toBeInTheDocument();
  });

  it('is not offered where nobody punched: that month is confirmed without effect', () => {
    const sheet = { no_punches: true, facts_key: 'k' } as TimeSheet;
    expect(mayLeaveOut(sheet, [])).toBe(false);
    expect(mayLeaveOut({ ...sheet, no_punches: false }, [{ code: 'MUST', count: 2 }])).toBe(true);
    expect(mayLeaveOut({ ...sheet, no_punches: false }, [{ code: 'NOT_OVER' }])).toBe(false);
  });
});

it('a difference of an earlier month that waits on another sheet is named, with the way there', async () => {
  const setup = withGroup({
    extra: [http.post('*/v1/time/sheets/:entity/:month/confirm', () => HttpResponse.json({ error: { code: 'CONFLICT', message: 'x', request_id: 'r', details: [{ field: 'differences', code: 'ITEMS_OPEN' }, { field: 'sheet:2026-10', code: 'ITEMS_OPEN' }] } }, { status: 409 }))],
  });
  const { user } = await open(setup);
  await user.click(screen.getByRole('button', { name: 'Confirm the sheet' }));
  await user.click(await within(await screen.findByRole('dialog')).findByRole('button', { name: 'Confirm the sheet' }));
  expect(await screen.findByText(/^The difference is on the October 2026 sheet of the legal entity/)).toBeInTheDocument();
  expect(screen.getByRole('link', { name: 'View the sheet' })).toHaveAttribute('href', TIME_PATHS.sheet(ENTITY, '2026-10'));
  expect(waitingSheetOf([{ field: `sheet:2026-10/${GROUP.id}` }])).toEqual({ month: '2026-10', group: GROUP.id });
});
