import { addDays, daysBetween, instantToCivilDate } from '@datropix/date-utils';
import { parseSar } from '@/modules/payroll/payrollModel';
import { takesMoney } from './disciplineModel';
import type { MyViolation, Objection, ObjectionOutcome, ViolationExemption } from './disciplineTypes';

/**
 * One case = one violation through its legal steps (spec 09 §0.1, decision D1). The stage is DERIVED here for
 * display only and never sent back. D1 asks the API to compute it (`stage` on each item, T-0143b); until then
 * this is the single place web derives it, from the T-0142 fields.
 */
export const STAGES = ['S0', 'S1', 'S2', 'S3', 'S4', 'S5', 'S6', 'S7', 'S8', 'S9'] as const;
export type Stage = (typeof STAGES)[number];

/** The fields both views share (HR `Violation` and the employee's `MyViolation`). */
export type CaseFields = Pick<
  MyViolation,
  | 'status'
  | 'penalty'
  | 'created_at'
  | 'statement_due_on'
  | 'statement_submitted_at'
  | 'acknowledged_at'
  | 'objection_deadline'
  | 'objection_status'
  | 'deduction_status'
  | 'deduction_amount'
  | 'deducted_amount'
  | 'effective_amount'
  | 'deduct_month'
> & {
  /** S0 (T-0327): HR tells him, and nobody did yet. Only in HR's view: until then he finds nothing of it. */
  tell_by_task?: boolean;
  told_at?: string | null;
  /** S9 (T-0299): exempted from the penalty. */
  exempted_at?: string | null;
  /** The employee's view: paid back, or owed to him, after an objection or an exemption. */
  refund_due?: number;
  refunded_amount?: number;
};

/** HR has still to tell him, or never will: it was rejected or cancelled before. */
export const isUntold = (v: Pick<CaseFields, 'tell_by_task' | 'told_at'>): boolean => v.tell_by_task === true && !v.told_at;

export function caseStage(v: CaseFields, today: string): Stage {
  if (v.exempted_at) return 'S9';
  switch (v.status) {
    case 'CANCELLED':
      return 'S8';
    case 'REJECTED':
      return 'S7';
    case 'PENDING_APPROVAL':
      if (isUntold(v)) return 'S0';
      return !v.statement_submitted_at && v.statement_due_on !== null && today <= v.statement_due_on ? 'S1' : 'S2';
    case 'APPROVED':
      switch (v.objection_status) {
        case 'SUBMITTED':
          return 'S4';
        case 'ACCEPTED':
          return 'S6';
        case 'AMENDED':
        case 'REJECTED':
        case 'WITHDRAWN':
          return 'S5';
        default:
          return v.objection_deadline !== null && today <= v.objection_deadline ? 'S3' : 'S5';
      }
    default:
      return 'S2';
  }
}

/** Nobody has to act on the penalty any more: he was exempted from it, or his objection was accepted. */
export const isLifted = (v: Pick<CaseFields, 'exempted_at' | 'objection_status'>): boolean => !!v.exempted_at || v.objection_status === 'ACCEPTED';

/** What payroll took and nothing gives back, in the employee's own view. */
export const staysTaken = (v: CaseFields): number => Math.max(0, v.deducted_amount - (v.refunded_amount ?? 0) - (v.refund_due ?? 0));

/**
 * The objection, also beside an exemption (S9): money that stays taken can still be objected to until the deadline, as the
 * server allows it. `moneyStays`: whether the exemption left money taken; it counts only for an exempted case.
 */
export function objectionStep(v: CaseFields, today: string, moneyStays: boolean): 'open' | 'submitted' | null {
  if (v.status !== 'APPROVED') return null;
  if (v.objection_status === 'SUBMITTED') return 'submitted';
  if (v.objection_status || v.objection_deadline === null || today > v.objection_deadline) return null;
  return !v.exempted_at || moneyStays ? 'open' : null;
}

/** The 5 steps of the stepper: recorded → statement → decision → objection → final. */
export const STEPPER = ['recorded', 'statement', 'decision', 'objection', 'final'] as const;
export type StepKey = (typeof STEPPER)[number];

/** Index of the current step; `ended` = the case stopped before the last step (rejected / cancelled). */
export function stepOf(stage: Stage): { current: number; ended: boolean } {
  switch (stage) {
    case 'S0':
    case 'S1':
      return { current: 1, ended: false };
    case 'S2':
      return { current: 2, ended: false };
    case 'S3':
    case 'S4':
      return { current: 3, ended: false };
    case 'S5':
    case 'S6':
    case 'S9':
      return { current: 4, ended: false };
    case 'S7':
      return { current: 2, ended: true };
    case 'S8':
      return { current: 1, ended: true };
  }
}

/**
 * Art. 69 decision limit **[A1]**: a penalty within 30 days after the investigation ends = the later of the
 * statement date and the end of the statement window, + 30 days. Display only (the API field `decision_due_on`
 * is T-0143b); null for cases without a statement window (recorded before T-0142).
 */
export const DECISION_LIMIT_DAYS = 30;
export function decisionDueOn(v: Pick<CaseFields, 'statement_due_on' | 'statement_submitted_at'>): string | null {
  if (v.statement_due_on === null) return null;
  const submitted = v.statement_submitted_at ? instantToCivilDate(v.statement_submitted_at) : null;
  const end = submitted && submitted > v.statement_due_on ? submitted : v.statement_due_on;
  return addDays(end, DECISION_LIMIT_DAYS);
}

/** Labour Law Art. 69: nobody is told of a violation that was discovered more than this many days ago. */
export const TELL_LIMIT_DAYS = 30;
export const tellBy = (v: Pick<MyViolation, 'discovered_on'>): string => addDays(v.discovered_on, TELL_LIMIT_DAYS);

/** The deadline that matters in this stage (for the countdown line), or null. */
export function stageDeadline(stage: Stage, v: CaseFields, answerDueOn: string | null = null): string | null {
  switch (stage) {
    case 'S1':
      return v.statement_due_on;
    case 'S2':
      return decisionDueOn(v);
    case 'S3':
      return v.objection_deadline;
    case 'S4':
      return answerDueOn;
    default:
      return null;
  }
}

/** Days from today to a civil date (0 = today, negative = passed). */
export function daysLeft(today: string, due: string): number {
  return daysBetween(today, due);
}

// ---- money ---------------------------------------------------------------------------------

export type MoneyKey = 'none' | 'pending' | 'scheduled' | 'in_payroll' | 'deducted' | 'on_hold' | 'refund' | 'cancelled' | 'exempted' | 'exempted_kept' | 'exempted_refunded';
export interface MoneyState {
  key: MoneyKey;
  /** `scheduled`: the `YYYY-MM` month. */
  month?: string | null;
  /** `refund`: halalas to pay back. */
  amount?: number;
}

/**
 * The money after an exemption, from the exemption itself: what it gives back, what stays taken, or nothing at all.
 * Never worked out from the penalty: only the server knows what an objection had given back before.
 */
export function exemptedMoney(
  exemption: Pick<ViolationExemption, 'refund_due' | 'refunded_amount' | 'taken_money' | 'taken_amount' | 'exempted_at'>,
  objection: Pick<Objection, 'refund_due' | 'refunded_amount' | 'decided_at'> | null = null,
): MoneyState {
  // An objection gives money back apart from the exemption; each amount stands in one of the two only.
  const due = exemption.refund_due + (objection?.refund_due ?? 0);
  if (due > 0) return { key: 'refund', amount: due };
  // What an earlier objection gave back is not in `taken_amount` any more; a later one takes from it.
  const later = objection?.decided_at && Date.parse(objection.decided_at) > Date.parse(exemption.exempted_at) ? objection.refunded_amount : 0;
  const kept = exemption.taken_money === 'KEEP' ? exemption.taken_amount - later : 0;
  if (kept > 0) return { key: 'exempted_kept', amount: kept };
  const back = exemption.refunded_amount + later;
  if (back > 0) return { key: 'exempted_refunded', amount: back };
  return { key: 'exempted' };
}

/**
 * Money already deducted above what the penalty now takes. The HR side passes the objection's
 * `refund_due` (exact: excludes what locked runs refunded); the employee view has no objection call, so it
 * falls back to deducted − effective (may still show an amount a run already refunded — T-0143b).
 */
export function refundOf(v: Pick<CaseFields, 'deducted_amount' | 'effective_amount' | 'objection_status'>, refundDue?: number | null): number {
  if (refundDue !== undefined && refundDue !== null) return refundDue;
  if (v.objection_status !== 'ACCEPTED' && v.objection_status !== 'AMENDED') return 0;
  return Math.max(0, v.deducted_amount - v.effective_amount);
}

export function moneyState(v: CaseFields, refundDue?: number | null): MoneyState {
  if (!takesMoney(v.penalty.kind) || v.deduction_amount === 0) return { key: 'none' };
  if (v.exempted_at) return { key: 'exempted' };
  const refund = refundOf(v, refundDue);
  if (refund > 0) return { key: 'refund', amount: refund };
  if (v.status === 'REJECTED' || v.status === 'CANCELLED' || v.objection_status === 'ACCEPTED') return { key: 'cancelled' };
  switch (v.deduction_status) {
    case 'PENDING':
      return { key: 'pending' };
    case 'SCHEDULED':
      return { key: 'scheduled', month: v.deduct_month };
    case 'IN_PAYROLL':
      return { key: 'in_payroll' };
    case 'DEDUCTED':
      return { key: 'deducted' };
    case 'ON_HOLD':
      return { key: 'on_hold' };
    case 'CANCELLED':
      return { key: 'cancelled' };
    default:
      return { key: 'none' };
  }
}

// ---- the employee's one action -------------------------------------------------------------

export type EmployeeAction = 'statement' | 'acknowledge' | 'object' | 'withdraw';

/** What the employee can do now, primary first (one primary at a time, spec 09 §8). */
export function employeeActions(v: CaseFields, today: string): EmployeeAction[] {
  if (v.exempted_at) {
    const step = objectionStep(v, today, staysTaken(v) > 0);
    return step === 'open' ? ['object'] : step === 'submitted' ? ['withdraw'] : [];
  }
  switch (caseStage(v, today)) {
    case 'S1':
      return ['statement'];
    case 'S3':
      return v.acknowledged_at ? ['object'] : ['acknowledge', 'object'];
    case 'S4':
      return ['withdraw'];
    default:
      return [];
  }
}

/** A case waits for the employee (top banner): his statement, or a decision he has not acknowledged. */
export function needsEmployee(v: CaseFields, today: string): boolean {
  const stage = caseStage(v, today);
  return stage === 'S1' || (stage === 'S3' && !v.acknowledged_at);
}

// ---- forms ---------------------------------------------------------------------------------

/** Contract limits: statement and objection 1–4000 (`StatementInput`, `ObjectionInput`), answer 1–2000. */
export const STATEMENT_MAX = 4000;
export const OBJECTION_MAX = 4000;
export const ANSWER_MAX = 2000;
export const CANCEL_MAX = 2000;

/** `form.required` / `form.tooLong` / null. */
export function textError(text: string, max: number): string | null {
  const clean = text.trim();
  if (!clean) return 'form.required';
  if (clean.length > max) return 'form.tooLong';
  return null;
}

export interface AnswerValues {
  outcome: ObjectionOutcome | '';
  amount: string;
  reason: string;
}

export type AnswerErrors = Partial<Record<'outcome' | 'amount' | 'reason', string>>;

/** The answer form → the contract body (`ObjectionDecisionInput`) or field errors. */
export function validateAnswer(
  values: AnswerValues,
  objection: Pick<Objection, 'penalty_amount'>,
  { canAmend }: { canAmend: boolean },
): { errors: AnswerErrors; body: { outcome: ObjectionOutcome; reason: string; amended_amount: number | null } | null } {
  const errors: AnswerErrors = {};
  if (!values.outcome) errors.outcome = 'form.required';
  else if (values.outcome === 'AMENDED' && !canAmend) errors.outcome = 'obj.err.amendNeedsMoney';
  let amended: number | null = null;
  if (values.outcome === 'AMENDED' && canAmend) {
    amended = parseSar(values.amount);
    if (amended === null) errors.amount = values.amount.trim() ? 'obj.err.amount' : 'form.required';
    else if (amended >= objection.penalty_amount) errors.amount = 'obj.err.notReduced';
  }
  const reason = textError(values.reason, ANSWER_MAX);
  if (reason) errors.reason = reason;
  if (Object.keys(errors).length > 0 || !values.outcome) return { errors, body: null };
  return { errors, body: { outcome: values.outcome, reason: values.reason.trim(), amended_amount: values.outcome === 'AMENDED' ? amended : null } };
}

/** Server problem codes of the T-0142 calls → message keys (`discipline` namespace). */
export const CASE_SERVER_CODE: Record<string, string> = {
  OWN_OBJECTION_DECISION: 'obj.err.self',
  RECORDER_CANNOT_DECIDE: 'obj.err.recorder',
  ALREADY_DECIDED: 'obj.err.decided',
  NOT_REDUCED: 'obj.err.notReduced',
  AMEND_NEEDS_MONEY_PENALTY: 'obj.err.amendNeedsMoney',
  STATEMENT_WINDOW_OPEN: 'inbox.windowOpen',
};
