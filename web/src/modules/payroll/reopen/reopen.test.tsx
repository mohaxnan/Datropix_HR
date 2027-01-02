import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPayrollDb, createPayrollHandlers } from '@/mocks/payrollHandlers';
import { keptLocked, reopenRun } from '@/mocks/payrollReopenHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { PayrollRunPage } from '../PayrollRunPage';
import { formatSar } from '../payrollModel';
import { closePanel, openNotes, runAction, runActions } from '../run/runPageTestKit';

vi.setConfig({ testTimeout: 20_000 });

const READ = [PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.employeeRead];
const HR = grantedPermissions([...READ, PERMISSION.payrollRunReopen, PERMISSION.auditRead]);
const BUTTON = 'إعادة فتح المسير';
const CONFIRM = 'أعد فتح المسير';
const REASON = /سبب إعادة الفتح/;
const ACK = 'أعلم أن ملف البنك صُدِّر من قبل وربما وصل إلى البنك';
const WHY = 'خطأ في بدل السكن لموظفين اثنين';
const LATER = 2_000;

function setup({ extra = [] as RequestHandler[] } = {}) {
  const people = createPeopleDb({ count: 4 });
  const payroll = createPayrollDb({ people });
  const locked = payroll.runs.find(({ status }) => status === 'LOCKED')!;
  const client = createMockApiClient([...extra, ...createPeopleHandlers(people), ...createPayrollHandlers(payroll)]);
  return { client, payroll, people, locked };
}

async function openPage(api: ReturnType<typeof setup>, permissions = HR) {
  const view = renderScreen(<PayrollRunPage runId={api.locked.id} />, { client: api.client, permissions });
  await screen.findByRole('heading', { level: 1 });
  return view;
}

async function openDialog(api: ReturnType<typeof setup>) {
  const { user } = await openPage(api);
  await runAction(user, BUTTON);
  return { user, dialog: within(await screen.findByRole('dialog', {}, { timeout: LATER })) };
}

const refusedWith = (field: string, code: string, status = 409) =>
  http.post('*/v1/payroll/runs/:runId/reopen', () =>
    HttpResponse.json({ error: { code: status === 409 ? 'CONFLICT' : 'FORBIDDEN', message: 'x', request_id: 'r-1', details: field ? [{ field, code }] : [] } }, { status }),
  );

beforeEach(() => window.history.replaceState(null, '', '/payroll/runs/x'));

describe('reopening a locked run (T-0244 S2)', () => {
  it('is offered on a locked run only, and only with payroll.run.reopen', async () => {
    const api = setup();
    const first = await openPage(api, grantedPermissions(READ));
    expect(await runActions(first.user)).not.toContain(BUTTON);
    first.unmount();

    const second = await openPage(api);
    expect(await runActions(second.user)).toContain(BUTTON);
  });

  it('asks for a reason, reopens, and the page shows the run calculated again with who, when and why', async () => {
    const api = setup();
    const { user, dialog } = await openDialog(api);
    expect(dialog.getByText(/لا يرى الموظفون قسيمة هذا الشهر/)).toBeInTheDocument();
    expect(dialog.getByText(/حجزًا على الراتب بأمر محكمة، أو ردّ مبالغ جزاءات/)).toBeInTheDocument();

    await user.click(dialog.getByRole('button', { name: CONFIRM }));
    expect(dialog.getByText('اكتب سبب إعادة الفتح.')).toBeInTheDocument();
    await user.type(dialog.getByRole('textbox', { name: REASON }), '  قصير  ');
    await user.click(dialog.getByRole('button', { name: CONFIRM }));
    expect(dialog.getByText('السبب قصير: اكتب 10 أحرف على الأقل.')).toBeInTheDocument();
    expect(api.payroll.reopen.sent).toHaveLength(0);

    await user.clear(dialog.getByRole('textbox', { name: REASON }));
    await user.type(dialog.getByRole('textbox', { name: REASON }), `  ${WHY} `);
    await user.click(dialog.getByRole('button', { name: CONFIRM }));

    expect(await screen.findByText('أُعيد فتح المسير. احسبه من جديد ثم أرسله للموافقة.')).toBeInTheDocument();
    expect(api.payroll.reopen.sent).toEqual([{ reason: WHY, expected_reopen_count: 0 }]);
    expect(api.locked.status).toBe('CALCULATED');
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(await runActions(user)).not.toContain(BUTTON);

    await openNotes(user);
    const history = within(await screen.findByRole('region', { name: /عدد مرات إعادة الفتح بعد القفل: 1/ }, { timeout: LATER }));
    expect(history.getByText('أُعيد فتح هذا المسير بعد قفله')).toBeInTheDocument();
    expect(await history.findByText(WHY)).toBeInTheDocument();
    const me = api.people.employees[0]!;
    expect(history.getByText(`${me.full_name_ar} (${me.employee_code})`)).toBeInTheDocument();
  });

  it('a run whose bank file was exported needs the explicit "I know", and the reason hint names the bank file', async () => {
    const api = setup();
    api.locked.wps_exported_at = new Date(Date.parse(api.locked.locked_at!) + 60_000).toISOString();
    const { user, dialog } = await openDialog(api);
    expect(dialog.getByText('صُدِّر ملف البنك (حماية الأجور) لهذا المسير')).toBeInTheDocument();
    expect(dialog.getByText(/واذكر ما سيحدث لملف البنك الذي صُدِّر/)).toBeInTheDocument();

    await user.type(dialog.getByRole('textbox', { name: REASON }), WHY);
    await user.click(dialog.getByRole('button', { name: CONFIRM }));
    expect(dialog.getByText('ضع علامة على هذا الإقرار أولًا.')).toBeInTheDocument();
    expect(api.payroll.reopen.sent).toHaveLength(0);

    await user.click(dialog.getByRole('checkbox', { name: ACK }));
    await user.click(dialog.getByRole('button', { name: CONFIRM }));
    await waitFor(() => expect(api.locked.status).toBe('CALCULATED'));
    expect(api.payroll.reopen.sent).toEqual([{ reason: WHY, expected_reopen_count: 0, acknowledge_bank_file: true }]);
    expect(api.payroll.reopen.audit[0]?.after).toMatchObject({ bank_file_acknowledged: true });
  });

  it('the server says the bank file went out meanwhile: the dialog asks, then sends the same reason with the acknowledgement', async () => {
    const api = setup();
    const { user, dialog } = await openDialog(api);
    expect(dialog.queryByRole('checkbox', { name: ACK })).toBeNull();
    // Exported in another tab after the page was read.
    api.locked.wps_exported_at = new Date(Date.parse(api.locked.locked_at!) + 60_000).toISOString();
    await user.type(dialog.getByRole('textbox', { name: REASON }), WHY);
    await user.click(dialog.getByRole('button', { name: CONFIRM }));

    expect(await dialog.findByRole('checkbox', { name: ACK })).not.toBeChecked();
    expect(dialog.getByRole('alert', { name: 'صُدِّر ملف البنك (حماية الأجور) لهذا المسير' })).toBeInTheDocument();
    expect(api.locked.status).toBe('LOCKED');
    await user.click(dialog.getByRole('checkbox', { name: ACK }));
    await user.click(dialog.getByRole('button', { name: CONFIRM }));
    await waitFor(() => expect(api.locked.status).toBe('CALCULATED'));
    expect(api.payroll.reopen.sent).toEqual([
      { reason: WHY, expected_reopen_count: 0 },
      { reason: WHY, expected_reopen_count: 0, acknowledge_bank_file: true },
    ]);
  });

  it.each([
    ['RUN_HAS_PAYMENTS', /سُجّل دفع راتب من هذا المسير/],
    ['RUN_HAS_CORRECTIONS', /صُحّحت قسيمة من هذا المسير من قبل/],
    ['LATER_RUN_SENT', /أُرسل للموافقة مسير شهر لاحق للمنشأة نفسها/],
    ['RUN_SETTLED_DEDUCTIONS', /لا يُعاد فتح شهر فيه مثل هذه البنود/],
  ])('409 run %s: a plain sentence, the way out through a payslip correction, and nothing more to send', async (code, sentence) => {
    const api = setup({ extra: [refusedWith('run', code)] });
    const { user, dialog } = await openDialog(api);
    await user.type(dialog.getByRole('textbox', { name: REASON }), WHY);
    await user.click(dialog.getByRole('button', { name: CONFIRM }));
    const alert = within(await dialog.findByRole('alert'));
    expect(alert.getByText('يبقى المسير مقفلًا')).toBeInTheDocument();
    expect(alert.getByText(sentence)).toBeInTheDocument();
    expect(alert.getByText(/صحّح القسيمة الخاطئة بدلًا من ذلك/)).toBeInTheDocument();
    // The submit button is gone with the form: its focus moves to the refusal (u810-8, WCAG 2.4.3).
    await waitFor(() => expect(dialog.getByRole('alert').closest('[tabindex="-1"]')).toHaveFocus());
    expect(dialog.queryByRole('button', { name: CONFIRM })).toBeNull();
    expect(dialog.queryByRole('textbox', { name: REASON })).toBeNull();
  });

  it.each([
    ['RUN_PAID_BY_HAND', /دُفع يدويًا\. ألغِ ذلك التسجيل أولًا/, 'سجل ما يُصرف يدويًا', 'outside-payments'],
    ['RUN_HAS_TRANSFER', /ألغِ الدفعة أولًا/, 'صرف الرواتب', 'payments'],
  ])('409 run %s: says what to take back first, with the way there, and nothing of a correction', async (code, sentence, link, page) => {
    const api = setup({ extra: [refusedWith('run', code)] });
    const { user, dialog } = await openDialog(api);
    await user.type(dialog.getByRole('textbox', { name: REASON }), WHY);
    await user.click(dialog.getByRole('button', { name: CONFIRM }));
    const alert = within(await dialog.findByRole('alert'));
    expect(alert.getByText(sentence)).toBeInTheDocument();
    expect(alert.getByRole('link', { name: link })).toHaveAttribute('href', `/payroll/runs/${api.locked.id}/${page}`);
    expect(alert.queryByText(/صحّح القسيمة الخاطئة/)).toBeNull();
  });

  it('the mock keeps a run locked as the server does: settled loan lines, a later run sent, a correction', () => {
    const api = setup();
    expect(keptLocked(api.payroll, api.locked)).toBeNull();
    const slip = api.payroll.payslips.get(api.locked.id)![0]!;
    slip.lines.push({ ...slip.lines[0]!, code: 'LOAN_INSTALLMENT' });
    expect(keptLocked(api.payroll, api.locked)).toBe('RUN_SETTLED_DEDUCTIONS');
    const later = api.payroll.runs.find(({ status }) => status === 'DRAFT')!;
    later.reviewed_at = '2099-01-01T00:00:00Z';
    expect(keptLocked(api.payroll, api.locked)).toBe('LATER_RUN_SENT');
  });

  it('a settled-deductions month refused by the mock says why such months stay locked', async () => {
    const api = setup();
    const slip = api.payroll.payslips.get(api.locked.id)![0]!;
    slip.lines.push({ ...slip.lines[0]!, code: 'CUSTODY_DAMAGE' });
    const { user, dialog } = await openDialog(api);
    await user.type(dialog.getByRole('textbox', { name: REASON }), WHY);
    await user.click(dialog.getByRole('button', { name: CONFIRM }));
    expect(await dialog.findByText(/خُصمت منه خصمًا نهائيًا أقساط سلف أو جزاءات أو استرداد جزاءات أو تكاليف عهد أو حجز على الراتب بأمر محكمة/)).toBeInTheDocument();
    expect(api.locked.status).toBe('LOCKED');
  });

  it('reopened elsewhere meanwhile (stale count): says so, and closing shows the run as it is now', async () => {
    const api = setup();
    const { user, dialog } = await openDialog(api);
    reopenRun(api.payroll, api.locked, 'فتحه زميل في تبويب آخر');
    await user.type(dialog.getByRole('textbox', { name: REASON }), WHY);
    await user.click(dialog.getByRole('button', { name: CONFIRM }));
    expect(await dialog.findByText(/غيّر شخص آخر هذا المسير بعد فتح الصفحة/)).toBeInTheDocument();
    await user.click(dialog.getAllByRole('button', { name: 'إغلاق' })[0]!);
    await openNotes(user);
    expect(await screen.findByRole('region', { name: /عدد مرات إعادة الفتح بعد القفل: 1/ }, { timeout: LATER })).toBeInTheDocument();
    await closePanel(user);
    expect(await runActions(user)).not.toContain(BUTTON);
  });

  it('a 400 reason LENGTH from the server is shown under the field', async () => {
    const api = setup({
      extra: [
        http.post('*/v1/payroll/runs/:runId/reopen', () =>
          HttpResponse.json({ error: { code: 'VALIDATION_FAILED', message: 'x', request_id: 'r', details: [{ field: 'reason', code: 'LENGTH' }] } }, { status: 400 }),
        ),
      ],
    });
    const { user, dialog } = await openDialog(api);
    await user.type(dialog.getByRole('textbox', { name: REASON }), WHY);
    await user.click(dialog.getByRole('button', { name: CONFIRM }));
    expect(await dialog.findByText('السبب قصير: اكتب 10 أحرف على الأقل.')).toBeInTheDocument();
    expect(dialog.getByRole('button', { name: CONFIRM })).toBeInTheDocument();
  });

  it('the locked version is read as it was, read only', async () => {
    const api = setup();
    const before = api.payroll.payslips.get(api.locked.id)!.map((slip) => ({ ...slip }));
    reopenRun(api.payroll, api.locked, WHY);
    // The recalculation changes the live payslips; the copy stays.
    api.payroll.payslips.set(api.locked.id, before.map((slip) => ({ ...slip, net_amount: slip.net_amount + 100 })));
    const { user } = await openPage(api);
    await openNotes(user);
    const history = within(await screen.findByRole('region', { name: /عدد مرات إعادة الفتح بعد القفل: 1/ }, { timeout: LATER }));
    await user.click(history.getByRole('button', { name: 'عرض النسخة المقفلة 1' }));
    const dialog = within(await screen.findByRole('dialog'));
    const table = within(await dialog.findByRole('table'));
    const first = before.sort((a, b) => a.employee_code.localeCompare(b.employee_code))[0]!;
    const row = within(table.getByText(first.employee_code).closest('tr')!);
    expect(row.getAllByText(formatSar(first.net_amount)).length).toBeGreaterThan(0);
    expect(row.queryByText(formatSar(first.net_amount + 100))).toBeNull();
    expect(table.getAllByRole('row')).toHaveLength(before.length + 1);
    expect(dialog.queryByRole('textbox')).toBeNull();
    expect(dialog.queryByRole('spinbutton')).toBeNull();
  });

  it('without the audit right the page says where who and why are kept', async () => {
    const api = setup();
    reopenRun(api.payroll, api.locked, WHY);
    const { user } = await openPage(api, grantedPermissions(READ));
    await openNotes(user);
    const history = within(await screen.findByRole('region', { name: /عدد مرات إعادة الفتح بعد القفل: 1/ }, { timeout: LATER }));
    expect(history.getByText(/من أعاد الفتح وسببه محفوظان في سجل التدقيق/)).toBeInTheDocument();
    expect(history.queryByText(WHY)).toBeNull();
  });
});
