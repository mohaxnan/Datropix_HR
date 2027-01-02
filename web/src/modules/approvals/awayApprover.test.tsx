import { configure, screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { describe, expect, it, vi } from 'vitest';
import { MOCK_COLLEAGUE, MOCK_HR, MOCK_MANAGER, MOCK_ME, createApprovalsDb, createApprovalsHandlers, submitMockRequest } from '@/mocks/approvalsHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { SessionProvider } from '@/modules/auth/session';
import { testSession } from '@/test/apiStub';
import { renderScreen } from '@/test/fakeApi';
import type { Member } from './approvalsTypes';
import { RequestDetailPage } from './RequestDetailPage';
import { allMembers, reasonError } from './standIn';

configure({ asyncUtilTimeout: 8_000 });
vi.setConfig({ testTimeout: 30_000 });

const REASON = 'On leave until the end of the month.';
const SESSION = http.get('*/v1/auth/session', () => HttpResponse.json(testSession({ membership_id: MOCK_ME })));

/** Khalid's request waits for Mona; the reader may act for an absent approver. */
function open({ extra = [], locale = 'en', actsFor = true }: { extra?: RequestHandler[]; locale?: 'ar' | 'en'; actsFor?: boolean } = {}) {
  const db = createApprovalsDb({ withRequests: false });
  db.actsFor = actsFor;
  const request = submitMockRequest(db, MOCK_COLLEAGUE, { request_type_code: 'leave.annual' }, '2026-12-11T06:00:00Z');
  const client = createMockApiClient([...extra, SESSION, ...createApprovalsHandlers(db)]);
  const view = () =>
    renderScreen(
      <SessionProvider>
        <RequestDetailPage id={request.id} />
      </SessionProvider>,
      { client, locale },
    );
  return { db, request, view };
}
const refuse = (path: 'hand-over' | 'decide-for' | 'decision', status: number, code: string, details: Array<{ field: string; code: string }>) =>
  http.post(`*/v1/approvals/requests/:id/${path}`, () => HttpResponse.json({ error: { code, message: 'x', request_id: null, details } }, { status }));
const button = (name: string) => screen.findByRole('button', { name });

describe('the approver is away (T-0206, slice 3)', () => {
  it('gives the step to somebody else: who reads the reason, who is told, both names in the history', async () => {
    const { db, request, view } = open();
    const { user } = view();
    await user.click(await button('Give the step to someone else'));
    const dialog = within(await screen.findByRole('dialog'));
    expect(dialog.getByText(/Everybody who can open the request reads the reason, and Mona Salem · EMP-0003 is told\./)).toBeInTheDocument();
    const choice = dialog.getByLabelText(/^Who decides instead/);
    // Neither the reader, nor the absent approver, nor the sender; roles by their names.
    await waitFor(() => expect(within(choice).getAllByRole('option').map((one) => one.textContent)).toEqual(['Choose a user', 'Fahd Nasser · EMP-0004 (roles: HR admin)']));

    await user.click(dialog.getByRole('button', { name: 'Give the step to someone else' }));
    expect(dialog.getByText('Choose the person.')).toBeInTheDocument();
    expect(dialog.getByText('This field is required.')).toBeInTheDocument();
    await user.selectOptions(choice, MOCK_HR);
    await user.type(dialog.getByLabelText(/^Reason/), REASON);
    await user.click(dialog.getByRole('button', { name: 'Give the step to someone else' }));

    expect(await screen.findByText('The step was given to Fahd Nasser · EMP-0004 (roles: HR admin).')).toBeInTheDocument();
    expect(request.assignee_membership_id).toBe(MOCK_HR);
    const line = within(await screen.findByRole('region', { name: 'History' })).getAllByRole('listitem')[0]!;
    expect(line).toHaveTextContent('Step given to someone else — by You (instead of Mona Salem · EMP-0003) · to Fahd Nasser · EMP-0004');
    expect(within(line).getByText(REASON)).toBeInTheDocument();
    expect(db.history.at(-1)).toMatchObject({ event: 'DELEGATE', reason: 'handed_over', on_behalf_of_membership_id: MOCK_MANAGER });
  });

  it('decides in his place: nothing is chosen beforehand, and the reason has its length', async () => {
    const { request, view } = open();
    const { user } = view();
    await user.click(await button('Decide in their place'));
    const dialog = within(await screen.findByRole('dialog'));
    for (const one of dialog.getAllByRole('radio')) expect(one).not.toBeChecked();
    await user.type(dialog.getByLabelText(/^Reason/), 'Too short');
    await user.click(dialog.getByRole('button', { name: 'Confirm the decision' }));
    expect(dialog.getByText('Choose the decision.')).toBeInTheDocument();
    expect(dialog.getByText('Write a reason of 10 to 500 characters.')).toBeInTheDocument();
    expect(request.status).toBe('IN_APPROVAL');

    await user.click(dialog.getByRole('radio', { name: 'Approve' }));
    await user.clear(dialog.getByLabelText(/^Reason/));
    await user.type(dialog.getByLabelText(/^Reason/), REASON);
    await user.click(dialog.getByRole('button', { name: 'Confirm the decision' }));
    expect(await screen.findByText('You approved the step in place of Mona Salem · EMP-0003.')).toBeInTheDocument();
    expect(request.status).toBe('APPROVED');
    const line = within(await screen.findByRole('region', { name: 'History' })).getAllByRole('listitem')[0]!;
    expect(line).toHaveTextContent("Approved in the approver's place — by You (instead of Mona Salem · EMP-0003)");
  });

  it('is there only where the server allows it, and after a decision of his own', async () => {
    const without = open({ actsFor: false }).view();
    expect(await screen.findByRole('region', { name: 'History' })).toBeInTheDocument();
    expect(screen.queryByText('Is the approver away?')).toBeNull();
    without.unmount();

    const { db, view } = open();
    db.delegations.push({
      id: '50000000-0000-4000-8000-000000000001',
      from_membership_id: MOCK_MANAGER,
      to_membership_id: MOCK_ME,
      request_type_id: null,
      starts_on: '2026-12-11',
      ends_on: '2026-12-11',
      revoked_at: null,
      created_by_membership_id: MOCK_MANAGER,
      created_at: '2026-12-10T06:00:00Z',
      from_employee: null,
      to_employee: null,
    });
    view();
    const own = await button('Approve');
    const away = screen.getByRole('button', { name: 'Give the step to someone else' });
    expect(own.compareDocumentPosition(away) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it.each([
    ['member', 'OWN_REQUEST', 409, 'أرسل الطلب، أو الطلب يخصه'],
    ['member', 'DECIDES_TWICE', 409, 'اعتمد هذا الشخص خطوة أخرى'],
    ['member', 'LATER_STEP', 409, 'تنتظر هذا الشخص وحده'],
    ['member', 'PREPARED_THE_RUN', 409, 'شارك هذا الشخص في إعداد المسير'],
    ['member', 'PREPARED_THE_SETTLEMENT', 409, 'شارك هذا الشخص في إعداد هذه المخالصة'],
    ['member', 'OWN_REQUEST', 403, 'أنت من أرسل هذا الطلب'],
    ['member', 'NOT_ALLOWED', 409, 'لا يمكن التصرف في هذه الخطوة بدلًا عن المعتمِد'],
    // Giving a step away counts like deciding it (PR #520): about the one who gives it.
    ['caller', 'DECIDES_TWICE', 409, 'إعطاء الخطوة كالبتّ فيها'],
    ['caller', 'LATER_STEP', 409, 'فلا تختار أنت من يقرر في خطوة قبلها'],
    ['caller', 'PREPARED_THE_RUN', 409, 'فلا تختار أنت من يعتمده'],
    ['caller', 'PREPARED_THE_SETTLEMENT', 409, 'فلا تختار أنت من يعتمدها'],
  ])('handing over, %s %s (%i): plain words about the right person', async (field, code, status, words) => {
    const { view } = open({ locale: 'ar', extra: [refuse('hand-over', status, status === 403 ? 'FORBIDDEN' : 'CONFLICT', [{ field, code }])] });
    const { user } = view();
    await user.click(await button('إعطاء الخطوة لشخص آخر'));
    const dialog = within(await screen.findByRole('dialog'));
    const choice = dialog.getByLabelText(/^من يقرر بدلًا عنه/);
    await within(choice).findByRole('option', { name: /فهد ناصر/ });
    await user.selectOptions(choice, MOCK_HR);
    await user.type(dialog.getByLabelText(/^السبب/), 'في إجازة حتى نهاية الشهر');
    await user.click(dialog.getByRole('button', { name: 'إعطاء الخطوة لشخص آخر' }));
    expect(await dialog.findByText(new RegExp(words))).toBeInTheDocument();
    // Nothing typed is lost, and no code is shown.
    expect(dialog.getByLabelText(/^السبب/)).toHaveValue('في إجازة حتى نهاية الشهر');
    expect(document.body.textContent).not.toMatch(/[A-Z]{3,}_[A-Z]+|away\./);
  });

  it.each([
    ['member', 'DECIDES_TWICE', 'اعتمدت خطوة أخرى في هذا الطلب'],
    ['member', 'LATER_STEP', 'تنتظرك وحدك'],
    ['member', 'PREPARED_THE_RUN', 'شاركت في إعداد هذا المسير'],
    ['member', 'PREPARED_THE_SETTLEMENT', 'شاركت في إعداد هذه المخالصة'],
    ['assignee', 'SEVERAL_APPROVERS', 'دورًا لدى أكثر من شخص'],
    ['assignee', 'WAITS_FOR_YOU', 'هذه الخطوة تنتظرك أنت'],
  ])('deciding in his place, %s %s: says it to the one who acts', async (field, code, words) => {
    const { view } = open({ locale: 'ar', extra: [refuse('decide-for', 409, 'CONFLICT', [{ field, code }])] });
    const { user } = view();
    await user.click(await button('البتّ بدلًا عنه'));
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('radio', { name: 'اعتماد' }));
    await user.type(dialog.getByLabelText(/^السبب/), 'في إجازة حتى نهاية الشهر');
    await user.click(dialog.getByRole('button', { name: 'تأكيد القرار' }));
    expect(await dialog.findByRole('alert')).toHaveTextContent(words);
    expect(document.body.textContent).not.toMatch(/[A-Z]{3,}_[A-Z]+|away\./);
  });

  it('does not offer whom the request is about', async () => {
    const { db, request, view } = open();
    const hr = db.members.find((one) => one.membership_id === MOCK_HR)!;
    request.subject = hr.employee!;
    const { user } = view();
    await user.click(await button('Give the step to someone else'));
    const choice = within(await screen.findByRole('dialog')).getByLabelText(/^Who decides instead/);
    await waitFor(() => expect(choice).toBeEnabled());
    expect(within(choice).queryByRole('option', { name: new RegExp(hr.employee!.employee_code) })).toBeNull();
  });

  it('a step nobody may take over is no "changed meanwhile"', async () => {
    const { request, view } = open({ extra: [refuse('decision', 409, 'CONFLICT', [{ field: 'member', code: 'NOT_ALLOWED' }])] });
    request.assignee_membership_id = MOCK_ME;
    const { user } = view();
    await user.click(await button('Approve'));
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('button', { name: 'Approve' }));
    expect(await dialog.findByText(/Nobody can act on this step in the approver's place/)).toBeInTheDocument();
  });

  it('a loan without the consent of the employee: says what is missing and leads to the paper (T-0228)', async () => {
    const { request, view } = open({ extra: [refuse('decision', 409, 'CONFLICT', [{ field: 'consent', code: 'CONSENT_REQUIRED' }])] });
    const loan = 'a0000000-0000-4000-8000-000000000001';
    Object.assign(request, { assignee_membership_id: MOCK_ME, request_type_code: 'loan', entity_ref: loan });
    const { user } = view();
    await user.click(await button('Approve'));
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('button', { name: 'Approve' }));
    expect(await dialog.findByText(/a paper they signed is attached to the loan/)).toBeInTheDocument();
    expect(dialog.queryByText(/changed before your decision was saved/)).toBeNull();
    expect(dialog.getByRole('link', { name: 'Open the loan at the signed paper' })).toHaveAttribute('href', `/loans/${loan}#papers`);
  });

  it('a loan the employee refused: says that it needs a new request, and offers no paper (T-0228)', async () => {
    const { db, request, view } = open();
    Object.assign(request, { assignee_membership_id: MOCK_ME, request_type_code: 'loan', entity_ref: 'a0000000-0000-4000-8000-000000000001' });
    request.steps = request.steps.slice(0, 1);
    const { user } = view();
    await user.click(await button('Approve'));
    // He says no while the window is open; before that the page would not offer the approval.
    db.lastApproval = () => ({ field: 'consent', code: 'CONSENT_REFUSED' });
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('button', { name: 'Approve' }));
    expect(await dialog.findByText(/the employee said no to its deduction.*reject it, then a new one with a smaller installment/)).toBeInTheDocument();
    expect(dialog.queryByRole('link', { name: 'Open the loan at the signed paper' })).toBeNull();
    expect(request.status).toBe('IN_APPROVAL');
  });

  it('the approver decided meanwhile: nothing is saved, and one press shows the present state', async () => {
    const { request, view } = open();
    const { user } = view();
    await user.click(await button('Decide in their place'));
    const dialog = within(await screen.findByRole('dialog'));
    Object.assign(request, { status: 'REJECTED', current_step: null, activation: request.activation + 1 });
    await user.click(dialog.getByRole('radio', { name: 'Approve' }));
    await user.type(dialog.getByLabelText(/^Reason/), REASON);
    await user.click(dialog.getByRole('button', { name: 'Confirm the decision' }));
    expect(await dialog.findByText(/Nothing was saved\./)).toBeInTheDocument();
    await user.click(dialog.getByRole('button', { name: 'Refresh' }));
    expect(await screen.findByText('Rejected')).toBeInTheDocument();
    expect(screen.queryByText('Is the approver away?')).toBeNull();
  });

  it('the person who was given the step is refused in plain words too', async () => {
    const { request, view } = open({ extra: [refuse('decision', 409, 'CONFLICT', [{ field: 'member', code: 'PREPARED_THE_RUN' }])] });
    request.assignee_membership_id = MOCK_ME;
    const { user } = view();
    await user.click(await button('Approve'));
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('button', { name: 'Approve' }));
    expect(await dialog.findByText(/You helped prepare this payroll run/)).toBeInTheDocument();
    expect(dialog.queryByText(/changed before your decision was saved/)).toBeNull();
  });

  it('without the right to see users it says so, and asks for no id', async () => {
    const denied = http.get('*/v1/access/users', () => HttpResponse.json({ error: { code: 'FORBIDDEN', message: 'x', request_id: null, details: [] } }, { status: 403 }));
    const { view } = open({ extra: [denied] });
    const { user } = view();
    await user.click(await button('Give the step to someone else'));
    const dialog = within(await screen.findByRole('dialog'));
    expect(await dialog.findByText(/needs the permission to view users/)).toBeInTheDocument();
    expect(dialog.queryByLabelText(/^Who decides instead/)).toBeNull();
    expect(dialog.queryByRole('button', { name: 'Give the step to someone else' })).toBeNull();
  });
});

describe('the rules', () => {
  it('counts the reason like the server, and reads every page of users', async () => {
    expect(reasonError('   ')).toBe('approvals:form.required');
    expect(reasonError(` ${'x'.repeat(9)} `)).toBe('approvals:away.refused.LENGTH');
    expect(reasonError('x'.repeat(10))).toBeNull();
    expect(reasonError('x'.repeat(501))).toBe('approvals:away.refused.LENGTH');

    const page = (id: string, next: string | null) => ({ ok: true as const, data: { items: [{ membership_id: id } as Member], page: { has_more: next !== null, next_cursor: next } } });
    const read = vi.fn((cursor?: string) => Promise.resolve(cursor ? page('b', null) : page('a', 'n1')));
    const all = await allMembers(read);
    expect(all.ok && all.data.map((one) => one.membership_id)).toEqual(['a', 'b']);
    expect(read.mock.calls).toEqual([[undefined], ['n1']]);
  });
});
