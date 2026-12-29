import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { approveRun, calculate, createPayrollDb, createPayrollHandlers, sendRun } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { isDeletable } from './DeleteRun';
import { payrollApi } from './payrollApi';
import { PayrollRunPage } from './PayrollRunPage';
import { PayrollRunsPage } from './PayrollRunsPage';
import { closePanel, openNotes, runAction, runActions } from './run/runPageTestKit';

vi.setConfig({ testTimeout: 20_000 });

const HR = grantedPermissions([PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts, PERMISSION.employeeRead]);
const BUTTON = 'حذف المسير';
const CONFIRM = 'احذف المسير نهائيًا';
const SURE = 'أفهم أن المسير يُحذف نهائيًا';

function setup({ calculated = true, extra = [] as RequestHandler[] } = {}) {
  const people = createPeopleDb({ count: 4 });
  const payroll = createPayrollDb({ people });
  const run = payroll.runs.find(({ status }) => status === 'DRAFT')!;
  if (calculated) calculate(payroll, run);
  const client = createMockApiClient([...extra, ...createPeopleHandlers(people), ...createPayrollHandlers(payroll)]);
  return { client, payroll, run, employee: people.employees[0]!.id };
}

async function openDialog(api: ReturnType<typeof setup>) {
  const { user } = renderScreen(<PayrollRunPage runId={api.run.id} />, { client: api.client, permissions: HR });
  await runAction(user, BUTTON);
  return { user, dialog: within(await screen.findByRole('dialog')) };
}

beforeEach(() => window.history.replaceState(null, '', '/payroll/runs/x'));

describe('deleting a run that was never sent (T-0226)', () => {
  it('shows what goes, what is free again and the later runs, and deletes after a conscious yes', async () => {
    const api = setup();
    await payrollApi.addEntry(api.client, api.run.id, { employee_id: api.employee, kind: 'ADDITION', code: 'BONUS', amount: 10_000, note: 'x' });
    const later = { ...api.run, id: '90000000-0000-4000-8000-00000000ffff', month: '2099-01', status: 'REVIEWED' as const };
    api.payroll.runs.push(later);
    api.payroll.payslips.set(later.id, api.payroll.payslips.get(api.run.id)!);
    api.payroll.held = new Map([[api.run.id, { loan_installments: 2, corrections: 1 }]]);
    const { user, dialog } = await openDialog(api);

    expect(await dialog.findByText(`الرواتب المحسوبة: ${api.run.employee_count}`)).toBeInTheDocument();
    expect(dialog.getByText('الإضافات والاستقطاعات والعمل الإضافي المدخلة في المسير: 1')).toBeInTheDocument();
    expect(dialog.getByText('أقساط السلف واستردادها: 2')).toBeInTheDocument();
    expect(dialog.getByText('فروقات تصحيح قسائم سابقة: 1')).toBeInTheDocument();
    expect(dialog.queryByText(/^الجزاءات/)).toBeNull();
    expect(dialog.getByText(/النظام لا يحوّل الرواتب/)).toBeInTheDocument();
    const runs = within(dialog.getByRole('list', { name: 'مسيرات لاحقة تتأثر' }));
    expect(runs.getByText(/أُرسل من قبل/)).toBeInTheDocument();

    // Without the tick nothing is sent.
    await user.click(dialog.getByRole('button', { name: CONFIRM }));
    expect(dialog.getByRole('alert')).toHaveTextContent('ضع علامة على هذا الإقرار أولًا.');
    expect(api.payroll.runs).toContain(api.run);

    await user.click(dialog.getByRole('checkbox', { name: SURE }));
    await user.click(dialog.getByRole('button', { name: CONFIRM }));
    await waitFor(() => expect(window.location.pathname).toBe('/payroll/runs'));
    expect(api.payroll.runs).not.toContain(api.run);
    expect(api.payroll.entries).toHaveLength(0);
  });

  it('says how many attendance differences wait again, only when there are any (T-0231 1d)', async () => {
    const api = setup();
    api.payroll.held = new Map([[api.run.id, { attendance_differences: 2 }]]);
    const first = await openDialog(api);
    expect(await first.dialog.findByText('فرقا حضور ينتظران من جديد')).toBeInTheDocument();
    expect(first.dialog.getByText(/أنشئ المسير من جديد، وإلا بقيت في قائمة الفروقات المفتوحة\.$/)).toBeInTheDocument();
    await first.user.click(first.dialog.getByRole('button', { name: 'لا، أبقِ المسير' }));
    api.payroll.held = new Map();
    const second = await openDialog(api);
    await second.dialog.findByText(`الرواتب المحسوبة: ${api.run.employee_count}`);
    expect(second.dialog.queryByText(/تنتظر? من جديد|ينتظر.* من جديد/)).toBeNull();
  });

  it('the list says once which run was deleted', async () => {
    const api = setup({ calculated: false });
    const { user, dialog } = await openDialog(api);
    expect(await dialog.findByText('المسير فارغ: لا رواتب محسوبة فيه ولا بنود.')).toBeInTheDocument();
    await user.click(dialog.getByRole('checkbox', { name: SURE }));
    await user.click(dialog.getByRole('button', { name: CONFIRM }));
    await waitFor(() => expect(window.location.pathname).toBe('/payroll/runs'));
    const first = renderScreen(<PayrollRunsPage />, { client: api.client, permissions: HR });
    expect(await screen.findByText(/^حُذف مسير .* يمكنك بدء مسير جديد لهذا الشهر\.$/)).toBeInTheDocument();
    first.unmount();
    renderScreen(<PayrollRunsPage />, { client: api.client, permissions: HR });
    await screen.findByRole('region', { name: /^الجدول الزمني/ });
    expect(screen.queryByText(/^حُذف مسير/)).toBeNull();
  });

  it('something added meanwhile is shown before anything is deleted', async () => {
    const api = setup();
    const { user, dialog } = await openDialog(api);
    await dialog.findByText(`الرواتب المحسوبة: ${api.run.employee_count}`);
    await payrollApi.addEntry(api.client, api.run.id, { employee_id: api.employee, kind: 'ADDITION', code: 'BONUS', amount: 10_000, note: 'x' });
    await user.click(dialog.getByRole('checkbox', { name: SURE }));
    await user.click(dialog.getByRole('button', { name: CONFIRM }));
    expect(await dialog.findByText(/تغيّر المسير بعد عرض النتيجة/)).toBeInTheDocument();
    expect(dialog.getByText('الإضافات والاستقطاعات والعمل الإضافي المدخلة في المسير: 1')).toBeInTheDocument();
    expect(dialog.getByRole('checkbox', { name: SURE })).not.toBeChecked();
    expect(api.payroll.runs).toContain(api.run);
  });

  it('sent elsewhere meanwhile: plain words, and the page shows the run as it is', async () => {
    const api = setup();
    const { user, dialog } = await openDialog(api);
    await dialog.findByText(`الرواتب المحسوبة: ${api.run.employee_count}`);
    sendRun(api.payroll, api.run);
    await user.click(dialog.getByRole('checkbox', { name: SURE }));
    await user.click(dialog.getByRole('button', { name: CONFIRM }));
    expect(await dialog.findByText(/أُرسل المسير للاعتماد في هذه الأثناء/)).toBeInTheDocument();
    expect(dialog.queryByRole('button', { name: CONFIRM })).toBeNull();
    await user.click(dialog.getAllByRole('button', { name: 'إغلاق' })[0]!);
    expect((await openNotes(user)).getByText(/أُرسل المسير للاعتماد ولا يمكن تعديله/)).toBeInTheDocument();
    await closePanel(user);
    expect(await runActions(user)).not.toContain(BUTTON);
  });

  it('a month skipped before, with items settled since, keeps its run too', async () => {
    const details = [{ field: 'run', code: 'SKIP_ITEMS_CLOSED' }];
    const api = setup({
      extra: [http.get('*/v1/payroll/runs/:runId/deletion', () => HttpResponse.json({ error: { code: 'CONFLICT', message: 'x', request_id: 'r-1', details } }, { status: 409 }))],
    });
    const { dialog } = await openDialog(api);
    expect(await dialog.findByText(/سُجّلت تسوية لبعض بنوده أو تُنوزل عنها، ولذلك يبقى المسير/)).toBeInTheDocument();
    expect(dialog.queryByRole('button', { name: CONFIRM })).toBeNull();
  });

  it('a month skipped before keeps its run while moved loan installments wait: why, and what to do', async () => {
    const details = [{ field: 'run', code: 'SKIP_MOVED_LOANS' }];
    const api = setup({
      extra: [
        http.get('*/v1/payroll/runs/:runId/deletion', () =>
          HttpResponse.json({ error: { code: 'CONFLICT', message: 'x', request_id: 'r-1', details } }, { status: 409 }),
        ),
      ],
    });
    const { dialog } = await openDialog(api);
    expect(await dialog.findByText(/انتقلت أقساط سلف إلى آخر السلفة، ولذلك يبقى المسير\. تخطَّ الشهر مرة أخرى/)).toBeInTheDocument();
    expect(dialog.queryByRole('button', { name: CONFIRM })).toBeNull();
  });

  it('a lost answer: pressing again finds it gone and that is the wanted end', async () => {
    let lost = true;
    const api = setup({
      extra: [
        http.delete('*/v1/payroll/runs/:id', () => {
          if (!lost) return undefined;
          lost = false;
          api.payroll.runs.splice(api.payroll.runs.indexOf(api.run), 1);
          return HttpResponse.error();
        }),
      ],
    });
    const { user, dialog } = await openDialog(api);
    await user.click(await dialog.findByRole('checkbox', { name: SURE }));
    await user.click(dialog.getByRole('button', { name: CONFIRM }));
    expect(await dialog.findByRole('alert')).toBeInTheDocument();
    await user.click(dialog.getByRole('button', { name: CONFIRM }));
    await waitFor(() => expect(window.location.pathname).toBe('/payroll/runs'));
  });

  it('a run that came back says why it stays; closed runs and other people get no button', async () => {
    const api = setup();
    Object.assign(api.run, { reviewed_at: '2026-01-01T00:00:00Z' });
    const back = renderScreen(<PayrollRunPage runId={api.run.id} />, { client: api.client, permissions: HR });
    // Said where the deletion would be: in the menu of the run.
    await back.user.click(await screen.findByRole('button', { name: 'إجراءات أخرى على المسير' }));
    expect(await screen.findByText(/لا يُحذف هذا المسير لأنه أُرسل للاعتماد من قبل/)).toBeInTheDocument();
    expect(screen.queryByRole('menuitem', { name: BUTTON })).toBeNull();
    back.unmount();
    Object.assign(api.run, { reviewed_at: null });
    const other = renderScreen(<PayrollRunPage runId={api.run.id} />, { client: api.client, permissions: grantedPermissions([PERMISSION.payrollRunRead, PERMISSION.employeeRead]) });
    await screen.findByRole('table');
    expect(await runActions(other.user)).not.toContain(BUTTON);

    expect(isDeletable(api.run)).toBe(true);
    sendRun(api.payroll, api.run);
    approveRun(api.payroll, api.run.id);
    expect(isDeletable(api.run)).toBe(false);
  });
});
