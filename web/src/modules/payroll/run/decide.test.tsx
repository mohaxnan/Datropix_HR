import { screen, waitFor, within } from '@testing-library/react';
import { HttpResponse, type RequestHandler, http } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { MOCK_COLLEAGUE, MOCK_ME, createApprovalsDb, createApprovalsHandlers } from '@/mocks/approvalsHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPayrollDb, createPayrollHandlers, linkPayrollApprovals, sendRun } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { renderScreen } from '@/test/fakeApi';
import { payrollApi } from '../payrollApi';
import { PayrollRunPage } from '../PayrollRunPage';
import { runAction, runActions } from './runPageTestKit';

// Whoever the run waits for decides on the run page itself (T-0280).
vi.setConfig({ testTimeout: 20_000 });

beforeEach(() => window.history.replaceState(null, '', '/payroll/runs/x'));

const READER = grantedPermissions([PERMISSION.payrollRunRead, PERMISSION.employeeRead]);

async function setup({ sender = MOCK_COLLEAGUE, extra = [] as RequestHandler[] } = {}) {
  const people = createPeopleDb({ count: 6 });
  const payroll = createPayrollDb({ people });
  const approvals = createApprovalsDb({ withRequests: false });
  linkPayrollApprovals(payroll, approvals);
  const client = createMockApiClient([...extra, ...createPeopleHandlers(people), ...createPayrollHandlers(payroll), ...createApprovalsHandlers(approvals)]);
  const run = payroll.runs.find((candidate) => candidate.status === 'DRAFT')!;
  await payrollApi.calculate(client, run.id);
  sendRun(payroll, run, sender);
  const request = approvals.requests.at(-1)!;
  if (sender !== MOCK_ME) request.assignee_membership_id = MOCK_ME;
  return { run, request, show: () => renderScreen(<PayrollRunPage runId={run.id} />, { client, permissions: READER }) };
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
