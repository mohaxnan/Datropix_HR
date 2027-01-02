import { screen, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { describe, expect, it } from 'vitest';
import { MOCK_COLLEAGUE, createApprovalsDb, createApprovalsHandlers, mockPersonOf } from '@/mocks/approvalsHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { renderScreen } from '@/test/fakeApi';
import type { HistoryEntry, RequestDetail, StepSpec } from './approvalsTypes';
import { roleOfStep } from './historyPeople';
import { RequestDetailPage } from './RequestDetailPage';

/** An account without an employee record: the server sends his membership id and no name. */
const NAMELESS = 'a684fd2f-0000-4000-8000-000000000001';
const OWNER: StepSpec = { actor: 'ROLE', role_code: 'owner', sla_days: 2, on_timeout: 'ESCALATE' };
const MANAGER: StepSpec = { actor: 'DIRECT_MANAGER', sla_days: 2, on_timeout: 'ESCALATE' };

const db = createApprovalsDb();
const base = db.requests.find((request) => request.requester_membership_id === MOCK_COLLEAGUE)!;

function entry(n: number, event: HistoryEntry['event'], extra: Partial<HistoryEntry> = {}): HistoryEntry {
  return {
    id: `30000000-0000-4000-8000-00000000000${n}`,
    request_id: base.id,
    round: 1,
    step: 1,
    event,
    actor_membership_id: null,
    actor: null,
    on_behalf_of_membership_id: null,
    on_behalf_of: null,
    to_membership_id: null,
    to: null,
    to_role_code: null,
    reason: null,
    comment: null,
    occurred_at: `2026-12-0${n}T08:00:00Z`,
    ...extra,
  };
}

function detail(steps: StepSpec[], history: HistoryEntry[], request: Partial<RequestDetail['request']> = {}): RequestDetail {
  return {
    request: { ...base, status: 'RETURNED', current_step: null, assignee_membership_id: null, assignee: null, assignee_role_code: null, round: 1, ...request },
    steps,
    history,
    form_version: null,
    answers: null,
    form_fields: [],
    can_approve: false,
  };
}

async function openHistory(answer: RequestDetail, locale: 'ar' | 'en' = 'ar') {
  const client = createMockApiClient([
    http.get('*/v1/approvals/requests/:id', () => HttpResponse.json(answer)),
    ...createApprovalsHandlers(db),
  ]);
  renderScreen(<RequestDetailPage id={base.id} />, { client, locale });
  const history = await screen.findByRole('region', { name: locale === 'ar' ? 'السجل' : 'History' });
  // Newest first, as on the page.
  return within(history).getAllByRole('listitem').map((item) => item.textContent ?? '');
}

describe('people in the history whom the server has no name for (T-0189)', () => {
  it.each(['APPROVE', 'REJECT', 'RETURN'] as const)('%s: the role that held the step, never the id', async (event) => {
    const [row] = await openHistory(detail([OWNER], [entry(1, event, { actor_membership_id: NAMELESS })]));
    expect(row).toContain('بواسطة معتمِد (مالك الشركة)');
    expect(document.body.textContent).not.toMatch(/a684fd2f/i);
  });

  it('a person who has a name keeps it', async () => {
    const [row] = await openHistory(
      detail([OWNER], [entry(1, 'RETURN', { actor_membership_id: MOCK_COLLEAGUE, actor: mockPersonOf(MOCK_COLLEAGUE) })]),
      'en',
    );
    expect(row).toContain('by Khalid Ali · EMP-0002');
    expect(row).not.toContain('an approver');
  });

  it('requester, cancelling user, delegate and the person a step moved to, in English', async () => {
    const other = 'b684fd2f-0000-4000-8000-000000000002';
    const rows = await openHistory(
      detail(
        [MANAGER],
        [
          entry(1, 'SUBMIT', { actor_membership_id: NAMELESS, step: null }),
          entry(2, 'ESCALATE', { to_membership_id: other }),
          entry(3, 'RETURN', { actor_membership_id: NAMELESS.replace('a', 'c'), on_behalf_of_membership_id: other }),
          entry(4, 'CANCEL', { actor_membership_id: other }),
        ],
        { requester_membership_id: NAMELESS },
      ),
      'en',
    );
    expect(rows[0]).toContain('by a user without an employee record');
    expect(rows[1]).toContain('by an approver (on behalf of an approver)');
    expect(rows[2]).toContain('by The system · to an approver');
    expect(rows[3]).toContain('by the requester');
    expect(rows.join(' ')).not.toMatch(/684fd2f/i);
  });

  it.each([
    ['ar', 'ذُكِّر المعتمِد — بواسطة مستخدم ليس له سجل موظف'],
    ['en', 'Approver reminded — by a user without an employee record'],
  ] as const)('a reminder is a line with who pressed (%s)', async (locale, text) => {
    const [row] = await openHistory(detail([OWNER], [entry(1, 'REMIND', { actor_membership_id: NAMELESS })]), locale);
    expect(row).toContain(text);
  });

  it('names a role only when it is certain', () => {
    const decided = entry(3, 'REJECT', { actor_membership_id: NAMELESS });
    expect(roleOfStep(detail([OWNER], [decided]), decided)).toBe('owner');
    expect(roleOfStep(detail([MANAGER], [decided]), decided)).toBeNull();
    // Moved to another role, or to a person, before the decision.
    const toHr = entry(2, 'ESCALATE', { to_role_code: 'hr_admin' });
    expect(roleOfStep(detail([OWNER], [toHr, decided]), decided)).toBe('hr_admin');
    const toPerson = entry(2, 'ESCALATE', { to_membership_id: MOCK_COLLEAGUE });
    expect(roleOfStep(detail([OWNER], [toPerson, decided]), decided)).toBeNull();
    // Moved only afterwards, or in another step: that says nothing about this decision.
    expect(roleOfStep(detail([OWNER], [decided, entry(4, 'ESCALATE', { to_role_code: 'hr_admin' })]), decided)).toBe('owner');
    expect(roleOfStep(detail([OWNER], [{ ...toHr, step: 2 }, decided]), decided)).toBe('owner');
    // The steps of an earlier round are not in the answer.
    expect(roleOfStep(detail([OWNER], [decided], { round: 2 }), decided)).toBeNull();
    expect(roleOfStep(detail([OWNER], [decided]), { ...decided, step: null })).toBeNull();
  });
});

describe('a leave change whose leave was taken back while it waited (T-0290)', () => {
  const closed = (reason: string | null) => detail([MANAGER], [entry(1, 'SUBMIT'), entry(2, 'CANCEL', { reason })], { status: 'CANCELLED' });

  it('tells the approver why it is closed and that nothing is asked of him', async () => {
    await openHistory(closed('leave_taken_back'));
    expect(screen.getByText('أُغلق هذا الطلب لأن الإجازة نفسها أُلغيت وهو ينتظر. لا قرار مطلوب من أحد.')).toBeInTheDocument();
  });

  it('a request its requester cancelled says nothing of a leave, and no heading stands twice', async () => {
    await openHistory(closed(null));
    expect(screen.queryByText(/لأن الإجازة نفسها أُلغيت/)).toBeNull();
    expect(screen.getAllByRole('heading', { name: 'تفاصيل الطلب' })).toHaveLength(1);
  });
});
