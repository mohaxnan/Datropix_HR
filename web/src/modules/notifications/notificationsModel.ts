import { toLatinDigits } from '@/lib/digits';
import { APPROVALS_PATHS } from '@/modules/approvals/paths';
import { CUSTODY_PATHS } from '@/modules/custody/paths';
import { DISCIPLINE_PATHS } from '@/modules/discipline/paths';
import { EOS_PATHS } from '@/modules/eos/paths';
import { LETTERS_PATHS } from '@/modules/letters/paths';
import { LOANS_PATHS } from '@/modules/loans/paths';
import { ME_PATHS } from '@/modules/me/paths';
import { PAYROLL_PATHS } from '@/modules/payroll/paths';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { TIME_PATHS } from '@/modules/time/paths';
import type { AlertSettings, Notification } from './notificationsApi';
import { NOTIFICATIONS_PATHS, emailLogWithStatus } from './paths';

/** The kinds this build knows how to write. Anything else (a newer API) gets the generic sentence. */
export const KNOWN_KINDS = [
  'APPROVAL_WAITING',
  'REQUEST_APPROVED',
  'REQUEST_REJECTED',
  'LETTER_READY',
  'PAYSLIP_AVAILABLE',
  'CUSTODY_ASSIGNED',
  'VIOLATION_DECIDED',
  'BANK_ACCOUNT_CHANGED',
  'DOCUMENT_EXPIRING',
  'CONTRACT_ENDING',
  'PROBATION_ENDING',
  'CUSTODY_UNACKNOWLEDGED',
  'APPROVAL_PENDING_LONG',
  'VIOLATION_RECORDED',
  // To who may record violations of him, never to himself (T-0327).
  'VIOLATION_NOT_TOLD',
  'OBJECTION_SUBMITTED',
  'OBJECTION_DECIDED',
  'OBJECTION_UNANSWERED',
  // T-0148 tasks: fixed sentences with the task number only.
  'TASK_ASSIGNED',
  'TASK_DUE_SOON',
  'TASK_DUE_TODAY',
  'TASK_OVERDUE',
  'TASK_ESCALATED',
  'TASK_REMINDER',
  'TASK_MENTION',
  'TASK_DONE',
  'TASK_REASSIGNED',
  'TASK_CANCELLED',
  // T-0149 monthly attendance sheet: the employee's own month (the period only).
  'ATTENDANCE_OPEN_DAYS',
  'ATTENDANCE_CONFIRMED',
  'ATTENDANCE_DIFFERENCE_ADDED',
  // Shifts (T-0144) and the loan life cycle (T-0164): fixed sentences; LOAN_SHIFTED names the month.
  'SCHEDULE_PUBLISHED',
  'LOAN_DISBURSED',
  'LOAN_SHIFTED',
  'LOAN_CARRIED',
  'LOAN_COMPLETED',
  // T-0279 S4: what was left is forgiven; `decision` PART while a payroll run still deducts some of it.
  'LOAN_FORGIVEN',
  'LOAN_CHANGE_DECIDED',
  // T-0228: the employee is asked whether he agrees to a loan deduction; his answer goes to whoever requested the loan.
  'LOAN_CONSENT_ASKED',
  'LOAN_CONSENT_ANSWERED',
  // T-0221: HR took back an approved leave of his (its first day only; the reason stays on the leave).
  'LEAVE_CANCELLED',
  // T-0153: somebody else's change of his approved leave was approved (`state` = its kind).
  'LEAVE_CHANGED',
  // T-0153: an approved change was not applied (`state` = why): to HR, who asked for it and the employee.
  'LEAVE_CHANGE_NOT_APPLIED',
  // T-0207: HR took back an approved short absence of his (its day only; the reason stands on the request).
  'SHORT_ABSENCE_WITHDRAWN',
  // The same of an approved overtime request.
  'OVERTIME_REQUEST_WITHDRAWN',
  // T-0270: somebody else cancelled an approved trip of his (its first day only).
  'BUSINESS_TRIP_WITHDRAWN',
  // T-0297: the same for an approved ticket request of his (its year only).
  'FLIGHT_TICKET_WITHDRAWN',
  // T-0262 S3: a waiting request closed because the shift of its day was removed or replaced (to who asked and to the employee).
  'REQUEST_CLOSED_SHIFT_REMOVED',
  // T-0150: the payment of a salary, the month only; no amount, reference or note.
  'SALARY_PAID',
  'SALARY_RECEIPT_REMINDER',
  'SALARY_NOT_RECEIVED',
  'SALARY_SHEET_RECORDED',
  'SALARY_RECORD_UNDONE',
  'SALARY_CARRY_FAILED',
  // T-0206: somebody reminded the approver, or the time limit of his step is near.
  'APPROVAL_REMINDER',
  // T-0206: his step was given to somebody else or decided in his place; the reason stands on the request.
  'APPROVAL_STEP_TAKEN',
  // T-0154 custody: objections and requests to the custody officers, the expected return to the holder.
  'CUSTODY_DISPUTED',
  'CUSTODY_REQUEST_WAITING',
  'CUSTODY_RETURN_DUE',
  'CUSTODY_RETURN_OVERDUE',
  // T-0154 B3: a charge for an item, the objection to it, its answer; a request HR closed.
  'CUSTODY_CHARGED',
  'CUSTODY_CHARGE_OBJECTED',
  'CUSTODY_CHARGE_DECIDED',
  'CUSTODY_REQUEST_CLOSED',
  // T-0173 E10: to who manages the company's e-mail: notice mails are not getting out (`state` AUTH_FAILED / FAILING).
  'EMAIL_DELIVERY_FAILING',
  // T-0265: to the employee who checks in himself, about his own shift (`state` = which of the four reminders).
  'PUNCH_REMINDER',
  // T-0278: to whoever can confirm the attendance sheet of a legal entity: payroll waits for it.
  'ATTENDANCE_SHEET_REMINDER',
  // T-0290: to whoever can confirm the last days of a leaver; it names nobody.
  'SETTLEMENT_SHEET_WAITING',
  // T-0280 S7: a colleague tells of a salary change, the day only; `state` OWN = the reader's own pay.
  'SALARY_CHANGED',
] as const satisfies ReadonlyArray<Notification['kind']>;

/** The profile tab a notification opens (`?tab=` of `/people/employees/<id>`). */
export type ProfileTab = 'documents' | 'contract' | 'custody' | 'history';

function profile(employeeId: string, tab?: ProfileTab): string {
  const path = PEOPLE_PATHS.employee(employeeId);
  return tab ? `${path}?tab=${tab}` : path;
}

/**
 * The screen a notification opens (the server checks the permission again when the screen loads, so a
 * link never grants anything). `null` when there is nothing to open (unknown entity, or the employee it
 * needs is gone).
 *
 * WHO RECEIVES WHAT decides the screen (backend T-0130): LETTER_READY, PAYSLIP_AVAILABLE, CUSTODY_ASSIGNED
 * and VIOLATION_DECIDED go to the employee's OWN user → his own pages (`/me/…`, `…/mine`), never an HR
 * screen he has no permission for. BANK_ACCOUNT_CHANGED and the daily-scan alerts go to HR → the HR
 * screens. `managesCustody`: an HR reader of CUSTODY_UNACKNOWLEDGED opens the employee's custody tab.
 * `managesEmail` (`alerts.email.manage`): only then does EMAIL_DELIVERY_FAILING link (e-mail settings or mail log, both need it).
 * `readsLeave` (reads the leave of other people, not only his own): LEAVE_CHANGE_NOT_APPLIED opens everyone's change requests, not his own leave.
 */
export function notificationHref(
  n: Notification,
  { managesCustody = false, managesEmail = false, readsLeave = false }: { managesCustody?: boolean; managesEmail?: boolean; readsLeave?: boolean } = {},
): string | null {
  const employeeId = n.employee?.id ?? null;
  switch (n.entity_type) {
    case 'APPROVAL_REQUEST':
      return APPROVALS_PATHS.request(n.entity_id);
    case 'HR_LETTER':
      return LETTERS_PATHS.mine;
    case 'PAYSLIP':
      // To HR: an employee says that nothing arrived. Every other one is about his own payslip.
      if (n.kind === 'SALARY_NOT_RECEIVED') return n.params.run_id ? PAYROLL_PATHS.payments(n.params.run_id, 'denied') : PAYROLL_PATHS.runs;
      // To HR: an unpaid salary could not go with the next one and is due in its own month again (T-0150 slice 3).
      if (n.kind === 'SALARY_CARRY_FAILED') return n.params.run_id ? PAYROLL_PATHS.payments(n.params.run_id, 'due') : PAYROLL_PATHS.runs;
      // There is no payslip for him to open now: the sentence sends him to HR (T-0280).
      if (n.params.state === 'ASK_HR') return null;
      return ME_PATHS.payslips;
    case 'CUSTODY_ASSIGNMENT':
      if (n.kind === 'CUSTODY_DISPUTED') return employeeId ? profile(employeeId, 'custody') : null;
      // To who may take it back; one sent before T-0154 B3 also went to the direct manager, who has no custody screen.
      if (n.kind === 'CUSTODY_RETURN_OVERDUE') return managesCustody && employeeId ? profile(employeeId, 'custody') : null;
      if (managesCustody && employeeId && n.kind === 'CUSTODY_UNACKNOWLEDGED') return profile(employeeId, 'custody');
      return CUSTODY_PATHS.mine;
    case 'CUSTODY_REQUEST':
      // Closed by HR: the employee reads the reason on his own page.
      return n.kind === 'CUSTODY_REQUEST_CLOSED' ? CUSTODY_PATHS.mine : CUSTODY_PATHS.requests;
    case 'CUSTODY_DAMAGE_CASE':
      // One page for the employee and for who answers him.
      return CUSTODY_PATHS.damageCase(n.entity_id);
    case 'VIOLATION':
      // T-0142: the charge and the objection answer go to the employee (his own case page); a new or
      // unanswered objection to the deciders (the case, at its objection section).
      if (n.kind === 'VIOLATION_DECIDED') return ME_PATHS.violations;
      if (n.kind === 'VIOLATION_RECORDED' || n.kind === 'OBJECTION_DECIDED') return ME_PATHS.violation(n.entity_id);
      if (n.kind === 'OBJECTION_SUBMITTED' || n.kind === 'OBJECTION_UNANSWERED') return `${DISCIPLINE_PATHS.violation(n.entity_id)}#objection`;
      return DISCIPLINE_PATHS.violation(n.entity_id);
    case 'EMPLOYEE':
      // T-0265: to the employee himself: his own page with the punch card, never his HR profile.
      if (n.kind === 'PUNCH_REMINDER') return ME_PATHS.home;
      // To whom HR chose: the paper is in the history, and opens with his own rights. About his own pay there is no page of his.
      if (n.kind === 'SALARY_CHANGED') return n.params.state === 'OWN' ? null : profile(n.entity_id, 'history');
      return profile(n.entity_id);
    case 'IDENTITY_DOCUMENT':
      return employeeId ? profile(employeeId, 'documents') : null;
    case 'CONTRACT':
      return employeeId ? profile(employeeId, 'contract') : null;
    case 'TASK':
      // T-0148: the task page; it answers 404 to anyone who may not read the task.
      return `/tasks/${n.entity_id}`;
    case 'ATTENDANCE_SHEET':
      // To whoever confirms: the sheet of that legal entity and month (T-0278).
      if (n.kind === 'ATTENDANCE_SHEET_REMINDER') return TIME_PATHS.sheet(n.params.legal_entity_id ?? n.legal_entity?.id, n.params.period);
      // T-0149: his own month, never the sheet of the entity.
      return n.params.period ? `${TIME_PATHS.attendance}?month=${encodeURIComponent(n.params.period)}` : TIME_PATHS.attendance;
    case 'SETTLEMENT':
      // To who reviews the last days; he may not read the settlement itself.
      return n.kind === 'SETTLEMENT_SHEET_WAITING' ? EOS_PATHS.attendance(n.entity_id) : null;
    case 'SCHEDULE':
      return ME_PATHS.schedule;
    case 'LOAN':
      if (n.kind === 'LOAN_CONSENT_ASKED') return LOANS_PATHS.consent(n.entity_id);
      // To whoever requested the loan for him: the loan with his answer.
      if (n.kind === 'LOAN_CONSENT_ANSWERED') return LOANS_PATHS.loan(n.entity_id);
      // The other loan notices go to the borrower: his own loans.
      return LOANS_PATHS.mine;
    case 'LEAVE_REQUEST':
      // His own are in that list too. Not applied = closed, so the list opens on the closed ones.
      if (n.kind === 'LEAVE_CHANGE_NOT_APPLIED' && readsLeave) return '/leave/balances?tab=changes&status=CANCELLED';
      // T-0221: LEAVE_CANCELLED goes to the employee: his own leave, where the reason stands.
      return '/leave/mine';
    case 'EMAIL_SENDING':
      // T-0173 E10 (spec 17 §5.7). A reader who lost the right gets no link. AUTH_FAILED: the e-mail settings, where the
      // sentence tells him to fix the sign-in (orch 2026-12-27); any other state: the failed mails, with their reasons.
      if (!managesEmail) return null;
      return n.params.state === 'AUTH_FAILED' ? NOTIFICATIONS_PATHS.email : emailLogWithStatus('FAILED');
    default:
      return null;
  }
}

/** The values a sentence needs, already in display form (names, labels and dates resolved by the caller). */
export interface SentenceParts {
  name: string;
  type: string;
  doc: string;
  letter: string;
  period: string;
  date: string;
  /** T-0148: the task number `TSK-…`. */
  task: string;
}

const waitingSince = (n: Notification) => ({ key: 'since' as const, count: Math.max(0, n.params.pending_days ?? 0) });

const APPROVAL_KINDS: ReadonlyArray<string> = ['APPROVAL_WAITING', 'APPROVAL_REMINDER', 'APPROVAL_STEP_TAKEN', 'REQUEST_APPROVED', 'REQUEST_REJECTED', 'APPROVAL_PENDING_LONG'];

/** What became of a step that was taken over (`decision`). */
const STEP_TAKEN = ['HANDED_OVER', 'APPROVED', 'REJECTED', 'RETURNED'] as const;

/** The four punch reminders (`state` of PUNCH_REMINDER, T-0265). */
const PUNCH_REMINDERS = ['BEFORE_START', 'BEFORE_LATE', 'BEFORE_END', 'AFTER_END'] as const;

/** What was changed in his leave, and why an approved change was not applied (`state`, T-0153). */
const LEAVE_CHANGE_STATES = { LEAVE_CHANGED: ['EXTEND', 'EARLY_RETURN', 'CONFIRM_RETURN'], LEAVE_CHANGE_NOT_APPLIED: ['PAYROLL_LOCKED', 'LEAVE_CHANGED'] } as const;

/** What became of a charge for a custody item (`decision`). */
const CHARGE_DECIDED = ['ACCEPTED', 'REDUCED', 'REJECTED', 'WAIVED'] as const;

/** A payroll run's approval is about a month and a legal entity, never about a person (T-0191). */
export function isPayrollRun(n: Notification): boolean {
  return n.params.request_type_code === 'payroll_run' && APPROVAL_KINDS.includes(n.kind);
}

/**
 * Which i18n key names the payroll run, from what the notification carries. One written before T-0191 has
 * only an `employee`, who is the person who SENT the run: it is named as that, never as whose pay it is.
 */
export function payrollRunKey(n: Notification): string {
  const { period } = n.params;
  if (period) return n.legal_entity ? 'payrollRun.name.full' : 'payrollRun.name.month';
  if (n.legal_entity) return 'payrollRun.name.entity';
  return n.employee ? 'payrollRun.name.sender' : 'payrollRun.name.plain';
}

/**
 * Which i18n key (namespace `notifications`) writes a notification, and its counted phrase. Pure, so the
 * rules are unit-tested; `useNotificationText` fills in the words.
 */
export function sentenceKey(n: Notification): { key: string; counted?: { key: 'within' | 'since'; count: number } } {
  const p = n.params;
  if (n.kind === 'APPROVAL_REMINDER') {
    // A step without a time limit has no date to name.
    return { key: `${isPayrollRun(n) ? 'payrollRun' : 'kind'}.APPROVAL_REMINDER${p.due_date ? '_DUE' : ''}` };
  }
  if (n.kind === 'APPROVAL_STEP_TAKEN') {
    const what = STEP_TAKEN.find((known) => known === p.decision);
    // Who did it and who got it, as far as the notice says: a delegate reads no names, a user without a file has none.
    const who = `${n.actor ? '_BY' : ''}${what === 'HANDED_OVER' && n.given_to ? '_TO' : ''}`;
    return { key: `${isPayrollRun(n) ? 'payrollRun' : 'kind'}.APPROVAL_STEP_TAKEN${what ? `_${what}` : ''}${who}` };
  }
  if (isPayrollRun(n)) {
    const key = `payrollRun.${n.kind}`;
    return n.kind === 'APPROVAL_PENDING_LONG' ? { key, counted: waitingSince(n) } : { key };
  }
  switch (n.kind) {
    case 'REQUEST_APPROVED':
      // An action of the approval path tells people who may not reach the employee: it names nobody (T-0236).
      return { key: !n.employee && !isPayrollRun(n) ? 'kind.REQUEST_APPROVED_UNNAMED' : `${isPayrollRun(n) ? 'payrollRun' : 'kind'}.REQUEST_APPROVED` };
    case 'APPROVAL_WAITING':
    case 'REQUEST_REJECTED':
    case 'LETTER_READY':
    case 'PAYSLIP_AVAILABLE':
    case 'CUSTODY_ASSIGNED':
    case 'BANK_ACCOUNT_CHANGED':
    case 'VIOLATION_RECORDED': // Discipline (T-0142): fixed sentences, no names / amounts / text (spec 09 §9).
    case 'VIOLATION_NOT_TOLD':
    case 'OBJECTION_SUBMITTED':
    case 'OBJECTION_DECIDED':
    case 'OBJECTION_UNANSWERED':
    case 'TASK_ASSIGNED':
    case 'TASK_DUE_SOON':
    case 'TASK_DUE_TODAY':
    case 'TASK_OVERDUE':
    case 'TASK_ESCALATED':
    case 'TASK_REMINDER':
    case 'TASK_MENTION':
    case 'TASK_DONE':
    case 'TASK_REASSIGNED':
    case 'TASK_CANCELLED':
    case 'ATTENDANCE_OPEN_DAYS':
    case 'ATTENDANCE_CONFIRMED':
    case 'SCHEDULE_PUBLISHED':
    case 'LOAN_DISBURSED':
    case 'LOAN_SHIFTED':
    case 'LOAN_CARRIED':
    case 'LOAN_COMPLETED':
    case 'LOAN_CONSENT_ASKED':
    case 'LEAVE_CANCELLED':
    case 'SHORT_ABSENCE_WITHDRAWN':
    case 'OVERTIME_REQUEST_WITHDRAWN':
    case 'BUSINESS_TRIP_WITHDRAWN':
    case 'FLIGHT_TICKET_WITHDRAWN':
    case 'REQUEST_CLOSED_SHIFT_REMOVED':
    case 'SALARY_PAID':
    case 'SALARY_RECEIPT_REMINDER':
    case 'SALARY_NOT_RECEIVED':
    case 'SALARY_RECORD_UNDONE':
    case 'SALARY_CARRY_FAILED':
    case 'CUSTODY_DISPUTED':
    case 'CUSTODY_REQUEST_WAITING':
    case 'CUSTODY_RETURN_DUE':
    case 'CUSTODY_RETURN_OVERDUE':
    case 'CUSTODY_CHARGED':
    case 'CUSTODY_CHARGE_OBJECTED':
    case 'CUSTODY_REQUEST_CLOSED':
    case 'SETTLEMENT_SHEET_WAITING':
      return { key: `kind.${n.kind}` };
    case 'ATTENDANCE_DIFFERENCE_ADDED':
    case 'SALARY_SHEET_RECORDED':
      return { key: `kind.${n.kind}${p.state === 'ASK_HR' ? '_ASK_HR' : ''}` };
    case 'CUSTODY_CHARGE_DECIDED': {
      const what = CHARGE_DECIDED.find((known) => known === p.decision);
      return { key: `kind.CUSTODY_CHARGE_DECIDED${what ? `_${what}` : ''}` };
    }
    case 'LEAVE_CHANGED':
    case 'LEAVE_CHANGE_NOT_APPLIED': {
      const what = LEAVE_CHANGE_STATES[n.kind].find((known) => known === p.state);
      return { key: `kind.${n.kind}${what ? `_${what}` : ''}` };
    }
    case 'LOAN_FORGIVEN':
      return { key: p.decision === 'PART' ? 'kind.LOAN_FORGIVEN_PART' : 'kind.LOAN_FORGIVEN' };
    case 'LOAN_CHANGE_DECIDED':
      // Approved but not carried out, also when HR closed an early payment nobody paid: the reason stands on the loan.
      return { key: p.decision === 'NOT_APPLIED' ? 'kind.LOAN_CHANGE_DECIDED_NOT_APPLIED' : 'kind.LOAN_CHANGE_DECIDED' };
    case 'SALARY_CHANGED':
      return { key: `kind.SALARY_CHANGED${p.state === 'OWN' ? '_OWN' : ''}` };
    case 'PUNCH_REMINDER': {
      const which = PUNCH_REMINDERS.find((known) => known === p.state);
      return { key: `kind.PUNCH_REMINDER${which ? `_${which}` : ''}` };
    }
    case 'EMAIL_DELIVERY_FAILING':
      // The server refused the sign-in: the sentence sends him to the e-mail settings. Any other state: the general one.
      return { key: p.state === 'AUTH_FAILED' ? 'kind.EMAIL_DELIVERY_FAILING_AUTH' : 'kind.EMAIL_DELIVERY_FAILING' };
    case 'LOAN_CONSENT_ANSWERED':
      return { key: p.decision === 'AGREED' || p.decision === 'REFUSED' ? `kind.LOAN_CONSENT_ANSWERED_${p.decision}` : 'kind.LOAN_CONSENT_ANSWERED' };
    case 'VIOLATION_DECIDED':
      return p.decision === 'APPROVED' || p.decision === 'REJECTED'
        ? { key: `kind.VIOLATION_DECIDED_${p.decision}` }
        : { key: 'kind.VIOLATION_DECIDED' };
    case 'DOCUMENT_EXPIRING':
    case 'CONTRACT_ENDING':
    case 'PROBATION_ENDING': {
      const days = p.threshold_days;
      if (days === null || days <= 0) return { key: `kind.${n.kind}_TODAY` };
      return { key: `kind.${n.kind}`, counted: { key: 'within', count: days } };
    }
    case 'CUSTODY_UNACKNOWLEDGED':
    case 'APPROVAL_PENDING_LONG':
      return { key: `kind.${n.kind}`, counted: waitingSince(n) };
    case 'ATTENDANCE_SHEET_REMINDER':
      // The legal entity is read live: without it the month alone is named.
      return { key: n.legal_entity ? 'kind.ATTENDANCE_SHEET_REMINDER_OF' : 'kind.ATTENDANCE_SHEET_REMINDER' };
    default:
      return { key: 'kind.UNKNOWN' };
  }
}

// --- alert settings form ---------------------------------------------------------------------------

export const LEAD_DAYS_MIN = 1;
export const LEAD_DAYS_MAX = 365;
export const LEAD_DAYS_MAX_COUNT = 5;
export const WAIT_DAYS_MIN = 1;
export const WAIT_DAYS_MAX = 90;

/** Daily-scan alert kinds a company may switch off (`disabled_kinds`), in screen order. */
export const SWITCHABLE_KINDS = [
  'DOCUMENT_EXPIRING',
  'CONTRACT_ENDING',
  'PROBATION_ENDING',
  'CUSTODY_UNACKNOWLEDGED',
  'APPROVAL_PENDING_LONG',
] as const satisfies ReadonlyArray<Notification['kind']>;
export type SwitchableKind = (typeof SWITCHABLE_KINDS)[number];

/** Always on: the server answers 422 NOT_SWITCHABLE (payroll fraud protection). Shown as a fixed switch. */
export const ALWAYS_ON_KIND = 'BANK_ACCOUNT_CHANGED' satisfies Notification['kind'];

/** The form keeps what was typed (text); `parseSettings` turns it into the request body or field errors. */
export interface SettingsDraft {
  leadDays: string[];
  custodyAckDays: string;
  approvalPendingDays: string;
  /** Kinds switched OFF. */
  disabledKinds: SwitchableKind[];
}

function isSwitchable(kind: string): kind is SwitchableKind {
  return (SWITCHABLE_KINDS as readonly string[]).includes(kind);
}

export type SettingsFieldError =
  | { code: 'required' }
  | { code: 'range'; min: number; max: number }
  | { code: 'duplicate' }
  | { code: 'count' };

export interface SettingsErrors {
  leadDays: Array<SettingsFieldError | null>;
  leadDaysList: SettingsFieldError | null;
  custodyAckDays: SettingsFieldError | null;
  approvalPendingDays: SettingsFieldError | null;
}

export function draftFrom(settings: AlertSettings): SettingsDraft {
  return {
    leadDays: settings.lead_days.map(String),
    custodyAckDays: String(settings.custody_ack_days),
    approvalPendingDays: String(settings.approval_pending_days),
    // Omitted = none off. A kind this build does not know is dropped (the server keeps the list it sent).
    disabledKinds: (settings.disabled_kinds ?? []).filter(isSwitchable),
  };
}

function wholeNumber(text: string, min: number, max: number): { value: number } | { error: SettingsFieldError } {
  const trimmed = toLatinDigits(text).trim();
  if (trimmed === '') return { error: { code: 'required' } };
  if (!/^\d+$/.test(trimmed)) return { error: { code: 'range', min, max } };
  const value = Number(trimmed);
  return value < min || value > max ? { error: { code: 'range', min, max } } : { value };
}

/** Validates like the server (1–5 distinct lead days 1–365; waits 1–90). Lead days are sent largest first. */
export function parseSettings(draft: SettingsDraft): { ok: true; body: AlertSettings } | { ok: false; errors: SettingsErrors } {
  const errors: SettingsErrors = {
    leadDays: draft.leadDays.map(() => null),
    leadDaysList: null,
    custodyAckDays: null,
    approvalPendingDays: null,
  };
  const lead: number[] = [];
  const seen = new Set<number>();
  draft.leadDays.forEach((text, index) => {
    const parsed = wholeNumber(text, LEAD_DAYS_MIN, LEAD_DAYS_MAX);
    if ('error' in parsed) {
      errors.leadDays[index] = parsed.error;
      return;
    }
    if (seen.has(parsed.value)) {
      errors.leadDays[index] = { code: 'duplicate' };
      return;
    }
    seen.add(parsed.value);
    lead.push(parsed.value);
  });
  if (draft.leadDays.length < 1 || draft.leadDays.length > LEAD_DAYS_MAX_COUNT) errors.leadDaysList = { code: 'count' };
  const custody = wholeNumber(draft.custodyAckDays, WAIT_DAYS_MIN, WAIT_DAYS_MAX);
  if ('error' in custody) errors.custodyAckDays = custody.error;
  const pending = wholeNumber(draft.approvalPendingDays, WAIT_DAYS_MIN, WAIT_DAYS_MAX);
  if ('error' in pending) errors.approvalPendingDays = pending.error;

  const failed =
    errors.leadDays.some(Boolean) || errors.leadDaysList || errors.custodyAckDays || errors.approvalPendingDays;
  if (failed || 'error' in custody || 'error' in pending) return { ok: false, errors };
  return {
    ok: true,
    body: {
      lead_days: [...lead].sort((a, b) => b - a),
      custody_ack_days: custody.value,
      approval_pending_days: pending.value,
      // Always sent (also when empty) so switching the last one back on is saved; screen order, no repeats.
      disabled_kinds: SWITCHABLE_KINDS.filter((kind) => draft.disabledKinds.includes(kind)),
    },
  };
}

/** Server 422 field codes (`lead_days`, `lead_days[2]`, `custody_ack_days`, …) → the form's errors. */
export function serverErrors(
  details: ReadonlyArray<{ field: string; code: string }>,
  draft: SettingsDraft,
): SettingsErrors | null {
  const errors: SettingsErrors = {
    leadDays: draft.leadDays.map(() => null),
    leadDaysList: null,
    custodyAckDays: null,
    approvalPendingDays: null,
  };
  let any = false;
  for (const { field, code } of details) {
    const error: SettingsFieldError =
      code === 'DUPLICATE'
        ? { code: 'duplicate' }
        : field.startsWith('lead_days')
          ? { code: 'range', min: LEAD_DAYS_MIN, max: LEAD_DAYS_MAX }
          : { code: 'range', min: WAIT_DAYS_MIN, max: WAIT_DAYS_MAX };
    const item = /^lead_days\[(\d+)\]$/.exec(field);
    if (item && Number(item[1]) < errors.leadDays.length) errors.leadDays[Number(item[1])] = error;
    else if (field.startsWith('lead_days')) errors.leadDaysList = code === 'DUPLICATE' ? error : { code: 'count' };
    else if (field === 'custody_ack_days') errors.custodyAckDays = error;
    else if (field === 'approval_pending_days') errors.approvalPendingDays = error;
    else continue;
    any = true;
  }
  return any ? errors : null;
}
