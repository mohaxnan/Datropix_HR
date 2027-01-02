import type { ApiFailure, CallOutcome } from '@/lib/apiResult';
import type { Member } from './approvalsTypes';

/** The approver is away (T-0206, slice 3): the rules the two dialogs share, as the server checks them. */
export const REASON_MIN = 10;
export const REASON_MAX = 500;

/** Counted like the server: trimmed, in characters (not UTF-16 units). */
export function reasonError(reason: string): string | null {
  const length = [...reason.trim()].length;
  if (length === 0) return 'approvals:form.required';
  return length < REASON_MIN || length > REASON_MAX ? 'approvals:away.refused.LENGTH' : null;
}

/** `you`: about the one who acts; `them`: about the person the step would go to. */
const ABOUT_A_PERSON = ['OWN_REQUEST', 'DECIDES_TWICE', 'LATER_STEP', 'PREPARED_THE_RUN', 'PREPARED_THE_SETTLEMENT', 'CHANGED_THE_AMOUNT'] as const;
const ABOUT_THE_GIVER = ['DECIDES_TWICE', 'LATER_STEP', 'PREPARED_THE_RUN', 'PREPARED_THE_SETTLEMENT', 'CHANGED_THE_AMOUNT'] as const;
const ABOUT_THE_CHOICE = ['YOURSELF', 'SAME_PERSON', 'NOT_FOUND', 'CANNOT_DECIDE'] as const;
const TICKET_WAITS = ['NO_TICKET_POLICY', 'TICKET_BY_CONTRACT_OPEN', 'TOO_MANY_FAMILY_MEMBERS', 'NO_TICKET_COST'] as const;
const LEAVE_CHANGE_STOPS = ['LEAVE_CHANGED', 'LEAVE_OVERLAPS', 'PAYROLL_LOCKED'] as const;
/** An extension that its leave type no longer allows at the last approval (T-0153). */
export const LEAVE_LIMITS: readonly string[] = ['ABOVE_MAX_DAYS', 'ABOVE_YEARLY_LIMIT', 'AFTER_EMPLOYMENT_END', 'PAPER_REQUIRED', 'NO_LEAVE_DAYS', 'SPAN_TOO_LONG', 'MANDATORY_AFTER_BIRTH'];
const ABOUT_THE_STEP = ['SEVERAL_APPROVERS', 'WAITS_FOR_YOU'] as const;

export interface Refusal {
  /** The sentence that says why, and what to do instead. */
  key: string;
  /** Where it stands: under the reason, under the chosen person, or above the form. */
  at: 'reason' | 'person' | 'form';
  /** The employee's consent to a loan deduction is missing: the way to the signed paper helps (T-0228). */
  consent?: true;
  /** The amount he saw is no longer the amount: it is read again, and he decides again. */
  amount?: true;
  /** The request on the screen is no longer the present one: reading it again helps. */
  stale?: boolean;
}

/** Why the server refused; null = any other failure. `who`: whom a refusal about a person means. */
export function refusalOf(failure: ApiFailure, who: 'you' | 'them'): Refusal | null {
  for (const { field, code } of failure.details) {
    if (field === 'consent' && code === 'CONSENT_REQUIRED') return { key: 'approvals:decide.consentRequired', at: 'form', consent: true };
    // A paper does not help against his own no.
    if (field === 'consent' && code === 'CONSENT_REFUSED') return { key: 'approvals:decide.consentRefused', at: 'form' };
    // T-0254 S4 (q736-1): the last approval of a leave whose days the balance no longer covers (the balance changed, or
    // a holiday edit counted the request again since it was sent).
    if (field === 'request_id' && code === 'INSUFFICIENT_BALANCE') return { key: 'approvals:decide.insufficientBalance', at: 'form' };
    // T-0153: the leave behind a change is no longer as it was when the change was sent.
    if (field === 'request_id' && LEAVE_CHANGE_STOPS.some((known) => known === code)) return { key: `approvals:decide.leaveChange.${code}`, at: 'form' };
    // A final settlement holds the days of the leave already: of a change, or of a new leave.
    if ((field === 'request_id' || field === 'settlement') && code === 'SETTLED') return { key: 'approvals:decide.settled', at: 'form' };
    if (field === 'request_id' && LEAVE_LIMITS.includes(code)) return { key: 'approvals:decide.leaveChange.LEAVE_LIMIT', at: 'form' };
    if (field === 'request_id' && ['STATEMENT_WINDOW_OPEN', 'EMPLOYEE_NOT_TOLD', 'DECISION_TOO_LATE', 'REPORTED_OVER_30_DAYS_AGO', 'REPORT_RULE_INACTIVE', 'REPORT_EMPLOYEE_INACTIVE'].includes(code)) return { key: `approvals:cannotApprove.why.${code}`, at: 'form' };
    // A month from before is still owed to the leaver (T-0280 S7): the settlement is not confirmed.
    if (field.startsWith('owed_months.')) return { key: `approvals:cannotApprove.why.${code === 'EARLIER_MONTH_NOT_PAID' ? code : 'EARLIER_MONTH_UNDECIDED'}`, at: 'form' };
    // T-0270: the trip or the tickets pay another amount by now than the one on the screen.
    if (field === 'seen_amount') return { key: 'approvals:decide.amountChanged', at: 'form', amount: true };
    // T-0297: what the tickets wait for.
    if (field === 'ticket' && TICKET_WAITS.some((known) => known === code)) return { key: `approvals:decide.ticket.${code}`, at: 'form' };
    if (field === 'reason') return { key: 'approvals:away.refused.LENGTH', at: 'reason' };
    if (field === 'to_membership_id' && ABOUT_THE_CHOICE.some((known) => known === code)) return { key: `approvals:away.refused.${code}`, at: 'person' };
    if (field === 'member' && ABOUT_A_PERSON.some((known) => known === code)) {
      // 403 is always about the one who acts, whomever he chose.
      const about = failure.kind === 'denied' ? 'you' : who;
      return { key: `approvals:away.refused.${about}.${code}`, at: about === 'them' ? 'person' : 'form' };
    }
    // Giving a step away counts like deciding it: here the one who gives it is meant, not the one who would get it.
    if (field === 'caller' && ABOUT_THE_GIVER.some((known) => known === code)) return { key: `approvals:away.refused.caller.${code}`, at: 'form' };
    if (field === 'member' && code === 'NOT_ALLOWED') return { key: 'approvals:away.refused.NOT_ALLOWED', at: 'form' };
    if (field === 'assignee' && ABOUT_THE_STEP.some((known) => known === code)) return { key: `approvals:away.refused.${code}`, at: 'form' };
  }
  if (failure.details.length === 0 && failure.code === 'CONFLICT') return { key: 'approvals:away.refused.CHANGED', at: 'form', stale: true };
  return failure.code === 'NOT_FOUND' ? { key: 'approvals:remind.gone', at: 'form' } : null;
}

interface MemberPage {
  items: Member[];
  page: { has_more: boolean; next_cursor?: string | null };
}

/** Every user of the company: in a large one the right person may stand on a later page. */
export async function allMembers(read: (cursor?: string) => Promise<CallOutcome<MemberPage>>): Promise<CallOutcome<Member[]>> {
  const members: Member[] = [];
  let cursor: string | undefined;
  do {
    const outcome = await read(cursor);
    if (!outcome.ok) return outcome;
    members.push(...outcome.data.items);
    cursor = outcome.data.page.has_more ? (outcome.data.page.next_cursor ?? undefined) : undefined;
  } while (cursor);
  return { ok: true, data: members };
}
