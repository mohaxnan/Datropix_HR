import { daysBetween, isCivilDate } from '@datropix/date-utils';
import type { Schemas } from '@datropix/api-client';
import type { ApiFailure } from '@/lib/apiResult';
import type { Settlement } from '../eosTypes';

// An exit case (T-0290 W6): why and when an employee leaves. The rules are the server's (`eos/src/exit_rules.rs`); what is
// checked here only says it before sending.

export type ExitCase = Schemas['ExitCase'];
export type ExitCaseInput = Schemas['ExitCaseInput'];
export type ExitCasePatch = Schemas['ExitCasePatch'];
export type ExitCancelReason = Schemas['ExitCancelReason'];
export type ExitCloseReason = Schemas['ExitCloseReason'];
export type ExitCaseStatus = Schemas['ExitCaseStatus'];
export type ExitReason = Schemas['ExitLegalReason'];
export type ExitInitiator = Schemas['ExitInitiatedBy'];
export type ExitNoticeSide = Schemas['ExitNoticeSide'];
export type Art87Case = Schemas['ExitArt87Case'];
export type AccessEnds = Schemas['ExitAccessEnds'];

export const INITIATORS = ['EMPLOYEE', 'EMPLOYER', 'BOTH', 'NONE'] as const satisfies readonly ExitInitiator[];

/** Who may end it for the reason, and who owes the notice then. */
export const REASONS: Record<ExitReason, { by: readonly ExitInitiator[]; notice: ExitNoticeSide | null }> = {
  RESIGNATION: { by: ['EMPLOYEE'], notice: 'EMPLOYEE' },
  RESIGNATION_FULL_AWARD: { by: ['EMPLOYEE'], notice: 'EMPLOYEE' },
  EMPLOYEE_LEAVES_ART_81: { by: ['EMPLOYEE'], notice: null },
  EMPLOYER_WITH_NOTICE: { by: ['EMPLOYER'], notice: 'EMPLOYER' },
  EMPLOYER_NO_VALID_REASON: { by: ['EMPLOYER'], notice: 'EMPLOYER' },
  DISMISSAL_ART_80: { by: ['EMPLOYER'], notice: null },
  PROBATION: { by: ['EMPLOYEE', 'EMPLOYER'], notice: null },
  CLOSURE: { by: ['EMPLOYER'], notice: null },
  MUTUAL_AGREEMENT: { by: ['BOTH'], notice: 'AGREED' },
  FIXED_TERM_END: { by: ['NONE'], notice: null },
  RETIREMENT: { by: ['NONE'], notice: null },
  FORCE_MAJEURE: { by: ['NONE'], notice: null },
  DEATH_OR_INCAPACITY: { by: ['NONE'], notice: null },
};
export const reasonsOf = (who: ExitInitiator): ExitReason[] => (Object.keys(REASONS) as ExitReason[]).filter((reason) => REASONS[reason].by.includes(who));

const LAW_NOTICE: Record<ExitNoticeSide, number> = { EMPLOYEE: 30, EMPLOYER: 60, AGREED: 0 };
/** The law's notice under a contract without an end date (Article 75); null where the reason has none. */
export const lawNotice = (reason: ExitReason): number | null => {
  const side = REASONS[reason].notice;
  return side ? LAW_NOTICE[side] : null;
};

export const ART87_CASES = ['MARRIAGE', 'BIRTH', 'FORCE_MAJEURE'] as const satisfies readonly Art87Case[];
export const ACCESS_ENDS = ['END_OF_LAST_DAY', 'ON_CONFIRM'] as const satisfies readonly AccessEnds[];
export const INTERNAL_REASON_MAX = 200;
export const DEFERRAL_MIN = 10;
export const DEFERRAL_MAX = 500;
const DEFERRAL_DAYS = 60;
const NOTICE_MAX = 365;

/** What the form holds; empty text = not said. */
export interface ExitValues {
  employee_id: string;
  initiated_by: '' | ExitInitiator;
  legal_reason: '' | ExitReason;
  resignation_submitted_on: string;
  notice_date: string;
  last_working_day: string;
  notice_days: string;
  deferred_until: string;
  deferral_reason: string;
  objection_heard_on: string;
  consent_on: string;
  art87_case: '' | Art87Case;
  art87_date: string;
  rehire_eligible: '' | 'yes' | 'no';
  takeover_employee_id: string;
  access_ends: AccessEnds;
  internal_reason: string;
}
export const EMPTY_EXIT: ExitValues = {
  employee_id: '',
  initiated_by: '',
  legal_reason: '',
  resignation_submitted_on: '',
  notice_date: '',
  last_working_day: '',
  notice_days: '',
  deferred_until: '',
  deferral_reason: '',
  objection_heard_on: '',
  consent_on: '',
  art87_case: '',
  art87_date: '',
  rehire_eligible: '',
  takeover_employee_id: '',
  access_ends: 'END_OF_LAST_DAY',
  internal_reason: '',
};
/** A change of the form. A resignation usually counts as the notice from the day it was handed in; the day stays open to change. */
export function changed(now: ExitValues, next: Partial<ExitValues>): ExitValues {
  const after = { ...now, ...next };
  if (next.resignation_submitted_on !== undefined && (now.notice_date === '' || now.notice_date === now.resignation_submitted_on)) after.notice_date = next.resignation_submitted_on;
  return after;
}

/** The form as the case stands. */
export function valuesOf(c: ExitCase): ExitValues {
  return {
    employee_id: c.employee_id,
    initiated_by: c.initiated_by,
    legal_reason: c.legal_reason,
    resignation_submitted_on: c.resignation_submitted_on ?? '',
    notice_date: c.notice_date,
    last_working_day: c.last_working_day,
    notice_days: c.notice_days === null ? '' : String(c.notice_days),
    deferred_until: c.deferred_until ?? '',
    deferral_reason: c.deferral_reason ?? '',
    objection_heard_on: c.objection_heard_on ?? '',
    consent_on: c.consent_on ?? '',
    art87_case: c.art87_case ?? '',
    art87_date: c.art87_date ?? '',
    rehire_eligible: c.rehire_eligible === null ? '' : c.rehire_eligible ? 'yes' : 'no',
    takeover_employee_id: c.takeover_employee_id ?? '',
    access_ends: c.access_ends,
    internal_reason: c.internal_reason ?? '',
  };
}

export type ExitErrors = Partial<Record<keyof ExitValues, string>>;

/** The fields of the first step; every other one is on the second. */
export const TYPE_FIELDS: ReadonlyArray<keyof ExitValues> = ['employee_id', 'initiated_by', 'legal_reason'];

/** Which fields the reason takes. Values typed for another reason stay in the form and are not sent. */
export function fieldsOf(reason: ExitReason) {
  const resignation = reason === 'RESIGNATION' || reason === 'RESIGNATION_FULL_AWARD';
  return {
    resignation,
    objection: reason === 'DISMISSAL_ART_80',
    consent: reason === 'MUTUAL_AGREEMENT' || resignation,
    art87: reason === 'RESIGNATION_FULL_AWARD',
    notice: REASONS[reason].notice !== null,
  };
}

/** Characters as the server counts them. */
export const length = (text: string) => [...text.trim()].length;

export function typeErrors(values: ExitValues): ExitErrors {
  const errors: ExitErrors = {};
  for (const field of TYPE_FIELDS) if (!values[field]) errors[field] = 'form.required';
  return errors;
}

/** `hired`: the day he started, when it is known. */
export function detailErrors(values: ExitValues, today: string, hired: string | null): ExitErrors {
  const errors: ExitErrors = {};
  const reason = values.legal_reason;
  if (!reason) return errors;
  const takes = fieldsOf(reason);
  const date = (field: keyof ExitValues, { required = false, past = false } = {}) => {
    const value = values[field];
    if (!value) {
      if (required) errors[field] = 'form.required';
    } else if (!isCivilDate(value)) errors[field] = 'form.date';
    else if (past && value > today) errors[field] = 'exit.error.FUTURE_DATE';
  };
  date('notice_date', { required: true });
  date('last_working_day', { required: true });
  if (!errors.last_working_day) {
    if (!errors.notice_date && values.last_working_day < values.notice_date) errors.last_working_day = 'exit.error.BEFORE_NOTICE_DATE';
    else if (hired && values.last_working_day < hired) errors.last_working_day = 'calc.error.beforeHire';
  }
  if (takes.resignation) {
    date('resignation_submitted_on', { required: true, past: true });
    date('deferred_until');
    const words = length(values.deferral_reason);
    if (values.deferred_until || words > 0) {
      if (!values.deferred_until) errors.deferred_until = 'form.required';
      else if (!errors.deferred_until && !errors.resignation_submitted_on) {
        const days = daysBetween(values.resignation_submitted_on, values.deferred_until);
        if (days <= 0) errors.deferred_until = 'exit.error.BEFORE_SUBMISSION';
        else if (days > DEFERRAL_DAYS) errors.deferred_until = 'exit.error.DEFERRAL_TOO_LONG';
      }
      if (words === 0) errors.deferral_reason = 'form.required';
      else if (words < DEFERRAL_MIN) errors.deferral_reason = 'exit.error.TOO_SHORT';
      else if (words > DEFERRAL_MAX) errors.deferral_reason = 'form.tooLong';
    }
  }
  if (takes.objection) date('objection_heard_on', { past: true });
  if (takes.consent) date('consent_on', { past: true });
  if (takes.art87) {
    date('art87_date', { past: true });
    if (values.art87_case && !values.art87_date) errors.art87_date = 'form.required';
    if (!values.art87_case && values.art87_date) errors.art87_case = 'form.required';
  }
  if (takes.notice && values.notice_days.trim()) {
    const text = values.notice_days.trim();
    const days = Number(text);
    if (!/^\d+$/.test(text) || days > NOTICE_MAX) errors.notice_days = 'exit.error.OUT_OF_RANGE';
    else if (days < (lawNotice(reason) ?? 0)) errors.notice_days = 'exit.error.SHORTER_THAN_LAW';
  }
  if (length(values.internal_reason) > INTERNAL_REASON_MAX) errors.internal_reason = 'form.tooLong';
  return errors;
}

/** What is sent: only what the reason takes. */
export function toInput(values: ExitValues): ExitCaseInput | null {
  const { legal_reason: reason, initiated_by: who } = values;
  if (!reason || !who) return null;
  const takes = fieldsOf(reason);
  const kept = (take: boolean, text: string) => (take && text.trim() ? text.trim() : null);
  return {
    employee_id: values.employee_id,
    initiated_by: who,
    legal_reason: reason,
    notice_date: values.notice_date,
    last_working_day: values.last_working_day,
    notice_days: takes.notice && values.notice_days.trim() ? Number(values.notice_days) : null,
    resignation_submitted_on: kept(takes.resignation, values.resignation_submitted_on),
    deferred_until: kept(takes.resignation, values.deferred_until),
    deferral_reason: kept(takes.resignation, values.deferral_reason),
    objection_heard_on: kept(takes.objection, values.objection_heard_on),
    consent_on: kept(takes.consent, values.consent_on),
    art87_case: takes.art87 ? values.art87_case || null : null,
    art87_date: kept(takes.art87, values.art87_date),
    rehire_eligible: values.rehire_eligible === '' ? null : values.rehire_eligible === 'yes',
    takeover_employee_id: values.takeover_employee_id || null,
    access_ends: values.access_ends,
    internal_reason: kept(true, values.internal_reason),
  };
}

/** Only what differs from the case as it was read; null when nothing does. What the new reason does not take is cleared. */
export function toPatch(c: ExitCase, values: ExitValues): ExitCasePatch | null {
  const [before, after] = [toInput(valuesOf(c)), toInput(values)];
  if (!before || !after) return null;
  const moved = Object.entries(after).filter(([field, value]) => field !== 'employee_id' && value !== before[field as keyof ExitCaseInput]);
  return moved.length > 0 ? { ...Object.fromEntries(moved), version: c.version } : null;
}

/** What may be given as the reason of cancelling, as things stand on `today`. `approved`: his resignation was accepted. */
export function cancelReasons(c: ExitCase, today: string, approved: boolean): ExitCancelReason[] {
  if (approved) return ['WITHDRAWN'];
  const mayWithdraw = c.status === 'DRAFT' && fieldsOf(c.legal_reason).resignation && !!c.withdrawal_open_until && today <= c.withdrawal_open_until;
  return [...(mayWithdraw ? (['WITHDRAWN'] as const) : []), 'DECIDED_OTHERWISE', 'ENTERED_IN_ERROR'];
}

type SettlementBlock = 'SETTLEMENT_PENDING' | 'SETTLEMENT_CONFIRMED';
/** Why an open case cannot be changed now; null when it can. */
export function editBlock(c: ExitCase): SettlementBlock | null {
  if (c.settlement_status === 'PENDING_APPROVAL') return 'SETTLEMENT_PENDING';
  return c.settlement_status === 'CONFIRMED' ? 'SETTLEMENT_CONFIRMED' : null;
}
/**
 * Why an open case cannot be cancelled now; null when it can. A confirmed settlement comes first. After the last day,
 * taking back a request for approval would not help, so the day is the reason then.
 */
export function cancelBlock(c: ExitCase, today: string): SettlementBlock | 'AFTER_LAST_DAY' | null {
  const settlement = editBlock(c);
  return settlement !== 'SETTLEMENT_CONFIRMED' && c.status === 'IN_PROGRESS' && today > c.last_working_day ? 'AFTER_LAST_DAY' : settlement;
}

/** True when the case is what was sent. What only HR may read is left out: the server may hide it. */
export function isSameCase(found: ExitCase, sent: ExitCaseInput): boolean {
  return (Object.keys(sent) as Array<keyof ExitCaseInput>).every((field) => field === 'internal_reason' || (found[field] ?? null) === (sent[field] ?? null));
}

/** The server's word on a field, by its code; `field:code` where the same code reads differently. */
const FIELD_ERRORS: Record<string, string> = {
  REQUIRED: 'form.required',
  TOO_LONG: 'form.tooLong',
  BEFORE_HIRE_DATE: 'calc.error.beforeHire',
  'notice_days:NOT_FOR_REASON': 'exit.error.NO_NOTICE',
  NOT_FOR_GENDER: 'exit.error.NOT_FOR_GENDER',
  OUTSIDE_WINDOW: 'exit.error.OUTSIDE_WINDOW',
  SAME_EMPLOYEE: 'exit.error.SAME_EMPLOYEE',
  BEFORE_NOTICE_DATE: 'exit.error.BEFORE_NOTICE_DATE',
  FUTURE_DATE: 'exit.error.FUTURE_DATE',
  BEFORE_SUBMISSION: 'exit.error.BEFORE_SUBMISSION',
  DEFERRAL_TOO_LONG: 'exit.error.DEFERRAL_TOO_LONG',
  TOO_SHORT: 'exit.error.TOO_SHORT',
  OUT_OF_RANGE: 'exit.error.OUT_OF_RANGE',
  SHORTER_THAN_LAW: 'exit.error.SHORTER_THAN_LAW',
};

export function serverErrors(failure: ApiFailure): ExitErrors {
  const errors: ExitErrors = {};
  if (failure.code !== 'VALIDATION_FAILED') return errors;
  for (const { field, code } of failure.details) {
    if (field in EMPTY_EXIT) errors[field as keyof ExitValues] ??= FIELD_ERRORS[`${field}:${code}`] ?? FIELD_ERRORS[code] ?? 'form.invalid';
  }
  return errors;
}

export const hasCode = (failure: ApiFailure, code: string) => failure.details.some((detail) => detail.code === code);

/** Why a case could not be confirmed, as it stands. */
const CONFIRM_REFUSALS = ['SELF_EXIT_CASE', 'LAST_ADMIN', 'OPEN_SETTLEMENT', 'SETTLEMENT_PENDING', 'SETTLEMENT_CONFIRMED'];
export const confirmRefusal = (failure: ApiFailure): string | null => CONFIRM_REFUSALS.find((code) => hasCode(failure, code)) ?? null;

/** Without these the server does not confirm the case. */
export const MISSING_TO_CONFIRM = ['OBJECTION_DATE_MISSING', 'CONSENT_DATE_MISSING', 'ART87_CASE_MISSING'];
/** Refusals of a cancellation. */
const CANCEL_REFUSALS = ['SELF_EXIT_CASE', 'AFTER_LAST_DAY', 'SETTLEMENT_PENDING', 'SETTLEMENT_CONFIRMED', 'RESIGNATION_APPROVED_NEEDS_CASE', 'ALREADY_ACCEPTED', 'WITHDRAWAL_CLOSED'];
export const cancelRefusal = (failure: ApiFailure): string | null => CANCEL_REFUSALS.find((code) => hasCode(failure, code)) ?? null;
export const CANCEL_NOTE_MAX = 500;

/**
 * The last day to pay has passed: `late` while no payment is recorded, `check` where the reader cannot see whether one is.
 * `paid`: undefined = not known.
 */
export function dueState(c: ExitCase, paid: boolean | undefined): 'late' | 'check' | null {
  if (!isOpen(c.status) || !c.warnings.includes('PAYMENT_OVERDUE') || paid) return null;
  return paid === false || c.settlement_status !== 'CONFIRMED' ? 'late' : 'check';
}

/** `done`: undefined = not known to this reader, or it could not be read. */
export type Stage = { key: 'opened' | 'confirmed' | 'settlement' | 'payment' | 'fileClosed'; done: boolean | undefined };
/** How far an exit has come. `active`: whether the employee's file is still open. What is not known stays a stage and is said so. */
export function stagesOf(c: ExitCase, paid: boolean | undefined, active: boolean | undefined): Stage[] {
  return [
    { key: 'opened', done: true },
    { key: 'confirmed', done: c.status !== 'DRAFT' },
    { key: 'settlement', done: c.settlement_status === 'CONFIRMED' },
    { key: 'payment', done: paid },
    { key: 'fileClosed', done: active === undefined ? undefined : !active },
  ];
}
/** An unknown stage counts in the total and not as done, so it is never 100% while one is unknown. */
export const percentOf = (stages: readonly Stage[]) => Math.round((100 * stages.filter(({ done }) => done).length) / stages.length);
/** What the bar of a case counts, in the list and on its page: the done tasks of the plan; without a plan, the stages. */
export function progressOf(c: ExitCase, stages: readonly Stage[]): { percent: number; tasks: { done: number; total: number } | null } {
  const tasks = c.tasks && c.tasks.total > 0 ? c.tasks : null;
  return { percent: tasks ? Math.round((100 * tasks.done) / tasks.total) : percentOf(stages), tasks };
}
export const unknownOf = (stages: readonly Stage[]) => stages.filter(({ done }) => done === undefined);

/** Nothing is left between the two: confirmed, and paid or with nothing to pay (`is_settled` on the server). */
const isSettled = (s: Pick<Settlement, 'status' | 'payment' | 'net_amount'>) => s.status === 'CONFIRMED' && (!!s.payment || s.net_amount === 0);

/**
 * Whether the dues of a case are settled; undefined = not known. A completed case is, however it closed. Only a confirmed
 * settlement is ever paid, so before that the answer is known without reading the settlement.
 */
export function paymentOf(c: ExitCase, settlement: Pick<Settlement, 'status' | 'payment' | 'net_amount'> | null | undefined): boolean | undefined {
  if (c.status === 'COMPLETED') return true;
  if (c.employee_owes) return false;
  if (settlement) return isSettled(settlement);
  return c.settlement_status === 'CONFIRMED' ? undefined : false;
}

/**
 * Why somebody closes a confirmed case by hand: the employee `owes`, so no payment will close it; or it is `settled` and was
 * left open. null = it closes by itself.
 */
export function closing(c: ExitCase, paid: boolean | undefined): 'owes' | 'settled' | null {
  if (c.status !== 'IN_PROGRESS') return null;
  return c.employee_owes ? 'owes' : paid ? 'settled' : null;
}
/** What to say of the outcome of a case closed by hand: nothing where nothing was owed. */
export const outcomeOf = (c: ExitCase, reason: string | null | undefined): string | null => (reason && (reason !== 'OTHER' || c.employee_owes) ? reason : null);
export const CLOSE_REASONS = ['RECEIVED', 'WAIVED', 'OTHER'] as const satisfies readonly ExitCloseReason[];
export const CLOSE_NOTE_MIN = 10;
export const CLOSE_NOTE_MAX = 500;
const CLOSE_REFUSALS = ['SELF_EXIT_CASE', 'NOTHING_OWED'];
export const closeRefusal = (failure: ApiFailure): string | null => CLOSE_REFUSALS.find((code) => hasCode(failure, code)) ?? null;

export const isOpen = (status: ExitCaseStatus) => status === 'DRAFT' || status === 'IN_PROGRESS';
