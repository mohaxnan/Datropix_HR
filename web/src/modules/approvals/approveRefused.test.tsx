import { screen, within } from '@testing-library/react';
import { HttpResponse, http } from 'msw';
import { describe, expect, it } from 'vitest';
import { PERMISSION, grantedPermissions } from '@/lib/permissions';
import { createApprovalsDb, createApprovalsHandlers } from '@/mocks/approvalsHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { renderScreen } from '@/test/fakeApi';
import type { ApprovalRequest } from './approvalsTypes';
import { InboxPage } from './InboxPage';
import { RequestDetailPage } from './RequestDetailPage';

type Refusal = NonNullable<ApprovalRequest['approve_refusal']>;
const PREPARED: Refusal = { field: 'member', code: 'PREPARED_THE_SETTLEMENT', message: 'You took part.', next: 'ANOTHER_APPROVER' };

function world(refusal: Refusal) {
  const db = createApprovalsDb();
  const request = db.requests.find((one) => one.status === 'IN_APPROVAL' && one.assignee_membership_id === db.me)!;
  db.refused = { [request.id]: refusal };
  return { db, request, client: createMockApiClient(createApprovalsHandlers(db)) };
}

describe('a step that waits for somebody who may not approve it (q1092-3)', () => {
  it('on the request: no approve button, the reason, how it goes on, and what he may still do', async () => {
    const { client, request } = world(PREPARED);
    renderScreen(<RequestDetailPage id={request.id} />, { client, locale: 'en' });
    expect(await screen.findByText(/whoever prepared a settlement does not approve it\. Another approver of this step can approve it\./)).toBeInTheDocument();
    expect(screen.getByText('You can still reject it or return it for changes.')).toBeInTheDocument();
    const group = screen.getByRole('group', { name: 'Your decision' });
    expect(within(group).getAllByRole('button').map((one) => one.textContent)).toEqual(['Return for changes', 'Reject']);
  });

  it.each([
    ['HAND_OVER', /لا يستطيع أي معتمد آخر في هذه الخطوة أن يعتمده/],
    ['REASON_FIRST', /لا يستطيع أحد اعتماده ما دام هذا السبب قائمًا/],
  ] as const)('a reason without a sentence here is shown in the server\'s words (%s)', async (next, sentence) => {
    const { client, request } = world({ field: 'x', code: 'SOMETHING_NEW', message: 'The ledger is closed.', next });
    renderScreen(<RequestDetailPage id={request.id} />, { client });
    expect(await screen.findByText('The ledger is closed.')).toHaveAttribute('lang', 'en');
    expect(screen.getByText(sentence)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'اعتماد' })).toBeNull();
  });

  it('the consent of the employee is missing: says what helps and leads to the paper', async () => {
    const { client, request } = world({ field: 'consent', code: 'CONSENT_REQUIRED', message: 'x', next: 'REASON_FIRST' });
    Object.assign(request, { request_type_code: 'loan', entity_ref: 'a0000000-0000-4000-8000-000000000001' });
    renderScreen(<RequestDetailPage id={request.id} />, { client, permissions: grantedPermissions([PERMISSION.loansRead]), locale: 'en' });
    expect(await screen.findByText(/a paper they signed is attached to the loan\. Nobody can approve it while this is so\./)).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Open the loan at the signed paper' })).toBeInTheDocument();
  });

  it('in the list of what waits for him: that row alone has no approve button', async () => {
    const { client } = world(PREPARED);
    const all = renderScreen(<InboxPage />, { client, locale: 'en' });
    const text = await screen.findByText('You cannot approve this request.');
    const row = text.closest('tr')!;
    expect(within(row).queryByRole('button', { name: /^Approve/ })).toBeNull();
    expect(within(row).getByRole('button', { name: /^Reject/ })).toBeInTheDocument();
    expect(screen.getAllByText('You cannot approve this request.')).toHaveLength(1);
    all.unmount();
  });

  it('the severities are read once for the whole list (q1204-4)', async () => {
    const db = createApprovalsDb();
    const mine = db.requests.filter((one) => one.status === 'IN_APPROVAL' && one.assignee_membership_id === db.me).slice(0, 2);
    expect(mine).toHaveLength(2);
    for (const one of mine) Object.assign(one, { request_type_code: 'violation_report', facts: { violation_code: 'x', severity: 'GRAVE' } });
    let asked = 0;
    const client = createMockApiClient([
      http.get('*/v1/discipline/severities', () => {
        asked += 1;
        return HttpResponse.json({ items: [{ code: 'GRAVE', name_ar: 'جسيمة', name_en: 'Grave', position: 10, active: true }] });
      }),
      ...createApprovalsHandlers(db),
    ]);
    renderScreen(<InboxPage />, { client, permissions: grantedPermissions([PERMISSION.disciplineRead]), locale: 'en' });
    expect(await screen.findAllByText(/Grave/)).toHaveLength(2);
    expect(asked).toBe(1);
  });

  it('an answer without the fields of the refusal offers no approval and says nothing wrong', async () => {
    const { client, db, request } = world(PREPARED);
    const answer = await client.GET('/v1/approvals/requests/{request_id}', { params: { path: { request_id: request.id } } });
    const bare = createMockApiClient([
      http.get('*/v1/approvals/requests/:id', () => HttpResponse.json({ ...answer.data, can_approve: false, request: { ...answer.data!.request, approve_refusal: null } })),
      ...createApprovalsHandlers(db),
    ]);
    renderScreen(<RequestDetailPage id={request.id} />, { client: bare, locale: 'en' });
    expect(await screen.findByRole('button', { name: 'Reject' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Approve' })).toBeNull();
    expect(screen.queryByText('You cannot approve this request.')).toBeNull();
  });

  it('the time to impose a penalty has passed: only rejecting remains, and no other way is named (q1109-1)', async () => {
    const { client, request } = world({ field: 'request_id', code: 'DECISION_TOO_LATE', message: 'English of the server', next: 'REASON_FIRST' });
    renderScreen(<RequestDetailPage id={request.id} />, { client });
    expect(await screen.findByText(/ولا يبقى إلا رفضه/)).toBeInTheDocument();
    expect(screen.queryByText(/English of the server|إعادته للتعديل|ما دام هذا السبب/)).toBeNull();
  });

  it('refused after the page was opened: says why, and closing the window takes the button away (q1109-3)', async () => {
    const { client, db, request } = world(PREPARED);
    db.refused = {};
    const { user } = renderScreen(<RequestDetailPage id={request.id} />, { client, locale: 'en' });
    await user.click(await screen.findByRole('button', { name: 'Approve' }));
    db.refused = { [request.id]: { field: 'request_id', code: 'DECISION_TOO_LATE', message: 'x', next: 'REASON_FIRST' } };
    const dialog = within(await screen.findByRole('dialog'));
    await user.click(dialog.getByRole('button', { name: /approve/i }));
    expect(await dialog.findByText(/What remains is to reject it/)).toBeInTheDocument();
    await user.click(dialog.getByRole('button', { name: 'Cancel' }));
    expect(await screen.findByText('You cannot approve this request.')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Approve' })).toBeNull();
  });
});
