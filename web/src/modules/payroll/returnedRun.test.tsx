import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type { ReactNode } from 'react';
import { describe, expect, it, vi } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { MOCK_COLLEAGUE, MOCK_ME, createApprovalsDb, createApprovalsHandlers } from '@/mocks/approvalsHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { createPayrollDb, createPayrollHandlers, linkPayrollApprovals, sendRun } from '@/mocks/payrollHandlers';
import { createPeopleDb } from '@/mocks/peopleData';
import { createPeopleHandlers } from '@/mocks/peopleHandlers';
import { asApiObject } from '@/modules/approvals/approvalsTypes';
import type { HistoryEntry } from '@/modules/approvals/approvalsTypes';
import { InboxPage } from '@/modules/approvals/InboxPage';
import { RequestDetailPage } from '@/modules/approvals/RequestDetailPage';
import { ResubmitDialog } from '@/modules/approvals/RequestDialogs';
import { MyRequestsPage } from '@/modules/approvals/MyRequestsPage';
import { SessionProvider } from '@/modules/auth/session';
import { testSession } from '@/test/apiStub';
import { renderScreen } from '@/test/fakeApi';
import { payrollApi } from './payrollApi';
import { PayrollRunPage } from './PayrollRunPage';
import { recalculatedSince, sentBackBy } from './ReturnedRun';
import { closePanel, openLine, openNotes, runAction, runActions } from './run/runPageTestKit';

vi.setConfig({ testTimeout: 20_000 });

const HR = grantedPermissions([PERMISSION.payrollRunRead, PERMISSION.payrollRunManage, PERMISSION.payrollRunEditAmounts, PERMISSION.employeeRead]);
const NOTE = 'راجع بدل مواصلات للموظف الثاني';
const riyals = (halalas: number) => (halalas / 100).toLocaleString('en-US', { minimumFractionDigits: 2 });
const SEND = 'حُسب المسير من جديد. راجع الأرقام، ثم أرسله للموافقة. يُرسل بطلب جديد.';
const TITLE = 'أعاد المعتمِد المسير للتعديل.';

/** This month's run, calculated and sent by `sender`; `close` is the approver's decision through the API mock. */
async function setup({ sender = MOCK_ME, extra = [] as RequestHandler[] } = {}) {
  const people = createPeopleDb({ count: 8 });
  const payroll = createPayrollDb({ people });
  const approvals = createApprovalsDb({ withRequests: false });
  linkPayrollApprovals(payroll, approvals);
  const session = http.get('*/v1/auth/session', () => HttpResponse.json(testSession({ membership_id: MOCK_ME })));
  const client = createMockApiClient([
    ...extra,
    session,
    ...createPeopleHandlers(people),
    ...createPayrollHandlers(payroll),
    ...createApprovalsHandlers(approvals),
  ]);
  const run = payroll.runs.find((candidate) => candidate.status === 'DRAFT')!;
  await payrollApi.calculate(client, run.id);
  sendRun(payroll, run, sender);
  const request = approvals.requests.at(-1)!;
  /** Another member decides, not the requester. */
  async function close(decision: 'APPROVE' | 'REJECT' | 'RETURN', comment: string | null = NOTE) {
    approvals.me = sender === MOCK_ME ? MOCK_COLLEAGUE : MOCK_ME;
    await client.POST('/v1/approvals/requests/{request_id}/decision', {
      params: { path: { request_id: request.id } },
      body: { decision, comment, activation: request.activation },
    });
    approvals.me = MOCK_ME;
  }
  return { client, payroll, approvals, run, request, close };
}

const DETAILS = /^(التفاصيل|Details)/;
const denied = http.get('*/v1/approvals/requests/:id', () =>
  HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: null, details: [] } }, { status: 403 }),
);

describe('a returned run on its own page (T-0185)', () => {
  it('shows the note and the next steps; corrected, calculated and sent again it is a new request', async () => {
    const api = await setup();
    await api.close('RETURN');
    expect(api.run.status).toBe('CALCULATED');
    const { user } = renderScreen(<PayrollRunPage runId={api.run.id} />, { client: api.client, permissions: HR });
    // The strip says the state, a line on the page leads to the note and the steps.
    expect(await screen.findByText('أعاده المعتمِد للتعديل')).toBeInTheDocument();
    expect(await screen.findByText(TITLE)).toBeInTheDocument();
    let notice = await openLine(user, DETAILS);
    expect(notice.getByText(NOTE)).toBeInTheDocument();
    expect(notice.getByText(/يُرسل بطلب جديد/)).toBeInTheDocument();
    expect(notice.getByRole('link', { name: 'افتح الطلب المُعاد' })).toHaveAttribute('href', `/requests/${api.request.id}`);
    await closePanel(user);

    await runAction(user, 'أعد الحساب');
    expect(await screen.findByText('حُسب المسير. راجع الأرقام.')).toBeInTheDocument();
    notice = await openLine(user, DETAILS);
    // T-0194: calculated, so the next step is to send it; the note stays.
    expect(await notice.findByText(SEND)).toBeInTheDocument();
    expect(notice.queryByText(/أعد الحساب/)).toBeNull();
    expect(notice.getByText(NOTE)).toBeInTheDocument();
    await closePanel(user);
    await user.click(screen.getByRole('button', { name: 'إرسال المسير للموافقة' }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'نعم، أرسل للموافقة' }));
    expect(await screen.findByText('أُرسل المسير للموافقة.')).toBeInTheDocument();
    expect(screen.queryByText(TITLE)).toBeNull();
    expect(api.run.approval_request_id).not.toBe(api.request.id);
    expect(api.request.status).toBe('RETURNED');
  });

  it('a run that stayed "waiting" after the return is opened by calculating', async () => {
    const api = await setup();
    await api.close('RETURN');
    api.run.status = 'REVIEWED';
    const { user } = renderScreen(<PayrollRunPage runId={api.run.id} />, { client: api.client, permissions: HR });
    expect((await openLine(user, DETAILS)).getByText(/اضغط «إعادة معالجة المسير» أولًا ليُفتح المسير/)).toBeInTheDocument();
    await closePanel(user);
    expect((await openNotes(user)).queryByText(/ولا يمكن تعديله حتى يُتخذ القرار/)).toBeNull();
    await closePanel(user);
    expect(screen.queryByRole('button', { name: 'إرسال المسير للموافقة' })).toBeNull();
    await user.click(await screen.findByRole('button', { name: 'إعادة معالجة المسير' }));
    expect(await screen.findByRole('button', { name: 'إرسال المسير للموافقة' })).toBeInTheDocument();
    expect(api.run.status).toBe('CALCULATED');
    expect((await openLine(user, DETAILS)).getByText(NOTE)).toBeInTheDocument();
  });

  it('a run still waiting for a decision offers nothing to calculate', async () => {
    const api = await setup();
    const { user } = renderScreen(<PayrollRunPage runId={api.run.id} />, { client: api.client, permissions: HR });
    expect(await (await openNotes(user)).findByText(/ولا يمكن تعديله حتى يُتخذ القرار/)).toBeInTheDocument();
    await closePanel(user);
    expect(screen.queryByRole('button', { name: /^أعد الحساب$|^إعادة معالجة/ })).toBeNull();
    expect(await runActions(user)).not.toContain('أعد الحساب');
  });

  it('who may not read the request gets no note and no invented reason', async () => {
    const api = await setup({ extra: [denied] });
    await api.close('RETURN');
    renderScreen(<PayrollRunPage runId={api.run.id} />, { client: api.client, permissions: HR });
    expect(await screen.findByText(/أُرسل هذا المسير للموافقة من قبل، ثم فُتح من جديد/)).toBeInTheDocument();
    expect(screen.queryByText(NOTE)).toBeNull();
    expect(screen.queryByText(TITLE)).toBeNull();
    expect(screen.queryByRole('link', { name: 'افتح الطلب المُعاد' })).toBeNull();
  });

  it('a request that could not be loaded says so and can be tried again', async () => {
    let broken = true;
    const api = await setup({
      extra: [http.get('*/v1/approvals/requests/:id', () => (broken ? HttpResponse.error() : undefined))],
    });
    await api.close('RETURN');
    const { user } = renderScreen(<PayrollRunPage runId={api.run.id} />, { client: api.client, permissions: HR });
    const retry = await screen.findByRole('button', { name: 'حاول مرة أخرى' });
    broken = false;
    await user.click(retry);
    expect((await openLine(user, DETAILS)).getByText(NOTE)).toBeInTheDocument();
  });

  it('tells a return from a rejection; a returned request cancelled afterwards is still returned', () => {
    const entry = (event: HistoryEntry['event']) => ({ event }) as HistoryEntry;
    expect(sentBackBy([entry('SUBMIT'), entry('RETURN')])?.event).toBe('RETURN');
    expect(sentBackBy([entry('SUBMIT'), entry('RETURN'), entry('CANCEL')])?.event).toBe('RETURN');
    expect(sentBackBy([entry('SUBMIT'), entry('RETURN'), entry('RESUBMIT'), entry('REJECT')])?.event).toBe('REJECT');
    expect(sentBackBy([entry('SUBMIT'), entry('CANCEL')])).toBeNull();
    // Approved, then the lock was refused: nobody sent it back.
    expect(sentBackBy([entry('SUBMIT'), entry('APPROVE')])).toBeNull();
    expect(sentBackBy([])).toBeNull();
  });
});

describe('a rejected run on its own page (T-0189)', () => {
  const REJECTED = 'رفض المعتمِد المسير.';

  it('says it was rejected, with the note, the next steps and the request, until it is sent again', async () => {
    const api = await setup();
    await api.close('REJECT');
    expect(api.run.status).toBe('CALCULATED');
    const { user } = renderScreen(<PayrollRunPage runId={api.run.id} />, { client: api.client, permissions: HR });
    expect(await screen.findByText('رفضه المعتمِد')).toBeInTheDocument();
    expect(await screen.findByText(REJECTED)).toBeInTheDocument();
    let notice = await openLine(user, DETAILS);
    expect(notice.getByText(NOTE)).toBeInTheDocument();
    expect(notice.getByText(/صحّح ما يلزم، ثم اضغط «أعد الحساب».*يُرسل بطلب جديد/)).toBeInTheDocument();
    expect(notice.getByRole('link', { name: 'افتح الطلب المرفوض' })).toHaveAttribute('href', `/requests/${api.request.id}`);
    expect(screen.queryByText(TITLE)).toBeNull();
    await closePanel(user);

    await runAction(user, 'أعد الحساب');
    expect(await screen.findByText('حُسب المسير. راجع الأرقام.')).toBeInTheDocument();
    notice = await openLine(user, DETAILS);
    // T-0194: calculated, so the next step is to send it; the note stays.
    expect(await notice.findByText(SEND)).toBeInTheDocument();
    expect(notice.queryByText(/أعد الحساب/)).toBeNull();
    expect(notice.getByText(NOTE)).toBeInTheDocument();
    await closePanel(user);
    await user.click(screen.getByRole('button', { name: 'إرسال المسير للموافقة' }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'نعم، أرسل للموافقة' }));
    expect(await screen.findByText('أُرسل المسير للموافقة.')).toBeInTheDocument();
    expect(screen.queryByText(REJECTED)).toBeNull();
  });

  it('reads in English; who only reads the run is told that it waits for the correction', async () => {
    const api = await setup();
    await api.close('REJECT');
    const { user } = renderScreen(<PayrollRunPage runId={api.run.id} />, { client: api.client, locale: 'en', permissions: grantedPermissions([PERMISSION.payrollRunRead]) });
    expect(await screen.findByText('The approver rejected this run.')).toBeInTheDocument();
    const notice = await openLine(user, DETAILS);
    expect(notice.getByText(/The run is waiting to be corrected and recalculated\./)).toBeInTheDocument();
    expect(notice.queryByText(/Make the corrections/)).toBeNull();
  });

  it('who may not read the request gets no note and is not told "rejected"', async () => {
    const api = await setup({ extra: [denied] });
    await api.close('REJECT');
    renderScreen(<PayrollRunPage runId={api.run.id} />, { client: api.client, permissions: HR });
    expect(await screen.findByText(/أُرسل هذا المسير للموافقة من قبل، ثم فُتح من جديد/)).toBeInTheDocument();
    expect(screen.queryByText(NOTE)).toBeNull();
    expect(screen.queryByText(REJECTED)).toBeNull();
  });

  it('rejected but not opened by the server yet: no "waiting for the decision" and no button that would be refused', async () => {
    const api = await setup();
    await api.close('REJECT');
    api.run.status = 'REVIEWED';
    const { user } = renderScreen(<PayrollRunPage runId={api.run.id} />, { client: api.client, permissions: HR });
    expect((await openLine(user, DETAILS)).getByText(/يُفتح المسير للتعديل بعد لحظات/)).toBeInTheDocument();
    await closePanel(user);
    expect((await openNotes(user)).queryByText(/ولا يمكن تعديله حتى يُتخذ القرار/)).toBeNull();
    await closePanel(user);
    expect(screen.queryByRole('button', { name: 'أعد الحساب' })).toBeNull();
  });
});

describe('a run calculated again after it came back (T-0194)', () => {
  it('compares the calculation with the last time it was sent', () => {
    const run = { status: 'CALCULATED', calculated_at: '2026-12-16T08:00:00Z', reviewed_at: '2026-12-16T07:00:00Z', needs_recalculation: false } as const;
    expect(recalculatedSince(run)).toBe(true);
    expect(recalculatedSince({ ...run, calculated_at: '2026-12-16T06:00:00Z' })).toBe(false);
    // An entry changed after the calculation: it has to be calculated again.
    expect(recalculatedSince({ ...run, needs_recalculation: true })).toBe(false);
    expect(recalculatedSince({ ...run, status: 'REVIEWED' })).toBe(false);
    expect(recalculatedSince({ ...run, reviewed_at: null })).toBe(false);
  });

  it('says it to who only reads the run, and to HR without the right to the request, in English', async () => {
    const api = await setup();
    await api.close('REJECT');
    await payrollApi.calculate(api.client, api.run.id);
    const reader = renderScreen(<PayrollRunPage runId={api.run.id} />, { client: api.client, locale: 'en', permissions: grantedPermissions([PERMISSION.payrollRunRead]) });
    expect((await openLine(reader.user, DETAILS)).getByText('The run was recalculated and is waiting to be sent for approval as a new request.')).toBeInTheDocument();
    reader.unmount();

    const closed = await setup({ extra: [denied] });
    await closed.close('REJECT');
    await payrollApi.calculate(closed.client, closed.run.id);
    const other = renderScreen(<PayrollRunPage runId={closed.run.id} />, { client: closed.client, locale: 'en', permissions: HR });
    expect((await openLine(other.user, DETAILS)).getByText(/^The run was recalculated\. Check the numbers/)).toBeInTheDocument();
    expect(screen.queryByText(/press “Recalculate”/)).toBeNull();
  });
});

describe('the returned request (T-0185)', () => {
  const inSession = (ui: ReactNode) => <SessionProvider>{ui}</SessionProvider>;

  it('leads to the run instead of a resubmit, on the page and in my requests', async () => {
    const api = await setup();
    await api.close('RETURN');
    const page = renderScreen(inSession(<RequestDetailPage id={api.request.id} />), { client: api.client, permissions: HR });
    expect(await screen.findByText(/لا يُعاد إرسال هذا الطلب/)).toBeInTheDocument();
    expect(await screen.findByRole('link', { name: 'افتح المسير' })).toHaveAttribute('href', `/payroll/runs/${api.run.id}`);
    // Signed in as the requester: he may still cancel it.
    expect(await screen.findByRole('button', { name: 'إلغاء الطلب' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'تعديل وإعادة إرسال' })).toBeNull();
    page.unmount();

    renderScreen(inSession(<MyRequestsPage />), { client: api.client });
    expect(await screen.findByText('مُعاد للتعديل')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /تعديل وإعادة إرسال/ })).toBeNull();
  });

  it('says in plain words why the server refuses a resubmit', async () => {
    const api = await setup();
    await api.close('RETURN');
    const { user } = renderScreen(
      <ResubmitDialog request={api.request} facts="record" onClose={() => undefined} onStale={() => undefined} onResubmitted={() => undefined} />,
      { client: api.client },
    );
    await user.click(await screen.findByRole('button', { name: 'إرسال الطلب' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('افتح المسير وصحّحه وأعد حسابه');
    expect(api.request.status).toBe('RETURNED');
  });
});

describe('what the request itself says since T-0185', () => {
  it('an approver without the right to the run sees entity, gross and deductions', async () => {
    const api = await setup({ sender: MOCK_COLLEAGUE });
    Object.assign(api.request, {
      facts: asApiObject({ ...api.request.facts, gross_total: 30_000_000, deduction_total: 1_771_149, net_total: 28_228_851, paid_net_total: 28_228_851 }),
    });
    const nobody = grantedPermissions([]);
    const page = renderScreen(<RequestDetailPage id={api.request.id} />, { client: api.client, permissions: nobody });
    const card = within(await screen.findByRole('region', { name: 'المسير المطلوب الموافقة عليه' }));
    expect(card.getByText('شركة المثال للتجارة')).toBeInTheDocument();
    expect(card.getByText('300,000.00')).toBeInTheDocument();
    expect(card.getByText('17,711.49')).toBeInTheDocument();
    expect(card.getByText('282,288.51')).toBeInTheDocument();
    expect(card.queryByText(/لا تملك صلاحية/)).toBeNull();
    page.unmount();

    const inbox = renderScreen(<InboxPage />, { client: api.client, permissions: nobody, locale: 'en' });
    await waitFor(() => expect(screen.getByText(/Example Trading Co\. ·/)).toHaveTextContent('Net of those it pays 282,288.51 SAR'));
    inbox.unmount();
  });

  it('an older request has only month, employees and net: the run fills in the rest', async () => {
    const api = await setup({ sender: MOCK_COLLEAGUE });
    const { month, employee_count, net_total } = api.request.facts as Record<string, unknown>;
    Object.assign(api.request, { facts: asApiObject({ month, employee_count, net_total }) });
    const page = renderScreen(<RequestDetailPage id={api.request.id} />, { client: api.client, permissions: HR });
    let card = within(await screen.findByRole('region', { name: 'المسير المطلوب الموافقة عليه' }));
    expect(await card.findByText('إجمالي الاستحقاقات')).toBeInTheDocument();
    expect(await card.findByText('شركة المثال للتجارة')).toBeInTheDocument();
    page.unmount();
    renderScreen(<RequestDetailPage id={api.request.id} />, { client: api.client, permissions: grantedPermissions([]) });
    card = within(await screen.findByRole('region', { name: 'المسير المطلوب الموافقة عليه' }));
    expect(card.getByText(/لا تملك صلاحية فتح المسير/)).toBeInTheDocument();
    expect(card.queryByText('إجمالي الاستحقاقات')).toBeNull();
  });

  const card = async () => within(await screen.findByRole('region', { name: 'المسير المطلوب الموافقة عليه' }));
  /** An earning and an equal deduction added after the return: other totals, the same net. */
  const recalculate = (run: { gross_total: number; deduction_total: number }) =>
    Object.assign(run, { gross_total: run.gross_total + 12_345, deduction_total: run.deduction_total + 12_345 });

  it('a returned run calculated again with the same net: the request keeps its own figures and says the run changed', async () => {
    const api = await setup();
    const sent = { gross: api.run.gross_total, deductions: api.run.deduction_total };
    await api.close('RETURN');
    recalculate(api.run);
    expect(api.run).toMatchObject({ approval_request_id: api.request.id, net_total: sent.gross - sent.deductions });
    renderScreen(<RequestDetailPage id={api.request.id} />, { client: api.client, permissions: HR });
    const shown = await card();
    expect(await shown.findByText(/تغيّر المسير بعد هذا الطلب/)).toBeInTheDocument();
    expect(shown.getByText(riyals(sent.gross))).toBeInTheDocument();
    expect(shown.getByText(riyals(sent.deductions))).toBeInTheDocument();
    expect(shown.queryByText(riyals(api.run.gross_total))).toBeNull();
    expect(shown.queryByText(riyals(api.run.deduction_total))).toBeNull();
  });

  it('only the employee count differs: that is a changed run too', async () => {
    const api = await setup();
    await api.close('RETURN');
    const sent = api.run.employee_count;
    api.run.employee_count += 1;
    renderScreen(<RequestDetailPage id={api.request.id} />, { client: api.client, permissions: HR });
    const shown = await card();
    expect(await shown.findByText(/تغيّر المسير بعد هذا الطلب/)).toBeInTheDocument();
    expect(shown.getByText('موظفون يُصرف لهم', { selector: 'dt' }).nextElementSibling).toHaveTextContent(String(sent - Number((api.request.facts as Record<string, unknown>).left_out_people)));
  });

  it('an older request whose run was opened again: no figure of the run is shown as sent', async () => {
    const api = await setup();
    const { month, employee_count, net_total } = api.request.facts as Record<string, unknown>;
    Object.assign(api.request, { facts: asApiObject({ month, employee_count, net_total }) });
    await api.close('RETURN');
    recalculate(api.run);
    renderScreen(<RequestDetailPage id={api.request.id} />, { client: api.client, permissions: HR });
    const shown = await card();
    expect(await shown.findByText(/لا يظهر هنا ما لم يُحفظ في الطلب نفسه/)).toBeInTheDocument();
    expect(shown.getByText(riyals(api.run.net_total))).toBeInTheDocument();
    expect(shown.queryByText('إجمالي الاستحقاقات')).toBeNull();
    expect(shown.queryByText('إجمالي الخصومات')).toBeNull();
    expect(shown.queryByText(/تغيّر المسير بعد هذا الطلب/)).toBeNull();
    expect(shown.getByRole('link', { name: 'افتح المسير' })).toBeInTheDocument();
  });
});
