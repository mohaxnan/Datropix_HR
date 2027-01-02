import { todayCivilDate } from '@datropix/date-utils';
import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { ApiFailure } from '@/lib/apiResult';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { approveRun, createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { monthOf } from '@/modules/leave/leaveModel';
import { renderScreen } from '@/test/fakeApi';
import { PayrollRunPage } from './PayrollRunPage';
import { type LateChanges, lateDifferences, lateNow, latePeopleOf, lockRefusalOf } from './lateChanges';
import { payrollApi } from './payrollApi';
import type { PayrollRun, Payslip } from './payrollTypes';
import { closePanel, openLine } from './run/runPageTestKit';

// The pay changed after the calculation: sending (T-0217) and locking (T-0219) are refused with who and why.
vi.setConfig({ testTimeout: 30_000 });

const READ = [PERMISSION.employeeRead, PERMISSION.payrollRunRead, PERMISSION.payrollRunLock];
const ALL = grantedPermissions([...READ, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts]);

async function setup(extra: RequestHandler[] = []) {
  const people = createPeopleDb({ count: 8 });
  const db = createPayrollDb({ people });
  const client = createMockApiClient([...extra, ...createPeopleHandlers(people), ...createPayrollHandlers(db)]);
  const run = db.runs.find((candidate) => candidate.month === monthOf(todayCivilDate()))!;
  await payrollApi.calculate(client, run.id);
  const slip = db.payslips.get(run.id)![0]!;
  const person = people.employees.find((employee) => employee.id === slip.employee_id)!;
  return {
    db,
    run,
    person,
    net: slip.net_amount,
    netNow: () => db.payslips.get(run.id)!.find((one) => one.employee_id === person.id)!.net_amount,
    /** An allowance of 300 is added to his pay: 300 more, without a new GOSI share. */
    raise: () =>
      payrollApi.addComponent(client, person.id, {
        name_ar: 'بدل تجريبي',
        name_en: 'Test allowance',
        amount: 30_000,
        effective_from: run.period_start,
      }),
    show: (permissions = ALL, locale: 'ar' | 'en' = 'ar') => renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions, locale }),
  };
}

type User = ReturnType<Awaited<ReturnType<typeof setup>>['show']>['user'];

async function send(user: User) {
  await user.click(await screen.findByRole('button', { name: 'إرسال المسير للموافقة' }));
  await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'نعم، أرسل للموافقة' }));
}

async function lock(user: User) {
  await user.click(await screen.findByRole('button', { name: 'Lock run' }));
  await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Yes, lock the run' }));
}

const refusal = (path: 'review' | 'lock', details: { field: string; code: string }[]) =>
  http.post(`*/v1/payroll/runs/:runId/${path}`, () =>
    HttpResponse.json({ error: { code: 'CONFLICT', message: 'x', request_id: null, details } }, { status: 409 }),
  );

const sar = (halalas: number) => (halalas / 100).toLocaleString('en-US', { minimumFractionDigits: 2 });

beforeEach(() => window.history.replaceState(null, '', '/'));

describe('sending a run whose pay changed', () => {
  it('names who and why, calculates right there, then shows by how much; after that it can be sent', async () => {
    const api = await setup();
    const { user } = api.show();
    await screen.findByRole('button', { name: 'إرسال المسير للموافقة' });
    await api.raise();
    await send(user);

    // One line on the page; who and why in its panel.
    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent('لم يُرسل المسير للموافقة. تغيّر راتب موظف واحد بعد آخر حساب.');
    expect(screen.queryByRole('dialog')).toBeNull();
    await waitFor(() => expect(alert).toHaveFocus());
    expect(api.run.status).toBe('CALCULATED');
    const details = await openLine(user, 'التفاصيل');
    expect(await details.findByRole('listitem')).toHaveTextContent(`${api.person.full_name_ar} (${api.person.employee_code}): تغيّر الراتب أو البدلات`);
    await closePanel(user);

    // Sending is not offered until the totals are new (T-0230).
    expect(screen.queryByRole('button', { name: 'إرسال المسير للموافقة' })).toBeNull();

    // One button on the page, in the line.
    expect(screen.getAllByRole('button', { name: 'أعد الحساب' })).toHaveLength(1);
    await user.click(within(alert).getByRole('button', { name: 'أعد الحساب' }));
    const title = await screen.findByText('أُعيد الحساب. راجع ما تغيّر قبل إرسال المسير للموافقة.');
    expect(api.netNow()).toBe(api.net + 30_000);
    expect(title.closest('[role=status]')).toHaveFocus();
    const row = (await openLine(user, 'التفاصيل')).getByText(/^الصافي كان/);
    expect(row).toHaveTextContent(`كان ${sar(api.net)}، وصار ${sar(api.net + 30_000)} (+300.00 ر.س)`);
    await closePanel(user);

    await send(user);
    expect(await screen.findByText('أُرسل المسير للموافقة.')).toBeInTheDocument();
    expect(screen.queryByText(/^الصافي كان/)).toBeNull();
    expect(api.run.status).toBe('REVIEWED');
  });

  describe('something was decided after the calculation that only may move the pay (T-0290)', () => {
    const SAYS = /^اعتُمد بعد آخر حساب ما قد يغيّر الرواتب\. يتحقق النظام من ذلك عند إرسال المسير للموافقة\.$/;
    const possible = async () => {
      const api = await setup();
      Object.assign(api.run, { needs_recalculation: true, recalculation: 'POSSIBLE' });
      return api;
    };

    it('sending and calculating stand side by side with one sentence, and it is sent when nothing moved', async () => {
      const api = await possible();
      const { user } = api.show();
      expect(await screen.findByText(SAYS)).toBeInTheDocument();
      expect(screen.getAllByRole('button', { name: 'أعد الحساب' })).toHaveLength(1);
      expect(screen.queryByText(/أعد الحساب قبل إرسال المسير/)).toBeNull();
      await user.click(screen.getByRole('button', { name: 'إجراءات أخرى على المسير' }));
      expect(screen.queryByRole('menuitem', { name: 'أعد الحساب' })).toBeNull();
      await user.keyboard('{Escape}');
      await send(user);
      expect(await screen.findByText('أُرسل المسير للموافقة.')).toBeInTheDocument();
      expect(api.run.status).toBe('REVIEWED');
      expect(screen.queryByText(SAYS)).toBeNull();
    });

    it('the link of the lists opens the question of sending', async () => {
      const api = await possible();
      window.history.replaceState(null, '', '/payroll/runs/x?ask=send');
      api.show();
      expect(await screen.findByRole('button', { name: 'نعم، أرسل للموافقة' })).toBeInTheDocument();
    });

    it('calculated again, the sentence and the second button are gone', async () => {
      const api = await possible();
      const { user } = api.show();
      await user.click(await screen.findByRole('button', { name: 'أعد الحساب' }));
      await waitFor(() => expect(screen.queryByText(SAYS)).toBeNull());
      expect(screen.queryByRole('button', { name: 'أعد الحساب' })).toBeNull();
      expect(screen.getByRole('button', { name: 'إرسال المسير للموافقة' })).toBeEnabled();
    });

    it('refused because the pay moved: the people are named, and only calculating is offered', async () => {
      const api = await possible();
      const { user } = api.show();
      await screen.findByText(SAYS);
      await api.raise();
      Object.assign(api.run, { needs_recalculation: true, recalculation: 'POSSIBLE' });
      await send(user);
      const alert = await screen.findByRole('alert');
      expect(alert).toHaveTextContent('لم يُرسل المسير للموافقة. تغيّر راتب موظف واحد بعد آخر حساب.');
      expect(within(alert).getByRole('button', { name: 'أعد الحساب' })).toBeEnabled();
      expect(screen.getAllByRole('button', { name: 'أعد الحساب' })).toHaveLength(1);
      expect(screen.queryByRole('button', { name: 'إرسال المسير للموافقة' })).toBeNull();
      expect(screen.queryByText(SAYS)).toBeNull();
      expect(await (await openLine(user, 'التفاصيل')).findByRole('listitem')).toHaveTextContent(api.person.full_name_ar);
    });

    it.each([['NEEDED'], [undefined]] as const)('%s: it is calculated first, as before', async (recalculation) => {
      const api = await setup();
      Object.assign(api.run, { needs_recalculation: true, recalculation });
      api.show();
      expect(await screen.findByText(/أعد الحساب قبل إرسال المسير/)).toBeInTheDocument();
      expect(screen.queryByRole('button', { name: 'إرسال المسير للموافقة' })).toBeNull();
      expect(screen.queryByText(SAYS)).toBeNull();
    });
  });

  it('calculated elsewhere, then the pay changes again: nothing was refused for that yet (q957-2)', async () => {
    const closed = { error: { code: 'CONFLICT', message: 'x', request_id: null, details: [{ field: 'status', code: 'RUN_NOT_OPEN' }] } };
    let elsewhere = false;
    const api = await setup([http.post('*/v1/payroll/runs/:runId/calculate', () => (elsewhere ? HttpResponse.json(closed, { status: 409 }) : undefined))]);
    const { user } = api.show();
    await screen.findByRole('button', { name: 'إرسال المسير للموافقة' });
    await api.raise();
    await send(user);
    const alert = await screen.findByText(/^لم يُرسل المسير للموافقة/);
    // The page learns of the newer calculation, and of a change after it, from its next answer.
    elsewhere = true;
    api.run.calculated_at = '2099-01-01T00:00:00Z';
    api.run.needs_recalculation = true;
    await user.click(screen.getByRole('button', { name: 'أعد الحساب' }));
    await waitFor(() => expect(alert).not.toBeInTheDocument());
    expect(screen.queryByText(/^لم يُرسل المسير للموافقة/)).toBeNull();
  });

  it('the payslips cannot be read: the calculation still counts, and the words say what is missing', async () => {
    const changed = { field: 'employee:EMP-0001', code: 'LOAN_CHANGED' };
    let refused = false;
    const api = await setup([
      http.post('*/v1/payroll/runs/:runId/review', () => {
        refused = true;
        api.run.needs_recalculation = true;
        return HttpResponse.json(
          { error: { code: 'CONFLICT', message: 'x', request_id: null, details: [{ field: 'run', code: 'INPUTS_CHANGED' }, changed] } },
          { status: 409 },
        );
      }),
      http.get('*/v1/payroll/runs/:runId/payslips', () => (refused ? HttpResponse.json({}, { status: 500 }) : undefined)),
    ]);
    const { user } = api.show();
    await send(user);
    await user.click(within(await screen.findByRole('alert')).getByRole('button', { name: 'أعد الحساب' }));
    await screen.findByText('أُعيد الحساب. راجع ما تغيّر قبل إرسال المسير للموافقة.');
    expect((await openLine(user, 'التفاصيل')).getByText('تعذّر عرض الفرق لكل موظف. راجع الأرقام في الجدول.')).toBeInTheDocument();
    expect(api.run.needs_recalculation).toBe(false);
  });

  it('many people: the first ten, then all of them', async () => {
    const people = Array.from({ length: 12 }, (_, i) => ({ field: `employee:X-${i + 1}`, code: 'ATTENDANCE_CHANGED' }));
    const api = await setup([refusal('review', [{ field: 'run', code: 'INPUTS_CHANGED' }, ...people])]);
    const { user } = api.show();
    await send(user);
    expect(await screen.findByRole('alert')).toHaveTextContent('تغيّرت رواتب 12 موظفًا بعد آخر حساب.');
    const alert = await openLine(user, 'التفاصيل');
    expect(alert.getAllByRole('listitem')).toHaveLength(10);
    await user.click(alert.getByRole('button', { name: 'اعرض الكل (12)' }));
    expect(alert.getAllByRole('listitem')).toHaveLength(12);
  });
});

describe('locking a run whose pay changed', () => {
  it('names who and why, and the page shows the run back at Calculated, to be calculated and sent again', async () => {
    const api = await setup();
    approveRun(api.db, api.run.id);
    const { user } = api.show(ALL, 'en');
    await screen.findByRole('button', { name: 'Lock run' });
    await api.raise();
    await lock(user);
    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent('The run was not locked and went back to Calculated.');
    const details = await openLine(user, 'Details');
    await waitFor(() => expect(details.getByRole('listitem')).toHaveTextContent(`(${api.person.employee_code}): salary or allowances changed`));
    expect(details.getByText(/It can be locked after the new approval\./)).toBeInTheDocument();
    await closePanel(user);
    expect(screen.queryByRole('button', { name: 'Lock run' })).toBeNull();
    await user.click(within(alert).getByRole('button', { name: 'Recalculate' }));
    await screen.findByText(/^Recalculated\. Check what changed/);
    expect((await openLine(user, 'Details')).getByText(/^Net was/)).toHaveTextContent('(+300.00 SAR)');
    await closePanel(user);
    expect(screen.getByRole('button', { name: 'Send run for approval' })).toBeEnabled();
  });

  it('refused on a page that shows an older calculation: the reason stays (q957-2)', async () => {
    const api = await setup();
    approveRun(api.db, api.run.id);
    const { user } = api.show(ALL, 'en');
    await screen.findByRole('button', { name: 'Lock run' });
    // Opened, calculated and approved again elsewhere, then his pay changed.
    api.run.calculated_at = '2099-01-01T00:00:00Z';
    await api.raise();
    await lock(user);
    expect(await screen.findByRole('alert')).toHaveTextContent('The run was not locked and went back to Calculated.');
    expect((await openLine(user, 'Details')).getByRole('listitem')).toHaveTextContent(`(${api.person.employee_code})`);
  });

  it('who may lock but not calculate reads who does it', async () => {
    const api = await setup();
    await api.raise();
    approveRun(api.db, api.run.id);
    const { user } = api.show(grantedPermissions(READ), 'en');
    await lock(user);
    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent('Someone who may manage payroll runs recalculates it');
    expect(screen.queryByRole('button', { name: 'Recalculate' })).toBeNull();
  });
});

describe('somebody saves changes while the run is checked', () => {
  /** Refused once as busy; the second press goes through to the mock server. */
  const busyOnce = (path: 'review' | 'lock') => {
    let asked = 0;
    return http.post(`*/v1/payroll/runs/:runId/${path}`, () =>
      ++asked === 1
        ? HttpResponse.json({ error: { code: 'CONFLICT', message: 'x', request_id: null, details: [{ field: 'run', code: 'PAYROLL_BUSY' }] } }, { status: 409 })
        : undefined,
    );
  };

  it('not sent: says so in the dialog, the run is as it was, and the same button sends it', async () => {
    const api = await setup([busyOnce('review')]);
    const { user } = api.show();
    await send(user);
    const dialog = within(await screen.findByRole('dialog'));
    expect(await dialog.findByRole('alert')).toHaveTextContent(/^تتغيّر الآن بيانات تؤثر في رواتب هذا المسير، فلم يُرسل للموافقة/);
    expect(dialog.getAllByRole('alert')).toHaveLength(1);
    expect(api.run).toMatchObject({ status: 'CALCULATED', needs_recalculation: false });
    await user.click(dialog.getByRole('button', { name: 'نعم، أرسل للموافقة' }));
    expect(await screen.findByText('أُرسل المسير للموافقة.')).toBeInTheDocument();
    expect(api.run.status).toBe('REVIEWED');
  });

  it('not locked: the same, and the run stays approved', async () => {
    const api = await setup([busyOnce('lock')]);
    approveRun(api.db, api.run.id);
    const { user } = api.show(ALL, 'en');
    await lock(user);
    const dialog = within(await screen.findByRole('dialog'));
    expect(await dialog.findByRole('alert')).toHaveTextContent(/being changed right now, so it was not locked/);
    expect(api.run.status).toBe('APPROVED');
    await user.click(dialog.getByRole('button', { name: 'Yes, lock the run' }));
    await waitFor(() => expect(api.run.status).toBe('LOCKED'));
  });
});

describe('reading the refusal', () => {
  const failure = (details: ApiFailure['details']): ApiFailure => ({ kind: 'error', code: 'CONFLICT', requestId: null, details });
  const changed = { field: 'run', code: 'INPUTS_CHANGED' };

  it('each person once with every reason; a reason we do not know is "another reason"', () => {
    const people = latePeopleOf(
      failure([
        changed,
        { field: 'employee:A', code: 'WAGE_CHANGED' },
        { field: 'employee:B', code: 'EMPLOYEE_ADDED' },
        { field: 'employee:A', code: 'LOAN_CHANGED' },
        { field: 'employee:C', code: 'SOMETHING_NEW' },
        { field: 'employee:D', code: 'SETTLED_BY_HAND' },
      ]),
    );
    expect(people).toEqual([
      { code: 'A', reasons: ['WAGE_CHANGED', 'LOAN_CHANGED'] },
      { code: 'B', reasons: ['EMPLOYEE_ADDED'] },
      { code: 'C', reasons: ['PAY_CHANGED'] },
      { code: 'D', reasons: ['SETTLED_BY_HAND'] },
    ]);
  });

  it('other refusals stay what they are; entries changed at the lock names nobody', () => {
    const entries = failure([{ field: 'run', code: 'ENTRIES_CHANGED' }]);
    expect(latePeopleOf(entries)).toBeNull();
    expect(lockRefusalOf(entries)).toEqual([]);
    expect(lockRefusalOf(failure([{ field: 'status', code: 'NOT_APPROVED' }]))).toBeNull();
    expect(lockRefusalOf(failure([changed]))).toEqual([]);
  });

  it('belongs to one calculation: a later change does not bring it back after a newer one', () => {
    const run = (calculated_at: string, needs_recalculation: boolean) => ({ status: 'CALCULATED', calculated_at, needs_recalculation }) as PayrollRun;
    const late: LateChanges = { step: 'refused', at: 'send', people: [], count: 1, calculatedAt: '2026-12-02T08:00:00Z' };
    expect(lateNow(late, run('2026-12-02T08:00:00Z', true))).toBe(late);
    expect(lateNow(late, run('2026-12-02T08:00:00.000000Z', true))).toBe(late);
    expect(lateNow(late, run('2026-12-02T09:00:00Z', false))).toBeNull();
    expect(lateNow(late, run('2026-12-02T09:00:00Z', true))).toBeNull();
  });

  it('before and after: who came, who left, and who moved without being named', () => {
    const slip = (employee_code: string, net_amount: number) => ({ employee_code, net_amount }) as Payslip;
    expect(
      lateDifferences(
        [
          { code: 'A', reasons: ['GOSI_CHANGED'] },
          { code: 'B', reasons: ['EMPLOYEE_ADDED'] },
          { code: 'C', reasons: ['EMPLOYEE_REMOVED'] },
        ],
        [slip('A', 100), slip('C', 300), slip('D', 400), slip('E', 500)],
        [slip('A', 100), slip('B', 200), slip('D', 390), slip('E', 500)],
      ),
    ).toEqual([
      { code: 'A', reasons: ['GOSI_CHANGED'], before: 100, after: 100 },
      { code: 'B', reasons: ['EMPLOYEE_ADDED'], before: null, after: 200 },
      { code: 'C', reasons: ['EMPLOYEE_REMOVED'], before: 300, after: null },
      { code: 'D', reasons: [], before: 400, after: 390 },
    ]);
  });
});
