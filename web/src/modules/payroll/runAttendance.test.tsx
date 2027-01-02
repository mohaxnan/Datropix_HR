import { todayCivilDate } from '@datropix/date-utils';
import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { approveRun, createPayrollDb, createPayrollHandlers, sendRun } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { type ConfirmedSheet, createAttendanceMock } from '@/mocks/runAttendanceMock';
import { monthOf, shiftMonth } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { lineSource } from './lineSource';
import { PayrollRunPage } from './PayrollRunPage';
import { PayslipPage } from './PayslipPage';
import { payrollApi } from './payrollApi';
import { notPricedOf } from './payrollModel';
import { readRepeats } from './runAttendance';
import type { PayLine, Payslip } from './payrollTypes';
import { closePanel, openAttendance, openNotes, openSheetState, runAction, sheetChip } from './run/runPageTestKit';

// Payroll takes attendance from the confirmed sheet (T-0149 part 4b).
vi.setConfig({ testTimeout: 30_000 });

const READ = [PERMISSION.employeeRead, PERMISSION.payrollRunRead, PERMISSION.payrollRunLock, PERMISSION.timeAttendanceRead];
const ALL = grantedPermissions([...READ, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts]);
const MONTH = monthOf(todayCivilDate());

async function setup({ calculated = true, extra = [] }: { calculated?: boolean; extra?: RequestHandler[] } = {}) {
  const people = createPeopleDb({ count: 8 });
  const db = createPayrollDb({ people });
  const run = db.runs.find((candidate) => candidate.month === MONTH)!;
  const paid = people.employees.filter((employee) => employee.legal_entity_id === run.legal_entity_id && employee.status === 'ACTIVE');
  const [first, second] = paid as [(typeof paid)[number], (typeof paid)[number]];
  let sheet: ConfirmedSheet | null = null;
  db.attendance = createAttendanceMock({ source: 'CONFIRMED_SHEET', sheet: () => sheet, overtime: new Map([[first.id, 120]]) });
  const sent: string[] = [];
  const note = http.post('*/v1/payroll/runs/:runId/review', ({ request }) => void sent.push(new URL(request.url).search));
  const client = createMockApiClient([...extra, note, ...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  const api = {
    db, run, client, first, second, sent,
    confirm: (n = 1) => {
      sheet = { version_no: n, confirmed_at: '2026-12-02T08:00:00Z', confirmed_by: second };
    },
    reopen: () => {
      sheet = null;
    },
    calculate: () => payrollApi.calculate(client, run.id),
    overtime: (minutes = 120) => payrollApi.addEntry(client, run.id, { employee_id: first.id, kind: 'OVERTIME', overtime_minutes: minutes }),
    slip: () => db.payslips.get(run.id)!.find((slip) => slip.employee_id === first.id)!,
    show: (permissions = ALL, locale: 'ar' | 'en' = 'en') => renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions, locale }),
  };
  if (calculated) await api.calculate();
  return api;
}

type Shown = ReturnType<Awaited<ReturnType<typeof setup>>['show']>;

/** Waits until the state of the sheet is read: the chip says it. */
const sheetSays = async (state: string) => waitFor(async () => expect(await sheetChip()).toHaveAccessibleName(new RegExp(`^Attendance sheet:\\s*${state}$`)));
async function send(user: Shown['user']) {
  await user.click(await screen.findByRole('button', { name: 'Send run for approval' }));
  await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Yes, send for approval' }));
}
const sar = (halalas: number) => (halalas / 100).toLocaleString('en-US', { minimumFractionDigits: 2 });

beforeEach(() => window.history.replaceState(null, '', '/'));

describe('where the run takes attendance from', () => {
  it('an open sheet: a trial, with the way to the sheet and the overtime it pays by itself', async () => {
    const api = await setup();
    const { user } = api.show();
    // One look at the chip; the rest is behind it.
    await waitFor(async () => expect(await sheetChip()).toHaveAccessibleName(/^Attendance sheet:\s*Waiting$/));
    const region = await openAttendance(user);
    expect(await region.findByText(/attendance sheet is not confirmed\. Confirm it and calculate the run again before you send it/)).toBeInTheDocument();
    expect(region.getByRole('link', { name: 'Open the attendance sheet' })).toHaveAttribute(
      'href',
      `/time/sheet?entity=${api.run.legal_entity_id}&month=${MONTH}`,
    );
    await user.click(region.getByText('Overtime from the sheet for 1 employee'));
    expect(await region.findByText(/From the sheet: 2:00 h/)).toBeInTheDocument();
    expect(region.queryByText(/both are counted/)).toBeNull();
  });

  it('a confirmed sheet: by whom, when and which version; who is left out and what an earlier month adds', async () => {
    const api = await setup({ calculated: false });
    api.confirm(3);
    api.db.attendance.leftOut.add(api.second.id);
    api.db.attendance.differences.set(api.first.id, [{ month: shiftMonth(MONTH, -1), amount: 20_000 }]);
    await api.calculate();
    const { user } = api.show();
    const region = await openAttendance(user);
    expect(await region.findByText(/^Attendance numbers come from the confirmed/)).toBeInTheDocument();
    expect(region.getByText(new RegExp(`^Confirmed by ${api.second.full_name_en} on .* · version 3$`))).toBeInTheDocument();
    expect(region.getByText('1 employee is left out of the sheet and paid with no effect from attendance')).toBeInTheDocument();
    await user.click(region.getByText('1 attendance difference from an earlier month'));
    expect(await region.findByText('+200.00', { exact: false })).toBeInTheDocument();
  });

  it('a run opened again names the days of leave that a difference holds: who, which day, what was decided (T-0293)', async () => {
    const api = await setup({ calculated: false });
    api.confirm();
    await api.calculate();
    const ref = ({ id, employee_code, full_name_ar, full_name_en }: typeof api.first) => ({ id, employee_code, full_name_ar, full_name_en });
    api.db.attendance.daysLeftAlone = [
      { employee: ref(api.first), date: '2026-11-03', status: 'PENDING' },
      { employee: ref(api.second), date: '2026-11-04', status: 'ADDED' },
    ];
    const { user } = api.show();
    const region = await openAttendance(user);
    expect(await region.findByText('2 days whose leave changed after the run was locked')).toBeInTheDocument();
    expect(region.getByText(/counts each of these days as it was before the change/)).toBeInTheDocument();
    const row = (name: string) => region.getByText(new RegExp(`^${name}`)).closest('li')!;
    expect(row(api.first.full_name_en)).toHaveTextContent(/3 November 2026|November 3, 2026|3 Nov 2026|Nov 3, 2026/);
    expect(row(api.first.full_name_en)).toHaveTextContent('The difference is not decided yet');
    expect(row(api.second.full_name_en)).toHaveTextContent('The difference goes to a later salary');
  });

  it('an empty list, or a server that does not know it, says nothing of left days', async () => {
    const api = await setup();
    const { user } = api.show();
    const region = await openAttendance(user);
    await region.findByText('Overtime from the sheet for 1 employee');
    expect(region.queryByText(/whose leave changed/)).toBeNull();
  });

  it.each([
    ['LIVE', /uses attendance as it is at calculation time/],
    ['NONE', /attendance does not affect pay: no absence/],
  ] as const)('the source %s says so, without a sheet', async (source, words) => {
    const api = await setup({ calculated: false });
    api.db.attendance.source = source;
    await api.calculate();
    const { user } = api.show();
    const region = await openAttendance(user);
    expect(await region.findByText(words)).toBeInTheDocument();
    expect(region.queryByRole('link', { name: 'Open the attendance sheet' })).toBeNull();
  });

  it('who may not open the sheet reads who confirms it', async () => {
    const api = await setup();
    const { user } = api.show(grantedPermissions([PERMISSION.employeeRead, PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts]));
    expect(await (await openSheetState(user)).findByText('Somebody with access to the attendance sheets confirms it.')).toBeInTheDocument();
  });

  describe('whom the open sheet waits for (T-0278)', () => {
    const waiting = async (over: Partial<ReturnType<typeof createAttendanceMock>> = {}) => {
      const api = await setup();
      Object.assign(api.db.attendance, { waitsFor: [api.second], monthOver: () => true, ...over });
      return api;
    };

    it('names them and reminds them once; the button is gone, and the focus is on what was said', async () => {
      const api = await waiting();
      const { user } = api.show();
      const said = await openSheetState(user);
      expect(within(said.getByRole('list', { name: 'Who can confirm the sheet' })).getAllByRole('listitem').map((one) => one.textContent)).toEqual([api.second.full_name_en]);
      await user.click(said.getByRole('button', { name: 'Remind' }));
      const done = await said.findByText('The reminder was sent to 1 person.');
      await waitFor(() => expect(done).toHaveFocus());
      expect(said.queryByRole('button', { name: 'Remind' })).toBeNull();
    });

    it('a reminder of today is said, and no second one is offered; an older one only says when', async () => {
      const api = await waiting({ remindedAt: new Date().toISOString() });
      const first = api.show();
      const today = await openSheetState(first.user);
      expect(today.getByText('A reminder was sent today. You can remind them again tomorrow.')).toBeInTheDocument();
      expect(today.queryByRole('button', { name: 'Remind' })).toBeNull();
      first.unmount();
      api.db.attendance.remindedAt = '2026-01-05T08:00:00Z';
      const older = await openSheetState(api.show().user);
      expect(older.getByText(/^Last reminder: /)).toBeInTheDocument();
      expect(older.getByRole('button', { name: 'Remind' })).toBeInTheDocument();
    });

    it('no button without the right, and none when the reader is the only one', async () => {
      const api = await waiting();
      const first = api.show(grantedPermissions(READ));
      const said = await openSheetState(first.user);
      expect(said.getByText(api.second.full_name_en!)).toBeInTheDocument();
      expect(said.queryByRole('button', { name: 'Remind' })).toBeNull();
      first.unmount();
      api.db.attendance.waitsForYou = true;
      const alone = await openSheetState(api.show().user);
      expect(alone.getByText('You can confirm the sheet too.')).toBeInTheDocument();
      expect(alone.queryByRole('button', { name: 'Remind' })).toBeNull();
    });

    it('people without an employee record are counted, not named', async () => {
      const api = await waiting({ waitsFor: [] });
      const show = http.get('*/v1/payroll/runs/:runId/attendance', () => HttpResponse.json({ source: 'CONFIRMED_SHEET', state: 'OPEN', sheets: [], overtime: [], left_out: [], differences: [], repeats_check: null, waits_for: [], waits_for_count: 3, waits_for_you: false, reminded_at: null }));
      const other = await setup({ extra: [show] });
      const said = await openSheetState(other.show().user);
      expect(said.getByText('3 people can confirm it.')).toBeInTheDocument();
      expect(api.db.attendance.waitsFor).toEqual([]);
    });

    it.each([
      ['NOT_OVER', { monthOver: () => false }, /nobody can confirm the sheet yet/],
      ['REMINDED_RECENTLY', {}, /was sent today/],
    ] as const)('refused with %s: the reason, not an error', async (code, over, words) => {
      const api = await waiting(over);
      const { user } = api.show();
      const said = await openSheetState(user);
      const button = said.getByRole('button', { name: 'Remind' });
      // Somebody else was faster.
      if (code === 'REMINDED_RECENTLY') api.db.attendance.remindedAt = new Date().toISOString();
      await user.click(button);
      expect(await said.findByRole('status')).toHaveTextContent(words);
    });

    it.each([
      ['it was sent all the same', true, false, /^A reminder was sent today\./],
      ['no reminder is recorded', false, false, /no reminder of today is recorded so far/],
      ['the state cannot be read either', false, true, /we don't know whether the reminder was sent/],
    ] as const)('a lost answer to the reminder, %s: never "not sent" (q968-1)', async (_name, stored, unreadable, words) => {
      let lost = false;
      const api = await setup({
        extra: [
          http.post('*/v1/payroll/runs/:runId/attendance/remind*', () => {
            lost = true;
            if (stored) api.db.attendance.remindedAt = new Date().toISOString();
            return HttpResponse.error();
          }),
          http.get('*/v1/payroll/runs/:runId/attendance', () => (lost && unreadable ? HttpResponse.error() : undefined)),
        ],
      });
      Object.assign(api.db.attendance, { waitsFor: [api.second], monthOver: () => true });
      const { user } = api.show();
      const said = await openSheetState(user);
      await user.click(said.getByRole('button', { name: 'Remind' }));
      const answer = await said.findByText(words);
      expect(answer).toHaveAttribute('role', 'status');
      expect(said.queryByText(/wasn't sent/)).toBeNull();
      await waitFor(() => expect(unreadable ? screen.getByRole('dialog', { name: 'Attendance sheet' }) : answer).toHaveFocus());
      expect(said.queryAllByRole('button', { name: 'Remind' })).toHaveLength(stored || unreadable ? 0 : 1);
      if (!unreadable) return;
      lost = false;
      api.db.attendance.remindedAt = new Date().toISOString();
      await user.click(said.getByRole('button', { name: 'Try again' }));
      expect(await said.findByText(/^A reminder was sent today\./)).toBeInTheDocument();
      expect(said.queryByText(words)).toBeNull();
    });

    it('confirmed meanwhile: the popover says so', async () => {
      const api = await waiting();
      const { user } = api.show();
      const said = await openSheetState(user);
      api.confirm();
      await user.click(said.getByRole('button', { name: 'Remind' }));
      expect(await said.findByText(/^Confirmed by /)).toBeInTheDocument();
      expect(said.queryByRole('button', { name: 'Remind' })).toBeNull();
      expect(said.queryByRole('list', { name: 'Who can confirm the sheet' })).toBeNull();
    });
  });

  it('not readable: the rest of the page works, and it can be tried again', async () => {
    let fails = true;
    const api = await setup({
      extra: [http.get('*/v1/payroll/runs/:runId/attendance', () => (fails ? HttpResponse.json({}, { status: 500 }) : undefined))],
    });
    const { user } = api.show();
    const region = await openAttendance(user);
    expect(await region.findByText(/can't be shown\. The rest of the page works/)).toBeInTheDocument();
    // Behind the panel.
    expect(await screen.findByRole('table', { name: 'Employee pay in this run (SAR)', hidden: true })).toBeInTheDocument();
    fails = false;
    await user.click(region.getByRole('button', { name: 'Try again' }));
    expect(await region.findByText(/attendance sheet is not confirmed/)).toBeInTheDocument();
  });

  it('explains the three choices with one example, and what to do before the first run', async () => {
    const api = await setup();
    api.db.attendance.sourceBefore = 'LIVE';
    await api.calculate();
    const { user } = api.show();
    const region = await openAttendance(user);
    await user.click(await region.findByText('How does attendance affect pay?'));
    const table = await region.findByRole('table', { name: 'What the same employee is paid with each choice' });
    expect(within(table).getAllByRole('row').map((row) => row.lastElementChild?.textContent)).toEqual(['Paid', '6,070.83', '5,800.00', '6,000.00']);
    expect(region.getByText('What changed for a company that already runs payroll here?')).toBeInTheDocument();
    await closePanel(user);
    // Behind the chip, which turns to a warning.
    expect((await openSheetState(user)).getByText(/takes attendance from another place than the last locked run did/)).toBeInTheDocument();
  });
});

describe('sending', () => {
  it('an open sheet: refused with what to do, in its order, without asking first', async () => {
    const api = await setup();
    const { user } = api.show();
    await sheetSays('Waiting');
    await user.click(screen.getByRole('button', { name: 'Send run for approval' }));
    const alert = await screen.findByRole('alert');
    expect(alert).toHaveFocus();
    expect(alert).toHaveTextContent(/The run was not sent for approval\. The .* attendance sheet is not confirmed yet\. Confirm it, calculate the run again, then send it\./);
    expect(within(alert).getByRole('link', { name: 'Open the attendance sheet' })).toBeInTheDocument();
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(api.sent).toEqual([]);
  });

  it('refused for an open sheet, confirmed, then opened again: nothing was refused for it this time (q957-2)', async () => {
    const api = await setup();
    const { user } = api.show();
    await sheetSays('Waiting');
    await user.click(screen.getByRole('button', { name: 'Send run for approval' }));
    await screen.findByText('The run was not sent for approval.');
    api.confirm();
    await runAction(user, 'Recalculate');
    await sheetSays('Confirmed');
    expect(screen.queryByText('The run was not sent for approval.')).toBeNull();
    api.reopen();
    await runAction(user, 'Recalculate');
    await sheetSays('Waiting');
    expect(screen.queryByText('The run was not sent for approval.')).toBeNull();
  });

  it('confirmed meanwhile: calculate again right there, see what changed, then it is sent', async () => {
    const api = await setup();
    const { user } = api.show();
    await sheetSays('Waiting');
    api.confirm();
    api.db.attendance.overtime.set(api.first.id, 60);
    const before = api.slip().net_amount;
    await user.click(screen.getByRole('button', { name: 'Send run for approval' }));
    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent('The attendance sheet, or where the company takes attendance from, changed after the last calculation.');
    await user.click(within(alert).getByRole('button', { name: 'Recalculate' }));
    expect(await screen.findByText(/^Recalculated\. Check what changed/)).toBeInTheDocument();
    expect(api.slip().net_amount).toBeLessThan(before);
    await sheetSays('Confirmed');
    await send(user);
    expect(await screen.findByText('The run was sent for approval.')).toBeInTheDocument();
    expect(api.run.status).toBe('REVIEWED');
  });

  it('the server refuses although the page did not know: the same words, and the dialog is gone', async () => {
    const api = await setup({ calculated: false });
    api.confirm();
    await api.calculate();
    const { user } = api.show();
    await sheetSays('Confirmed');
    api.reopen();
    await send(user);
    const alert = await screen.findByRole('alert');
    await waitFor(() => expect(alert).toHaveTextContent('Confirm it, calculate the run again, then send it.'));
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(api.run.status).toBe('CALCULATED');
  });

  it('refused for an open sheet that the page cannot read: the steps are shown all the same (q529-2)', async () => {
    const api = await setup({ extra: [http.get('*/v1/payroll/runs/:runId/attendance', () => HttpResponse.json({}, { status: 500 }))] });
    const { user } = api.show();
    await sheetSays("Can't be shown");
    await send(user);
    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent('Confirm it, calculate the run again, then send it.');
    expect(within(alert).getByRole('link', { name: 'Open the attendance sheet' })).toBeInTheDocument();
  });

  it('overtime on the sheet and by hand: the first button leads to the entries', async () => {
    const api = await setup({ calculated: false });
    api.confirm();
    await api.overtime();
    await api.calculate();
    const { user } = api.show();
    expect(await (await openAttendance(user)).findByText(/both are counted/)).toBeInTheDocument();
    await user.keyboard('{Escape}');
    await send(user);
    const dialog = await screen.findByRole('dialog', { name: 'The run was not sent: something may be paid twice' });
    expect(await within(dialog).findByText(new RegExp(api.first.full_name_en))).toBeInTheDocument();
    expect(within(dialog).getByText('Overtime from the attendance sheet: 2:00 h')).toBeInTheDocument();
    expect(within(dialog).getByText('Overtime entered by hand: 2:00 h')).toBeInTheDocument();
    const paid = api.slip().lines.find((line) => line.code === 'OVERTIME')!.amount;
    expect(within(dialog).getByText(/^In the salary now for overtime/)).toHaveTextContent(sar(paid));
    const buttons = within(dialog).getAllByRole('button').map((button) => button.textContent || button.getAttribute('aria-label'));
    expect(buttons.slice(0, 2)).toEqual(['Review the entries by hand', 'Both are right']);
    await user.click(within(dialog).getByRole('button', { name: 'Review the entries by hand' }));
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(await screen.findByRole('region', { name: 'Additions, deductions and overtime' })).toBeInTheDocument();
    expect(api.run.status).toBe('CALCULATED');
  });

  it('"both are right" is a second step with the names and amounts; only then it is sent with accept_repeats', async () => {
    const api = await setup({ calculated: false });
    api.confirm();
    await api.overtime();
    await api.calculate();
    const { user } = api.show();
    await send(user);
    await user.click(await screen.findByRole('button', { name: 'Both are right' }));
    const sure = await screen.findByRole('dialog', { name: 'Pay both and send the run?' });
    expect(within(sure).getByText(new RegExp(api.first.full_name_en))).toBeInTheDocument();
    expect(api.sent).toEqual(['']);
    await user.click(within(sure).getByRole('button', { name: 'Back' }));
    await user.click(await screen.findByRole('button', { name: 'Both are right' }));
    await user.click(await screen.findByRole('button', { name: 'Yes, pay both and send for approval' }));
    expect(await screen.findByText('The run was sent for approval.')).toBeInTheDocument();
    const { data } = await payrollApi.attendance(api.client, api.run.id);
    expect(data!.repeats_check).toBeTruthy();
    expect(api.sent).toEqual(['', `?accept_repeats=${data!.repeats_check}`]);
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('another list by then: nothing is sent, the new names are shown and asked about from the start (q529-3)', async () => {
    const api = await setup({ calculated: false });
    api.confirm();
    await api.overtime();
    await api.calculate();
    const { user } = api.show();
    await send(user);
    await user.click(await screen.findByRole('button', { name: 'Both are right' }));
    // A colleague adds a second person and calculates while the question is open.
    api.db.attendance.overtime.set(api.second.id, 60);
    await payrollApi.addEntry(api.client, api.run.id, { employee_id: api.second.id, kind: 'OVERTIME', overtime_minutes: 30 });
    await api.calculate();
    await user.click(await screen.findByRole('button', { name: 'Yes, pay both and send for approval' }));
    const again = await screen.findByRole('dialog', { name: 'The run was not sent: something may be paid twice' });
    expect(await within(again).findByText(new RegExp(api.second.full_name_en))).toBeInTheDocument();
    expect(within(again).getByRole('alert')).toHaveTextContent('Who may be paid twice changed since you looked');
    expect(within(again).queryByRole('button', { name: 'Yes, pay both and send for approval' })).toBeNull();
    expect(api.run.status).toBe('CALCULATED');
    expect(api.sent).toHaveLength(2);
    await user.click(within(again).getByRole('button', { name: 'Both are right' }));
    await user.click(await screen.findByRole('button', { name: 'Yes, pay both and send for approval' }));
    expect(await screen.findByText('The run was sent for approval.')).toBeInTheDocument();
    expect(new Set(api.sent).size).toBe(3);
  });

  it('calculated between reading the amounts and their mark: both are read again, never mixed', async () => {
    const api = await setup({ calculated: false });
    api.confirm();
    await api.overtime();
    await api.calculate();
    let reads = 0;
    const found = (await readRepeats(api.client, api.run.id, async () => {
      const payslips = api.db.payslips.get(api.run.id)!;
      reads += 1;
      if (reads === 1) {
        await api.overtime(60);
        await api.calculate();
      }
      return { ok: true, data: { payslips } };
    }))!;
    expect(reads).toBe(2);
    expect(found.people[0]!.overtime).toMatchObject({ sheet: 120, entered: 180 });
    expect(found.mark).toBe((await payrollApi.attendance(api.client, api.run.id)).data!.repeats_check);
  });

  it('nobody is paid twice any more: back to the normal question', async () => {
    let meddle: (() => Promise<unknown>) | null = null;
    const api = await setup({
      calculated: false,
      extra: [
        http.get('*/v1/payroll/runs/:runId/attendance', async () => {
          const now = meddle;
          meddle = null;
          await now?.();
        }),
      ],
    });
    api.confirm();
    await api.overtime();
    await api.calculate();
    const { user } = api.show();
    await sheetSays('Confirmed');
    // The colleague deletes the entry after the refusal, before the list is read.
    meddle = async () => {
      api.db.entries.length = 0;
      await api.calculate();
    };
    await send(user);
    await waitFor(() => expect(api.slip().warnings).not.toContain('OVERTIME_TWICE'));
    await user.click(within(await screen.findByRole('dialog', { name: /^Send/ })).getByRole('button', { name: 'Yes, send for approval' }));
    expect(await screen.findByText('The run was sent for approval.')).toBeInTheDocument();
  });

  it('days added by hand beside a difference that pays a day back: both with their amounts', async () => {
    const api = await setup({ calculated: false });
    api.confirm();
    api.db.attendance.overtime.clear();
    api.db.attendance.differences.set(api.first.id, [{ month: shiftMonth(MONTH, -1), amount: 20_000 }]);
    await payrollApi.addEntry(api.client, api.run.id, { employee_id: api.first.id, kind: 'ADDITION', days: 1, note: 'Forgotten day' });
    await api.calculate();
    const { user } = api.show();
    await send(user);
    const dialog = await screen.findByRole('dialog', { name: /something may be paid twice/ });
    const added = api.slip().lines.find((line) => line.code === 'WORK_DAYS_ADDED')!.amount;
    expect(await within(dialog).findByText(/^Days added by hand \(1 day\)/)).toHaveTextContent(sar(added));
    expect(within(dialog).getByText(/^Attendance difference/)).toHaveTextContent('+200.00');
  });

  it('the amounts cannot be read: nothing can be accepted unseen', async () => {
    let fails = false;
    const api = await setup({
      calculated: false,
      extra: [http.get('*/v1/payroll/runs/:runId/payslips', () => (fails ? HttpResponse.json({}, { status: 500 }) : undefined))],
    });
    api.confirm();
    await api.overtime();
    await api.calculate();
    const { user } = api.show();
    await sheetSays('Confirmed');
    await screen.findByRole('table', { name: 'Employee pay in this run (SAR)' });
    fails = true;
    await send(user);
    const dialog = await screen.findByRole('dialog', { name: /something may be paid twice/ });
    expect(await within(dialog).findByText(/can't be shown, so the run can't be sent now/)).toBeInTheDocument();
    expect(within(dialog).queryByRole('button', { name: 'Both are right' })).toBeNull();
    fails = false;
    await user.click(within(dialog).getByRole('button', { name: 'Try again' }));
    expect(await within(dialog).findByRole('button', { name: 'Both are right' })).toBeInTheDocument();
  });
});

describe('locking', () => {
  it('the sheet changed after sending: the run is back at Calculated, and the words say why', async () => {
    const api = await setup({ calculated: false });
    api.confirm();
    await api.calculate();
    approveRun(api.db, api.run.id);
    const { user } = api.show();
    api.confirm(2);
    await user.click(await screen.findByRole('button', { name: 'Lock run' }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Yes, lock the run' }));
    const alert = await screen.findByRole('alert');
    await waitFor(() => expect(alert).toHaveTextContent('The attendance sheet, or where the company takes attendance from, changed'));
    expect(within(alert).getByRole('button', { name: 'Recalculate' })).toBeInTheDocument();
    expect(api.run.status).toBe('CALCULATED');
  });
});

describe('walk 10, the small ones', () => {
  it('a sent run no longer asks to review attendance before sending (s2)', async () => {
    const api = await setup({ calculated: false });
    api.confirm();
    await api.calculate();
    const slip = api.slip();
    Object.assign(slip.facts, { missing_punch_days: 2 });
    Object.assign(slip.facts.attendance!, { not_priced: ['MISSING_PUNCH'] });
    slip.warnings = ['ATTENDANCE_NOT_PRICED'];
    const open = api.show();
    await screen.findByRole('table');
    expect((await openNotes(open.user)).getByText(/^Some attendance changed no pay\. Employees: 1\..*Review it before sending the run for approval\.$/)).toBeInTheDocument();
    open.unmount();
    sendRun(api.db, api.run);
    const closed = api.show();
    await screen.findByRole('table');
    expect((await openNotes(closed.user)).getByText(/^Some attendance changed no pay\. Employees: 1\..*The run was sent without it.*settle it by hand\.$/)).toBeInTheDocument();
    expect(screen.queryByText(/Review it before sending the run/)).toBeNull();
  });

  it('the comparison with last month failed once: said so with "try again", which then shows it (s5)', async () => {
    let fail = true;
    const api = await setup({
      extra: [
        http.get('*/v1/payroll/runs/:runId/summary', () => {
          if (!fail) return undefined;
          fail = false;
          return HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: null, details: [] } }, { status: 500 });
        }),
      ],
    });
    const { user } = api.show();
    const again = await screen.findByRole('button', { name: 'Try again' });
    expect(screen.getByText('The comparison with the previous month failed.')).toBeInTheDocument();
    await user.click(again);
    await waitFor(() => expect(screen.queryByText('The comparison with the previous month failed.')).toBeNull());
    expect(screen.queryByRole('button', { name: 'Try again' })).toBeNull();
  });
});

describe('adding overtime', () => {
  it('warns before saving when the sheet already pays overtime of this employee', async () => {
    const api = await setup();
    const { user } = api.show();
    const buttons = await screen.findAllByRole('button', { name: new RegExp(`^Add: Hours .*${api.first.full_name_en}`) });
    await user.click(buttons.find((button) => button.dataset.add === 'OVERTIME')!);
    const dialog = within(await screen.findByRole('dialog'));
    const warning = await dialog.findByText(/has overtime accepted on the attendance sheet \(2:00 h\)/);
    // Beside the hours, before the note and the files: in sight before saving (walk 10, fault 5).
    const hours = dialog.getByLabelText(/^Overtime hours/);
    const note = dialog.getByLabelText(/^Note/);
    expect(hours.compareDocumentPosition(warning) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(warning.compareDocumentPosition(note) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it('for somebody without it: only the hint; from live attendance: nothing', async () => {
    const api = await setup();
    const open = async (user: Shown['user']) => {
      const buttons = await screen.findAllByRole('button', { name: new RegExp(`^Add: Hours .*${api.second.full_name_en}`) });
      await user.click(buttons.find((button) => button.dataset.add === 'OVERTIME')!);
      return screen.findByRole('dialog');
    };
    const shown = api.show();
    expect(await within(await open(shown.user)).findByText(/^Overtime accepted on the attendance sheet is counted by itself/)).toBeInTheDocument();
    shown.unmount();
    api.db.attendance.source = 'LIVE';
    await api.calculate();
    const dialog = await open(api.show().user);
    await within(dialog).findByLabelText(/hours/i);
    expect(within(dialog).queryByText(/attendance sheet/)).toBeNull();
  });
});

describe('the payslip', () => {
  it('says what was found on days exempt from deductions, and that nothing was deducted (T-0284)', async () => {
    const api = await setup({ calculated: false });
    api.confirm();
    api.db.attendance.exempt.set(api.first.id, { days: 2, absent_x100: 150, late_minutes: 35, early_leave_minutes: 0, short_minutes: 0, missing_punch_days: 0 });
    await api.calculate();
    renderScreen(<PayslipPage runId={api.run.id} employeeId={api.first.id} />, { client: api.client, permissions: ALL, locale: 'en' });
    const part = within(await screen.findByRole('region', { name: 'Exempt days: nothing deducted for attendance' }));
    expect(part.getByText('Found on 2 of the exempt days:')).toBeInTheDocument();
    expect(part.getAllByRole('definition').map((one) => one.textContent)).toEqual(['1.5', '35']);
  });

  it('names the lines, where the attendance came from and what changed no pay', async () => {
    const api = await setup({ calculated: false });
    api.confirm();
    api.db.attendance.differences.set(api.first.id, [{ month: '2026-10', amount: 0 }]);
    await api.calculate();
    const slip = api.slip();
    Object.assign(slip.facts, { early_leave_minutes: 40, short_minutes: 60, missing_punch_days: 2 });
    Object.assign(slip.facts.attendance!, { excused_days: 1, overtime_waiting_minutes: 90, not_priced: ['MISSING_PUNCH', 'OVERTIME'] });
    slip.warnings = ['ATTENDANCE_NOT_PRICED'];
    slip.lines.push(
      { code: 'EARLY_LEAVE', kind: 'DEDUCTION', amount: 1_667, quantity: 40, unit: 'MINUTES', rate_bp: null },
      { code: 'SHORT_HOURS', kind: 'DEDUCTION', amount: 2_500, quantity: 60, unit: 'MINUTES', rate_bp: null },
    );
    renderScreen(<PayslipPage runId={api.run.id} employeeId={api.first.id} />, { client: api.client, permissions: ALL, locale: 'en' });
    const deductions = await screen.findByRole('table', { name: 'Deductions' });
    expect(within(deductions).getByRole('row', { name: /^Early Departure.*16\.67/ })).toBeInTheDocument();
    expect(within(deductions).getByRole('row', { name: /^Short hours.*25\.00/ })).toBeInTheDocument();
    expect(screen.getByText('Attendance comes from the confirmed sheet.')).toBeInTheDocument();
    expect(screen.getByText(/^Of these, from the attendance sheet/)).toHaveTextContent('2:00');
    expect(screen.getByText(/attendance difference of .* does not change the amount/)).toBeInTheDocument();
    // What was deducted is not repeated as "changed no pay".
    expect(screen.getByText(/^Some attendance changed no pay\./)).toHaveTextContent(
      'Some attendance changed no pay. Days with a missing punch: 2 · Overtime not paid: 1:30 h. Review it before approval.',
    );
  });

  it('the line of a difference opens its days and reasons, for whoever may read the sheet (walk 10, s1)', async () => {
    const day = (status: 'PRESENT' | 'ABSENT') => ({
      status,
      absence_excused: false,
      check_in: null,
      check_out: null,
      early_leave_minutes: 0,
      late_minutes: 0,
      leave_type_code: null,
      minutes_waived: false,
      missing_punch: false,
      overtime_accepted_minutes: 0,
      overtime_refused_minutes: 0,
      overtime_waiting_minutes: 0,
      short_minutes: 0,
    });
    const read = vi.fn();
    const api = await setup({
      calculated: false,
      extra: [
        http.get('*/v1/time/sheet-differences/:id', ({ params }) => {
          read(params.id);
          return HttpResponse.json({ id: params.id, work_date: '2026-10-14', before: day('ABSENT'), after: day('PRESENT'), cause: 'LEAVE_APPROVED', reason: 'إجازة اعتُمدت بعد التأكيد', employee: api.first });
        }),
      ],
    });
    api.confirm();
    api.db.attendance.differences.set(api.first.id, [{ month: '2026-10', amount: 20_000 }]);
    await api.calculate();
    const page = <PayslipPage runId={api.run.id} employeeId={api.first.id} />;
    const without = renderScreen(page, { client: api.client, permissions: ALL, locale: 'en' });
    await screen.findByText('Attendance comes from the confirmed sheet.');
    expect(screen.queryByText(/^The 1 day of the difference of/)).toBeNull();
    without.unmount();

    const { user } = renderScreen(page, { client: api.client, permissions: grantedPermissions([...READ, PERMISSION.timeSheetReview]), locale: 'en' });
    const fold = await screen.findByText(/^The 1 day of the difference of October 2026/);
    expect(read).not.toHaveBeenCalled();
    await user.click(fold);
    expect(await screen.findByText(/^Was: Absent/)).toBeInTheDocument();
    expect(screen.getByText(/^Now: Present/)).toBeInTheDocument();
    expect(screen.getByText(/إجازة اعتُمدت بعد التأكيد/)).toBeInTheDocument();
    expect(read).toHaveBeenCalledTimes(1);
  });

  it('a payslip from before says nothing about a sheet', () => {
    const facts = { absent_days: 0, late_minutes: 0, unpaid_leave_days: 0, overtime_minutes: 0, attendance_computed_to: null, early_leave_minutes: 5 } as Payslip['facts'];
    expect(notPricedOf({ facts })).toEqual({ early: 5, short: 0, missing: 0, overtime: 0 });
  });

  it('every line names its place', async () => {
    const api = await setup();
    const line = (code: string, name_ar?: string) => ({ code, kind: 'EARNING', name_ar }) as PayLine;
    const { facts } = api.slip();
    expect(lineSource(line('OVERTIME'), [], facts)).toBe('sheet');
    expect(lineSource(line('OVERTIME'), [], { ...facts, overtime_minutes: 60 })).toBe('sheetAndEntered');
    expect(lineSource(line('OVERTIME'), [])).toBe('entered');
    expect(lineSource(line('ATTENDANCE_DIFFERENCE_2026_11', 'فرق حضور نوفمبر 2026'), [], facts)).toBe('difference');
    expect(lineSource(line('EARLY_LEAVE'), [])).toBe('attendance');
  });
});
