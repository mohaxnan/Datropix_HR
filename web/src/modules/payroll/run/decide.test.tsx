import { screen, waitFor, within } from '@testing-library/react';
import { HttpResponse, type RequestHandler, http } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { MOCK_COLLEAGUE, MOCK_ME, createApprovalsDb, createApprovalsHandlers } from '@/mocks/approvalsHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPayrollDb, createPayrollHandlers, linkPayrollApprovals, sendRun } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { leaveOut } from '@/mocks/salaryHoldsMock';
import { renderScreen } from '@/test/fakeApi';
import { payrollApi } from '../payrollApi';
import { formatSar } from '../payrollModel';
import { PayrollRunPage } from '../PayrollRunPage';
import { runAction, runActions } from './runPageTestKit';

// Whoever the run waits for decides on the run page itself (T-0280).
vi.setConfig({ testTimeout: 20_000 });

beforeEach(() => window.history.replaceState(null, '', '/payroll/runs/x'));

const READER = grantedPermissions([PERMISSION.payrollRunRead, PERMISSION.employeeRead]);

async function setup({ sender = MOCK_COLLEAGUE, extra = [] as RequestHandler[], facts = {} as Record<string, number>, leftOut = false, before = false } = {}) {
  const people = createPeopleDb({ count: 6 });
  const payroll = createPayrollDb({ people });
  const approvals = createApprovalsDb({ withRequests: false });
  linkPayrollApprovals(payroll, approvals);
  const client = createMockApiClient([...extra, ...createPeopleHandlers(people), ...createPayrollHandlers(payroll), ...createApprovalsHandlers(approvals)]);
  const run = payroll.runs.find((candidate) => candidate.status === 'DRAFT')!;
  await payrollApi.calculate(client, run.id);
  const out = payroll.payslips.get(run.id)![1]!;
  if (leftOut) leaveOut(payroll, run.id, out.employee_id, 'NO_CONTRACT');
  sendRun(payroll, run, sender);
  const request = approvals.requests.at(-1)!;
  if (sender !== MOCK_ME) request.assignee_membership_id = MOCK_ME;
  Object.assign(request.facts, facts);
  // A request sent before the server said whom the run pays (T-0288 S2c).
  if (before) for (const key of ['left_out_people', 'paid_net_total']) delete request.facts[key];
  return { approvals, slips: payroll.payslips.get(run.id)!, out, run, request, show: () => renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions: READER }) };
}

const button = (name: string) => screen.findByRole('button', { name });

describe('a run that waits for this reader', () => {
  it('is approved here; the page then shows the run as it is', async () => {
    const api = await setup();
    const { user } = api.show();
    await user.click(await button('اعتماد المسير'));
    const dialog = within(await screen.findByRole('dialog'));
    expect(api.request.status).toBe('IN_APPROVAL');
    await user.click(dialog.getByRole('button', { name: 'اعتماد' }));
    expect(await screen.findByText('تم تسجيل قرارك: اعتماد.')).toBeInTheDocument();
    expect(api.request.status).toBe('APPROVED');
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(screen.queryByRole('button', { name: 'اعتماد المسير' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'رفض المسير' })).toBeNull();
  });

  it.each([true, false])('the question says whom the run pays and the net they get, not the net of the whole run (q1098-2); request without these facts: %s', async (before) => {
    const api = await setup({ leftOut: true, before });
    expect(api.out.net_amount).toBeGreaterThan(0);
    const { user } = api.show();
    await user.click(await button('اعتماد المسير'));
    const dialog = within(await screen.findByRole('dialog'));
    const whole = api.slips.reduce((sum, one) => sum + one.net_amount, 0);
    expect((await dialog.findByText('موظفون يُصرف لهم')).nextElementSibling).toHaveTextContent(new RegExp(`^${api.slips.length - 1}$`));
    expect(dialog.getByText('صافي الرواتب').nextElementSibling).toHaveTextContent(formatSar(whole - api.out.net_amount));
    expect(dialog.getByText('المستبعدون').nextElementSibling).toHaveTextContent(/^1$/);
    expect(screen.getByRole('dialog')).not.toHaveTextContent(formatSar(whole));
  });

  it('nobody approves while who is left out cannot be read; he may still reject (q1098-2)', async () => {
    let broken = true;
    const api = await setup({ leftOut: true, before: true, extra: [http.get('*/v1/payroll/runs/:runId/summary', () => (broken ? HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: 'r', details: [] } }, { status: 500 }) : undefined))] });
    const { user } = api.show();
    await user.click(await button('رفض المسير'));
    expect(within(await screen.findByRole('dialog')).getByRole('button', { name: 'رفض' })).toBeEnabled();
    await user.keyboard('{Escape}');
    await user.click(await button('اعتماد المسير'));
    const dialog = within(await screen.findByRole('dialog'));
    const doubt = (await dialog.findByText(/ولا يُعتمد قبل التحقق منهم/)).closest<HTMLElement>('[role=alert]')!;
    expect(dialog.getByRole('button', { name: 'اعتماد' })).toBeDisabled();
    expect(dialog.queryByText('صافي الرواتب')).toBeNull();
    broken = false;
    await user.click(within(doubt).getByRole('button'));
    await dialog.findByText('المستبعدون');
    expect(dialog.getByRole('button', { name: 'اعتماد' })).toBeEnabled();
  });

  it('the question tells what the request tells: the run, court deductions, earlier salaries, amounts outside the run (q1098-5)', async () => {
    const api = await setup({ facts: { attendance_unconfirmed_people: 6, attendance_unconfirmed_sheets: 1, above_half_count: 2, above_half_total: 150_00, earlier_salary_people: 3, earlier_salary_total: 4_100_00, outside_run_people: 4, outside_run_total: 970_00 } });
    const { user } = api.show();
    await user.click(await button('اعتماد المسير'));
    const box = await screen.findByRole('dialog');
    expect(box.querySelector('[data-which-run]')).toHaveTextContent(String(api.request.facts.legal_entity_name_ar));
    const valueOf = (label: string) => within(box).getByText(label).nextElementSibling;
    expect(valueOf('موظفون يُخصم منهم فوق النصف بحكم قضائي')).toHaveTextContent('2');
    expect(valueOf('يُصرف لهم دون احتساب الحضور لأن كشفهم لم يُؤكد')).toHaveTextContent('6');
    expect(valueOf('لهم رواتب أشهر سابقة تُصرف مع هذا الراتب')).toHaveTextContent('3');
    expect(valueOf('مجموعها، وليس ضمن الصافي')).toHaveTextContent(formatSar(4_100_00));
    expect(valueOf('لهم مبالغ تُصرف يدويًا خارج المسير')).toHaveTextContent('4');
    expect(valueOf('مجموع ما يُصرف خارج المسير، وليس ضمن الصافي')).toHaveTextContent(formatSar(970_00));
  });

  it('once decided the question closes and is not asked again, though the run has not followed yet; then the page says so (q1098-3)', async () => {
    const api = await setup();
    // The job of the server that moves the run has not run.
    const job = api.approvals.onClosed;
    api.approvals.onClosed = () => null as never;
    const { user } = api.show();
    await user.click(await button('اعتماد المسير'));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'اعتماد' }));
    expect(await screen.findByText('تم تسجيل قرارك: اعتماد.')).toBeInTheDocument();
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(api.run.status).toBe('REVIEWED');
    expect(screen.queryByRole('button', { name: /^(اعتماد|رفض) المسير$/ })).toBeNull();
    const late = (await screen.findByText(/^سُجّل قرارك، ولم تتغيّر حالة المسير بعد/, {}, { timeout: 9_000 })).closest<HTMLElement>('[data-run-line]')!;
    expect(screen.queryByRole('button', { name: /^(اعتماد|رفض) المسير$/ })).toBeNull();
    job?.(api.request);
    await user.click(within(late).getByRole('button'));
    await waitFor(() => expect(screen.queryByText(/^سُجّل قرارك/)).toBeNull());
  });

  it('is rejected only with a reason', async () => {
    const api = await setup();
    const { user } = api.show();
    await user.click(await button('رفض المسير'));
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('button', { name: 'رفض' }));
    expect(api.request.status).toBe('IN_APPROVAL');
    await user.type(dialog.getByRole('textbox'), 'راجع البدلات');
    await user.click(dialog.getByRole('button', { name: 'رفض' }));
    expect(await screen.findByText('تم تسجيل قرارك: رفض.')).toBeInTheDocument();
    expect(api.request.status).toBe('REJECTED');
    expect(screen.queryByRole('button', { name: 'اعتماد المسير' })).toBeNull();
  });

  it('is sent back from the menu, where the request can be opened too', async () => {
    const api = await setup();
    const { user } = api.show();
    await button('اعتماد المسير');
    expect(await runActions(user)).toEqual(expect.arrayContaining(['إعادة المسير للتعديل', 'افتح طلب الموافقة']));
    await runAction(user, 'إعادة المسير للتعديل');
    const dialog = within(await screen.findByRole('dialog'));
    await user.type(dialog.getByRole('textbox'), 'راجع البدلات');
    await user.click(dialog.getByRole('button', { name: 'إعادة' }));
    expect(await screen.findByText('أعاد المعتمِد المسير للتعديل.')).toBeInTheDocument();
    expect(api.request.status).toBe('RETURNED');
  });

  it('a decision the server did not take changes nothing and is said in the dialog', async () => {
    const api = await setup({ extra: [http.post('*/v1/approvals/requests/:id/decision', () => HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: 'r', details: [] } }, { status: 500 }))] });
    const { user } = api.show();
    await user.click(await button('اعتماد المسير'));
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('button', { name: 'اعتماد' }));
    expect(await dialog.findByRole('alert')).toBeInTheDocument();
    expect(api.run.status).toBe('REVIEWED');
    expect(screen.queryByText('تم تسجيل قرارك: اعتماد.')).toBeNull();
  });
});

it('whoever it does not wait for is led to the request and is offered no decision', async () => {
  const api = await setup({ sender: MOCK_ME });
  const { user } = api.show();
  expect(await screen.findByRole('link', { name: 'افتح طلب الموافقة' })).toHaveAttribute('href', `/requests/${api.request.id}`);
  expect(screen.queryByRole('button', { name: 'اعتماد المسير' })).toBeNull();
  expect(screen.queryByRole('button', { name: 'رفض المسير' })).toBeNull();
  expect(await runActions(user)).not.toContain('إعادة المسير للتعديل');
});

describe('a link that asks for the decision', () => {
  it('opens it once, for whom the run waits', async () => {
    window.history.replaceState(null, '', '/payroll/runs/x?ask=reject');
    const api = await setup();
    const { user } = api.show();
    const dialog = within(await screen.findByRole('dialog', { name: /^رفض هذا الطلب/ }));
    expect(window.location.search).toBe('');
    await user.click(dialog.getByRole('button', { name: 'إلغاء' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(api.request.status).toBe('IN_APPROVAL');
  });

  it('opens nothing for anybody else', async () => {
    window.history.replaceState(null, '', '/payroll/runs/x?ask=approve');
    const api = await setup({ sender: MOCK_ME });
    api.show();
    await screen.findByRole('link', { name: 'افتح طلب الموافقة' });
    await waitFor(() => expect(window.location.search).toBe(''));
    expect(screen.queryByRole('dialog')).toBeNull();
  });
});
