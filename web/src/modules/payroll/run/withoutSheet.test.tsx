import { screen, waitFor, within } from '@testing-library/react';
import { todayCivilDate } from '@datropix/date-utils';
import { HttpResponse, http } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { type ConfirmedSheet, createAttendanceMock } from '@/mocks/runAttendanceMock';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { monthOf } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { submittedFacts } from '../PayrollApprovalDetails';
import { PayrollRunPage } from '../PayrollRunPage';
import { payrollApi } from '../payrollApi';
import { isAccepted, unpaidMonthOf } from '../runAttendance';
import { runAction } from './runPageTestKit';

// A run that is sent while its attendance sheet is not confirmed (T-0288 S2d).

vi.setConfig({ testTimeout: 30_000 });

const ALL = grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead, PERMISSION.timeAttendanceRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts]);
const MONTH = monthOf(todayCivilDate());

async function setup() {
  const people = createPeopleDb({ count: 8 });
  const db = createPayrollDb({ people });
  const run = db.runs.find((candidate) => candidate.month === MONTH)!;
  const paid = people.employees.filter((employee) => employee.legal_entity_id === run.legal_entity_id && employee.status === 'ACTIVE');
  let sheet: ConfirmedSheet | null = null;
  db.attendance = createAttendanceMock({ source: 'CONFIRMED_SHEET', sheet: () => sheet, overtime: new Map([[paid[0]!.id, 90]]), sendsWithout: true, waitsFor: paid.slice(1, 2) });
  const asked: string[] = [];
  const broken = { answer: false, read: false };
  const failed = () => HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: 'r', details: [] } }, { status: 500 });
  /** Somebody else, whose answers arrive. */
  const other = createMockApiClient([...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  const note = http.post('*/v1/payroll/runs/:runId/:step', async ({ request }) => {
    const { pathname, search, searchParams } = new URL(request.url);
    asked.push(`${pathname.split('/').at(-1)}${search}`);
    if (!broken.answer) return;
    await payrollApi.calculate(other, run.id, searchParams.get('accept_unconfirmed') ?? undefined);
    return failed();
  });
  const read = http.get('*/v1/payroll/runs/:runId', () => (broken.read ? failed() : undefined));
  const client = createMockApiClient([note, read, ...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  await payrollApi.calculate(client, run.id);
  asked.length = 0;
  const marked = async () => (await payrollApi.attendance(client, run.id)).data!;
  const { user } = renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions: ALL, locale: 'en' });
  await waitFor(() => expect(screen.getByRole('button', { name: /Attendance sheet:\s*Waiting/ })).toBeInTheDocument());
  return {
    db, run, client, other, broken, paid, asked, marked, user,
    netNow: () => money(db.runs.find(({ id }) => id === run.id)!.net_total!),
    confirm: () => {
      sheet = { version_no: 1, confirmed_at: '2026-12-02T08:00:00Z', confirmed_by: null };
    },
    press: () => user.click(screen.getByRole('button', { name: 'Send run for approval' })),
  };
}
const warning = () => screen.findByRole('dialog', { name: 'The attendance sheet is not confirmed' });
/** As the page writes it. */
const money = (halalas: number) => (halalas / 100).toLocaleString('en-US', { minimumFractionDigits: 2 });
const YES = { name: 'Continue without confirmation' };

beforeEach(() => window.history.replaceState(null, '', '/'));

describe('sending a run whose attendance sheet is not confirmed', () => {
  it('says who is paid without attendance and what is not paid, and goes on only after the yes', async () => {
    const { user, press, asked, marked, run, db } = await setup();
    const people = run.employee_count;
    await press();
    const dialog = await warning();
    expect(within(dialog).getByRole('heading')).toHaveFocus();
    expect(within(dialog).getByText(`${people} employees are paid without attendance`)).toBeInTheDocument();
    expect(dialog).toHaveTextContent('Overtime on the sheet that is not paid now: 1:30 h');
    expect(dialog).toHaveTextContent('their days appear as differences to settle with a later salary');
    expect(within(dialog).getByRole('link', { name: 'Open the attendance sheet' })).toBeInTheDocument();
    expect(within(dialog).getByRole('button', { name: 'Remind' })).toBeInTheDocument();
    expect(asked).toEqual([]);
    const { unconfirmed } = await marked();
    await user.click(within(dialog).getByRole('button', YES));
    // The usual question, with the figures of the new calculation.
    const send = await screen.findByRole('dialog', { name: 'Send run for approval' });
    expect(asked).toEqual([`calculate?accept_unconfirmed=${unconfirmed!.check}`]);
    expect(send).toHaveTextContent(`${people} employees are paid without attendance`);
    const confirm = within(send).getByRole('button', { name: 'Yes, send for approval' });
    await waitFor(() => expect(confirm).toBeEnabled());
    await user.click(confirm);
    await waitFor(() => expect(asked.at(-1)).toBe(`review?accept_unconfirmed=${unconfirmed!.check}`));
    await waitFor(() => expect(db.runs.find(({ id }) => id === run.id)!.status).toBe('REVIEWED'));
    // Afterwards the chip says what was agreed, and no more that the sheet can still enter.
    await user.click(await screen.findByRole('button', { name: /Attendance sheet:/ }));
    expect(await screen.findByText(/^The run was sent without a confirmed/)).toBeInTheDocument();
    expect(screen.getByText(/It was agreed on .* to pay without a confirmed sheet/)).toBeInTheDocument();
  });

  it('left without a yes: nothing is calculated or sent, and the button has the focus again', async () => {
    const { user, press, asked } = await setup();
    await press();
    await user.click(within(await warning()).getByRole('button', { name: 'Cancel' }));
    await waitFor(() => expect(screen.getByRole('button', { name: 'Send run for approval' })).toHaveFocus());
    expect(asked).toEqual([]);
  });

  it('others are on the sheet by the time of the yes: they are shown and asked about again', async () => {
    const { user, press, asked, db, run } = await setup();
    await press();
    const dialog = await warning();
    const slips = db.payslips.get(run.id)!;
    db.payslips.set(run.id, slips.slice(1));
    await user.click(within(dialog).getByRole('button', YES));
    expect(await within(dialog).findByRole('alert')).toHaveTextContent('The employees whose sheet is not confirmed have changed.');
    expect(within(dialog).getByText(new RegExp(`^${slips.length - 1} employees? (is|are) paid without attendance$`))).toBeInTheDocument();
    expect(asked).toHaveLength(1);
    expect(screen.queryByText(/could not be calculated/i)).toBeNull();
  });

  it('agreed to before for exactly these people: not asked a second time', async () => {
    const { client, run, press, marked, user } = await setup();
    await payrollApi.calculate(client, run.id, (await marked()).unconfirmed!.check);
    await press();
    expect(await screen.findByRole('dialog', { name: 'Send run for approval' })).toBeInTheDocument();
    await user.keyboard('{Escape}');
  });

  it('the yes was calculated but its answer was lost: the question has the net that is sent (q1131-1)', async () => {
    const { user, press, broken, netNow, asked } = await setup();
    const trial = netNow();
    await press();
    broken.answer = true;
    await user.click(within(await warning()).getByRole('button', YES));
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'The attendance sheet is not confirmed' })).toBeNull());
    expect(netNow()).not.toBe(trial);
    // Not in the question only: the page behind it was read again too.
    await waitFor(() => expect(screen.queryAllByText(new RegExp(trial))).toEqual([]));
    broken.answer = false;
    await press();
    const send = await screen.findByRole('dialog', { name: 'Send run for approval' });
    await waitFor(() => expect(within(send).getByRole('button', { name: 'Yes, send for approval' })).toBeEnabled());
    expect(send).toHaveTextContent(netNow());
    expect(send).not.toHaveTextContent(trial);
    expect(asked).toHaveLength(1);
  });

  it('somebody else said the yes after this page was read: read again before the question, and not asked while that fails (q1131-1)', async () => {
    const { user, press, other, broken, netNow, run, marked } = await setup();
    const trial = netNow();
    await payrollApi.calculate(other, run.id, (await marked()).unconfirmed!.check);
    broken.read = true;
    await press();
    expect(await screen.findByText(/^The current figures of the run couldn't be read/)).toBeInTheDocument();
    expect(screen.queryByRole('dialog')).toBeNull();
    broken.read = false;
    await user.click(screen.getByRole('button', { name: 'Try again' }));
    const send = await screen.findByRole('dialog', { name: 'Send run for approval' });
    await waitFor(() => expect(within(send).getByRole('button', { name: 'Yes, send for approval' })).toBeEnabled());
    expect(send).toHaveTextContent(netNow());
    expect(send).not.toHaveTextContent(trial);
    expect(screen.queryByText(/^The current figures of the run couldn't be read/)).toBeNull();
  });

  it('confirmed while the dialog is open: calculated again with the sheet, never sent without it', async () => {
    const { user, press, confirm, asked } = await setup();
    await press();
    const dialog = await warning();
    confirm();
    await user.click(within(dialog).getByRole('button', YES));
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'The attendance sheet is not confirmed' })).toBeNull());
    expect(asked.some((one) => one.startsWith('review'))).toBe(false);
  });

  it('an earlier month with a confirmed sheet and no run comes first, by its name', async () => {
    const { user, press, db, confirm, client, run } = await setup();
    await press();
    await user.click(within(await warning()).getByRole('button', { name: 'Cancel' }));
    confirm();
    await payrollApi.calculate(client, run.id);
    db.attendance.unpaidMonth = '2026-10';
    await runAction(user, 'Recalculate');
    await screen.findByRole('button', { name: /Attendance sheet:\s*Confirmed/ });
    await press();
    const confirmButton = within(await screen.findByRole('dialog')).getByRole('button', { name: 'Yes, send for approval' });
    await waitFor(() => expect(confirmButton).toBeEnabled());
    await user.click(confirmButton);
    const line = await screen.findByText(/^The October 2026 attendance sheet is confirmed but that month has no run/);
    expect(line).toHaveTextContent('delete this run, create or skip the October 2026 run');
    expect(screen.queryByText(/changed after this run was calculated/)).toBeNull();
  });
});

it('the approver reads how many, how many sheets and the overtime', async () => {
  const { client, db, run, marked } = await setup();
  const { check } = (await marked()).unconfirmed!;
  await payrollApi.calculate(client, run.id, check);
  const refused = await payrollApi.review(client, run.id);
  expect(refused.response.status).toBe(409);
  const facts = { attendance_unconfirmed_people: 6, attendance_unconfirmed_sheets: 1, attendance_unconfirmed_overtime_minutes: 90 };
  expect(submittedFacts({ request_type_code: 'payroll_run', facts } as never)).toMatchObject({ unconfirmedPeople: 6, unconfirmedSheets: 1, unconfirmedOvertime: 90 });
  expect(db.attendance.accepted.get(run.id)?.check).toBe(check);
});

it('a yes counts only for the people it was said about', () => {
  const unconfirmed = { people: 2, employees: [], check: 'a', overtime_minutes: 0 };
  const said = { people: 2, at: '2026-12-02T08:00:00Z', by: null };
  expect(isAccepted({ unconfirmed, attendance_accepted: { ...said, check: 'a' } })).toBe(true);
  expect(isAccepted({ unconfirmed, attendance_accepted: { ...said, check: 'b' } })).toBe(false);
  expect(isAccepted({ unconfirmed, attendance_accepted: null })).toBe(false);
  expect(isAccepted({ unconfirmed: null, attendance_accepted: { ...said, check: 'a' } })).toBe(false);
  expect(unpaidMonthOf({ details: [{ field: 'run', code: 'ATTENDANCE_CHANGED' }, { field: 'unpaid_month:2026-10', code: 'ATTENDANCE_CHANGED' }] } as never)).toBe('2026-10');
});
