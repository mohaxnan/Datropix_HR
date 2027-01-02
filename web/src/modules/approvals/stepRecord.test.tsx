import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { describe, expect, it, vi } from 'vitest';
import { MOCK_COLLEAGUE, MOCK_HR, MOCK_MANAGER, MOCK_ME, createApprovalsDb, createApprovalsHandlers, mockPersonOf, submitMockRequest } from '@/mocks/approvalsHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { SessionProvider } from '@/modules/auth/session';
import { testSession } from '@/test/apiStub';
import { renderScreen } from '@/test/fakeApi';
import type { HistoryEntry, RequestDetail } from './approvalsTypes';
import { shortRef } from './approvalsForms';
import { InboxPage } from './InboxPage';
import { RequestDetailPage } from './RequestDetailPage';

// Each step says what happened on it, and the buttons are the server's flags (T-0236 slice 6 A3).
vi.setConfig({ testTimeout: 20_000 });

const SESSION = http.get('*/v1/auth/session', () => HttpResponse.json(testSession({ membership_id: MOCK_ME })));
const refuse = (path: string, status: number, code: string, details: Array<{ field: string; code: string }> = []) =>
  http.post(`*/v1/approvals/requests/:id/${path}`, () => HttpResponse.json({ error: { code, message: 'x', request_id: null, details } }, { status }));

/** Khalid's request waits for Mona; `change` edits the server's answer. */
function setup({ change, extra = [], requester = MOCK_COLLEAGUE }: { change?: (detail: RequestDetail) => Partial<RequestDetail>; extra?: RequestHandler[]; requester?: string } = {}) {
  const db = createApprovalsDb({ withRequests: false });
  const request = submitMockRequest(db, requester, { request_type_code: 'leave.annual' }, '2026-12-11T06:00:00Z');
  const plain = createMockApiClient(createApprovalsHandlers(db));
  const reads: string[] = [];
  const read = http.get('*/v1/approvals/requests/:id', async ({ params }) => {
    reads.push(String(params.id));
    if (!change) return undefined;
    const { data } = await plain.GET('/v1/approvals/requests/{request_id}', { params: { path: { request_id: request.id } } });
    return HttpResponse.json({ ...data!, ...change(data!) });
  });
  const client = createMockApiClient([...extra, SESSION, read, ...createApprovalsHandlers(db)]);
  const show = (locale: 'ar' | 'en' = 'ar') =>
    renderScreen(
      <SessionProvider>
        <RequestDetailPage id={request.id} />
      </SessionProvider>,
      { client, locale },
    );
  return { db, request, client, reads, show };
}

let count = 0;
function entry(event: HistoryEntry['event'], extra: Partial<HistoryEntry> = {}): HistoryEntry {
  const line: HistoryEntry = {
    id: `30000000-0000-4000-8000-0000000001${String((count += 1)).padStart(2, '0')}`,
    request_id: 'r',
    round: 1,
    step: 1,
    event,
    acted_as: 'SELF',
    actor_membership_id: null,
    actor: null,
    on_behalf_of_membership_id: null,
    on_behalf_of: null,
    to_membership_id: null,
    to: null,
    to_role_code: null,
    reason: null,
    comment: null,
    occurred_at: '2026-12-11T07:00:00Z',
    ...extra,
  };
  return { ...line, actor: mockPersonOf(line.actor_membership_id), on_behalf_of: mockPersonOf(line.on_behalf_of_membership_id), to: mockPersonOf(line.to_membership_id) };
}
const step = async (name: string) => (await within(await screen.findByRole('region', { name })).findAllByRole('listitem'))[0]!;

describe('the record of a step', () => {
  const SYSTEM = { acted_as: 'SYSTEM' } as const;
  const DELEGATE = { acted_as: 'DELEGATE', actor_membership_id: MOCK_HR, on_behalf_of_membership_id: MOCK_MANAGER } as const;
  const IN_PLACE = { acted_as: 'IN_PLACE', actor_membership_id: MOCK_HR, comment: 'في إجازة ولم يفوّض أحدًا' } as const;

  it.each([
    ['a delegate', entry('APPROVE', DELEGATE), /اعتُمد — بواسطة (.+) \(نيابةً عن منى سالم/, /Approved — by (.+) \(on behalf of Mona Salem/],
    ['in the approver’s place', entry('APPROVE', { ...IN_PLACE, reason: 'in_place', on_behalf_of_membership_id: MOCK_MANAGER }), /اعتُمد بدلًا عن المعتمِد — بواسطة .+بدلًا عن منى سالم.+السبب: في إجازة ولم يفوّض أحدًا/, /Approved in the approver's place — by .+instead of Mona Salem.+Reason: في إجازة/],
    // Nobody in the role could decide: there is no approver to name.
    ['in the place of a role', entry('REJECT', { ...IN_PLACE, reason: 'in_place' }), /رُفض بدلًا عن المعتمِد — بواسطة/, /Rejected in the approver's place — by/],
    ['approved by the path', entry('APPROVE', { ...SYSTEM, reason: 'auto_approved' }), /اعتُمدت الخطوة تلقائيًا حسب المسار — بواسطة النظام/, /Step approved automatically, as the path says — by The system/],
    ['rejected by the path', entry('REJECT', { ...SYSTEM, reason: 'auto_rejected' }), /رُفض الطلب تلقائيًا حسب المسار — بواسطة النظام/, /Request rejected automatically, as the path says — by The system/],
    ['held for a person', entry('ESCALATE', { ...SYSTEM, reason: 'auto_held', to_role_code: 'hr_admin' }), /حُوّلت الخطوة إلى شخص يقرر فيها.+إلى مدير الموارد البشرية/, /Step handed to a person: it cannot be approved automatically now.+to HR admin/],
    ['skipped by rule', entry('SKIP', { ...SYSTEM, reason: 'self_actor' }), /تُخطّيت الخطوة: معتمدها هو صاحب الطلب — بواسطة النظام/, /Step skipped: its approver is the person the request is for — by The system/],
    ['skipped: the chosen person left', entry('SKIP', { ...SYSTEM, reason: 'chosen_person_left', on_behalf_of_membership_id: MOCK_MANAGER }), /تُخطّيت الخطوة: الشخص المحدد ليس مستخدماً نشطاً في الشركة — بواسطة النظام.+بدلًا عن منى سالم/, /Step skipped: the chosen person is not an active user of the company — by The system.+instead of Mona Salem/],
    ['to the delegate after the limit', entry('DELEGATE', { ...SYSTEM, reason: 'timeout', to_membership_id: MOCK_HR }), /حُوّلت الخطوة إلى المفوَّض بعد تجاوز المدة المحددة/, /Step moved to the delegate after the time limit passed/],
    ['reminded by the daily scan', entry('REMIND', SYSTEM), /ذُكِّر المعتمِد — بواسطة النظام/, /Approver reminded — by The system/],
  ])('%s', async (_, line, ar, en) => {
    const { show } = setup({ change: () => ({ history: [line] }) });
    const first = show('ar');
    expect(await step('مسار الموافقة')).toHaveTextContent(ar);
    expect(screen.getByRole('region', { name: 'السجل' })).toHaveTextContent(new RegExp(ar.source.split('.+السبب')[0]!));
    first.unmount();
    show('en');
    expect(await step('Approval path')).toHaveTextContent(en);
  });

  it('holds what belongs to the step in this round, and of its reminders the last', async () => {
    const { show } = setup({
      change: ({ request }) => ({
        request: { ...request, round: 2 },
        history: [
          entry('SUBMIT', { actor_membership_id: MOCK_COLLEAGUE }),
          entry('RETURN', { actor_membership_id: MOCK_MANAGER }),
          entry('RESUBMIT', { round: 2, actor_membership_id: MOCK_COLLEAGUE }),
          entry('REMIND', { round: 2, acted_as: 'SYSTEM' }),
          entry('REMIND', { round: 2, actor_membership_id: MOCK_HR }),
        ],
      }),
    });
    show('en');
    const first = await step('Approval path');
    expect(within(first).getAllByText('Approver reminded')).toHaveLength(1);
    expect(first).not.toHaveTextContent('by The system');
    for (const text of ['Request submitted', 'Returned for changes', 'Resubmitted']) expect(first).not.toHaveTextContent(text);
    expect(within(screen.getByRole('region', { name: 'History' })).getAllByRole('listitem')).toHaveLength(5);
  });

  it('a press on «remind» puts who and when on the step, once', async () => {
    const { show } = setup();
    const { user } = show('en');
    await user.click(await screen.findByRole('button', { name: /^Remind Mona Salem/ }));
    expect(await screen.findByText('Reminder sent.')).toBeInTheDocument();
    const first = await step('Approval path');
    await waitFor(() => expect(first).toHaveTextContent(/Approver reminded — by You/));
    expect(first).not.toHaveTextContent('Reminded today');
    expect(screen.queryByRole('button', { name: /^Remind/ })).toBeNull();
  });
});

describe('what the reader may do', () => {
  const NONE = { can_decide: false, can_approve: false, can_return: false, can_cancel: false, can_resubmit: false, can_remind: false, can_act_for: false };
  const ALL = ['Approve', 'Return for changes', 'Reject', 'Cancel request', 'Edit and resubmit', 'Resubmit', 'Remind', 'Decide in their place'];
  const offered = () => ALL.filter((name) => screen.queryByRole('button', { name: name === 'Remind' ? /^Remind/ : name }));

  it.each<[Partial<typeof NONE>, string[]]>([
    [{}, []],
    [{ can_decide: true, can_approve: true }, ['Approve', 'Reject']],
    [{ can_decide: true }, ['Reject']],
    [{ can_return: true }, ['Return for changes']],
    // Somebody else's request: whoever may cancel any (`approvals.request.cancel_any`) gets the button here too.
    [{ can_cancel: true }, ['Cancel request']],
    [{ can_resubmit: true }, ['Resubmit']],
    [{ can_remind: true }, ['Remind']],
    [{ can_act_for: true }, ['Decide in their place']],
  ])('%j', async (flags, names) => {
    const { show } = setup({ change: ({ request }) => ({ request: { ...request, status: flags.can_resubmit ? 'RETURNED' : 'IN_APPROVAL' }, ...NONE, ...flags }) });
    show('en');
    await screen.findByRole('region', { name: 'History' });
    await waitFor(() => expect(offered()).toEqual(names));
  });

  it('his own request: no cancel when the server says no, and never a decision in the place of its approver', async () => {
    const { db, request, show } = setup({ requester: MOCK_ME });
    db.actsFor = true;
    db.types.find((type) => type.id === request.request_type_id)!.requester_can_cancel = false;
    show('en');
    await screen.findByRole('region', { name: 'History' });
    await waitFor(() => expect(offered()).toEqual(['Remind']));
  });
});

describe('the request has moved on', () => {
  const MOVED = /This action is no longer open to you/;

  it('decided by somebody else (a plain 403): says so, sends nothing again, and leaving the dialog reads the request', async () => {
    const { request, reads, show } = setup({ extra: [refuse('decision', 403, 'FORBIDDEN')] });
    request.assignee_membership_id = MOCK_ME;
    const { user } = show('en');
    await user.click(await screen.findByRole('button', { name: 'Reject' }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.type(dialog.getByLabelText(/^Reason/), 'Busy season');
    await user.click(dialog.getByRole('button', { name: 'Reject' }));
    expect(await dialog.findByRole('alert')).toHaveTextContent(MOVED);
    expect(dialog.queryByRole('button', { name: 'Reject' })).toBeNull();
    expect(dialog.getByLabelText(/^Reason/)).toHaveValue('Busy season');
    Object.assign(request, { status: 'APPROVED', current_step: null, assignee_membership_id: null });
    const before = reads.length;
    await user.keyboard('{Escape}');
    await waitFor(() => expect(reads.length).toBeGreaterThan(before));
    expect(await screen.findByText('Approved')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Reject' })).toBeNull();
  });

  it('the inbox reads its list again', async () => {
    const { db, request, client } = setup({ extra: [refuse('decision', 409, 'CONFLICT')] });
    request.assignee_membership_id = MOCK_ME;
    const { user } = renderScreen(
      <SessionProvider>
        <InboxPage />
      </SessionProvider>,
      { client, locale: 'en' },
    );
    await user.click(await screen.findByRole('button', { name: new RegExp(`^Approve request ${shortRef(request.id)}`) }));
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('button', { name: 'Approve' }));
    expect(await dialog.findByText(/This request changed before your decision was saved/)).toBeInTheDocument();
    db.requests.length = 0;
    await user.click(dialog.getByRole('button', { name: 'Refresh' }));
    expect(await screen.findByText('Nothing waiting for you. Nice work!')).toBeInTheDocument();
  });

  it('cancelling and sending again say it in words too, in Arabic', async () => {
    const { request, show } = setup({ requester: MOCK_ME, extra: [refuse('cancel', 409, 'CONFLICT'), refuse('resubmit', 400, 'VALIDATION_FAILED', [{ field: 'request_type_code', code: 'NOT_FOUND' }])] });
    request.status = 'RETURNED';
    const { user } = show('ar');
    await user.click(await screen.findByRole('button', { name: 'إلغاء الطلب' }));
    let dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('button', { name: 'إلغاء الطلب' }));
    expect(await dialog.findByRole('alert')).toHaveTextContent('لم يعد هذا الإجراء متاحًا لك');
    await user.click(dialog.getByRole('button', { name: 'تحديث' }));
    await user.click(await screen.findByRole('button', { name: /إعادة إرسال/ }));
    dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('button', { name: 'إرسال الطلب' }));
    expect(await dialog.findByText(/أُوقف هذا النوع من الطلبات/)).toBeInTheDocument();
  });
});
