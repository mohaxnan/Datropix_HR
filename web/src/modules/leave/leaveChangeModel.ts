import { addDays, isCivilDate } from '@datropix/date-utils';
import { CANCEL_REASON_MAX, CANCEL_REASON_MIN, settledRefusal } from './leaveModel';
import type { LeaveChange, LeaveChangeInput, LeaveChangeKind } from './leaveTypes';

/** Changing an approved leave (T-0153): what the form asks, what it sends, and the server's refusals in words. */

export const REASON_LIMITS = { min: CANCEL_REASON_MIN, max: CANCEL_REASON_MAX };

/** The reading order of the actions of one leave; the server says which of them are open. */
export const CHANGE_KINDS: readonly LeaveChangeKind[] = ['CONFIRM_RETURN', 'EXTEND', 'EARLY_RETURN', 'CANCEL'];

export interface LeaveDates {
  start_date: string;
  end_date: string;
}

/** The days the date field of a kind takes; null = the kind has no date, `max` null = the server alone knows the end. */
export function dateBounds(kind: LeaveChangeKind, leave: LeaveDates, today: string): { min: string; max: string | null } | null {
  switch (kind) {
    case 'CANCEL':
      return null;
    case 'EARLY_RETURN':
      return { min: addDays(leave.start_date, 1), max: leave.end_date };
    case 'EXTEND':
      return { min: addDays(leave.end_date, 1), max: null };
    case 'CONFIRM_RETURN':
      return { min: addDays(leave.end_date, 1), max: today };
  }
}

/** i18n key of what is wrong with the date, or null. */
export function dateError(kind: LeaveChangeKind, date: string, leave: LeaveDates, today: string): string | null {
  const bounds = dateBounds(kind, leave, today);
  if (!bounds) return null;
  if (!date) return 'leave:form.required';
  if (!isCivilDate(date)) return 'leave:form.dateInvalid';
  if (kind === 'CONFIRM_RETURN' && date > today) return 'leave:change.refused.IN_FUTURE';
  return date < bounds.min || (bounds.max !== null && date > bounds.max) ? `leave:change.range.${kind}` : null;
}

/** A cancellation always needs its reason; every other change only when it is sent for somebody else. */
export const reasonRequired = (kind: LeaveChangeKind, own: boolean) => kind === 'CANCEL' || !own;

export function reasonError(reason: string, required: boolean): string | null {
  const length = [...reason.trim()].length;
  if (length === 0) return required ? 'leave:form.required' : null;
  return length < REASON_LIMITS.min || length > REASON_LIMITS.max ? 'leave:takeBack.refused.LENGTH' : null;
}

/** Only the date of the kind is sent: another one is refused (NOT_EXPECTED). */
export function toChangeInput(kind: LeaveChangeKind, date: string, reason: string): LeaveChangeInput {
  const said = reason.trim();
  return {
    kind,
    ...(kind === 'EXTEND' ? { end_date: date } : kind === 'CANCEL' ? {} : { return_date: date }),
    ...(said ? { reason: said } : {}),
  };
}

const WHOLE = {
  'status.NOT_APPROVED': 'NOT_APPROVED',
  'kind.CHANGE_OPEN': 'CHANGE_OPEN',
  'kind.NOT_OPEN': 'NOT_OPEN',
  'pay_run.PAYROLL_LOCKED': 'PAYROLL_LOCKED',
} as const;
/** Refusals of a date that a leave request knows too. */
const SHARED: readonly string[] = [
  'SPAN_TOO_LONG',
  'NO_LEAVE_DAYS',
  'ABOVE_MAX_DAYS',
  'ABOVE_YEARLY_LIMIT',
  'INSUFFICIENT_BALANCE',
  'AFTER_EMPLOYMENT_END',
  'MANDATORY_AFTER_BIRTH',
  'OVERLAPS',
];

export interface ChangeRefusal {
  /** About the leave as it stands now: what the page behind shows may be old. */
  whole: string | null;
  date: string | null;
  reason: string | null;
}

/** `own`: the reader's own leave. The server's refusal as i18n keys; all null = nothing this form can say (the general failure is shown). */
export function changeRefusal(kind: LeaveChangeKind, details: ReadonlyArray<{ field: string; code: string }>, own: boolean): ChangeRefusal {
  const refusal: ChangeRefusal = { whole: settledRefusal(details, own), date: null, reason: null };
  for (const { field, code } of details) {
    const whole = WHOLE[`${field}.${code}` as keyof typeof WHOLE];
    if (whole) refusal.whole ??= `leave:change.refused.${whole}`;
    else if (field === 'reason') refusal.reason ??= code === 'REQUIRED' ? 'leave:form.required' : 'leave:takeBack.refused.LENGTH';
    else if (field === 'end_date' || field === 'return_date') {
      refusal.date ??=
        code === 'REQUIRED'
          ? 'leave:form.required'
          : code === 'OUT_OF_RANGE'
            ? `leave:change.range.${kind}`
            : code === 'IN_FUTURE' || code === 'PAPER_REQUIRED'
              ? `leave:change.refused.${code}`
              : SHARED.includes(code)
                ? `leave:error.${code}`
                : 'leave:form.invalid';
    }
  }
  // A cancellation has no date field to stand under.
  if (kind === 'CANCEL' && refusal.date) return { ...refusal, whole: refusal.whole ?? refusal.date, date: null };
  return refusal;
}

/** The change an approvals request is about, in the changes of its leave. */
export const changeOfRequest = (items: readonly LeaveChange[], approvalRequestId: string) =>
  items.find((change) => change.approval_request_id === approvalRequestId) ?? null;

/** The approvals request type of a change (backend `leave_change`). */
export const LEAVE_CHANGE_TYPE_CODE = 'leave_change';
export const isLeaveChangeApproval = (request: { request_type_code: string }) => request.request_type_code === LEAVE_CHANGE_TYPE_CODE;

/** The leave behind a change, from the facts of its approvals request (its `entity_ref` is the change). */
export function leaveIdOf(facts: unknown): string | null {
  const id = facts && typeof facts === 'object' ? (facts as Record<string, unknown>).leave_request_id : null;
  return typeof id === 'string' && id ? id : null;
}

/** The fact `pay_may_differ`: a changed day was in a locked pay run when the change was sent. Absent = not known, and nothing is said. */
export function payMayDifferOf(facts: unknown): boolean {
  return typeof facts === 'object' && facts !== null && (facts as Record<string, unknown>).pay_may_differ === true;
}
