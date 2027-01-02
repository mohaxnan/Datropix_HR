import type { ApiFailure } from '@/lib/apiResult';
import { toLatinDigits } from '@/lib/digits';
import { shiftMonth } from '@/modules/leave/leaveModel';
import { parseSar } from '@/modules/payroll/payrollModel';
import { PERMISSION } from '@/lib/permissions';
import type { CorrectDisbursementInput, DisburseInput, EligibilityCheck, Loan, LoanInput, LoanInstallment, LoanKind, LoanPayoutChoice, LoanPayoutWay, PayoutMethod, PlanInput, SettleEffect, SettleInput } from './loanTypes';

/**
 * Loan rules on the web side: the installment plan preview (the server builds the real one the same
 * way — `backend/crates/loans/src/schedule.rs`, decision L2) and the request form checks (limits of
 * `loans.rs`: 1 SAR … 10 million SAR, 1–120 installments, this month or later). Integer halalas.
 */

export const MIN_PRINCIPAL = 100;
export const MAX_PRINCIPAL = 1_000_000_000;
export const MAX_INSTALLMENTS = 120;

/** Equal installments rounded DOWN to the halala; the last one takes the remainder (empty when impossible). */
export function installmentPlan(principal: number, count: number, firstMonth: string): Array<Pick<LoanInstallment, 'seq' | 'due_month' | 'amount'>> {
  if (count < 1 || principal < count) return [];
  const regular = Math.floor(principal / count);
  return Array.from({ length: count }, (_, index) => ({
    seq: index + 1,
    due_month: shiftMonth(firstMonth, index),
    amount: index === count - 1 ? principal - regular * (count - 1) : regular,
  }));
}

/** A month takes `monthly`, for as many months as it needs; the last one takes what is left (empty when impossible). */
export function monthlyPlan(principal: number, monthly: number, firstMonth: string): ReturnType<typeof installmentPlan> {
  const count = monthly > 0 ? Math.ceil(principal / monthly) : 0;
  if (count < 1 || count > MAX_INSTALLMENTS) return [];
  return Array.from({ length: count }, (_, index) => ({ seq: index + 1, due_month: shiftMonth(firstMonth, index), amount: index === count - 1 ? principal - monthly * (count - 1) : monthly }));
}

/** The plan of a request, which states the number of months or what a month takes. */
export const requestedPlan = ({ principal, installment_count: count, monthly_amount: monthly, first_month: first }: Pick<LoanInput, 'principal' | 'installment_count' | 'monthly_amount' | 'first_month'>) =>
  monthly == null ? installmentPlan(principal, count ?? 0, first) : monthlyPlan(principal, monthly, first);

export interface LoanFormValues {
  employee_id: string;
  /** The type that is asked for (`/v1/loan-types`) and the rule it follows; they go together. */
  loan_type_id: string;
  kind: LoanKind;
  amount: string;
  /** How the months are stated: how many, or what each takes. */
  by: 'count' | 'amount';
  installments: string;
  monthly: string;
  first_month: string;
  note: string;
  /** Names separated by commas, as written. */
  guarantors: string;
  /** '' = the type's own way. Sent only when the preview offers it. */
  payout_way: LoanPayoutWay | '';
  payout_due_on: string;
  /** Stands for the files of the request, for their error. */
  files: string;
}

export const EMPTY_LOAN_FORM: LoanFormValues = { employee_id: '', loan_type_id: '', kind: 'LOAN', amount: '', by: 'count', installments: '', monthly: '', first_month: '', note: '', guarantors: '', payout_way: '', payout_due_on: '', files: '' };
export const NOTE_MAX = 500;
const MONTH = /^\d{4}-(0[1-9]|1[0-2])$/;

export type LoanFormErrors = Partial<Record<keyof LoanFormValues, string>>;

/** Whole number (Arabic-Indic digits accepted), or null. */
export function parseCount(text: string): number | null {
  const value = toLatinDigits(text).trim();
  return /^\d{1,3}$/.test(value) ? Number(value) : null;
}

/** An advance is one installment unless the user typed another number. */
export function installmentsText(values: LoanFormValues): string {
  return values.kind === 'ADVANCE' && !values.installments.trim() ? '1' : values.installments;
}

/** Checks the request form. `onBehalf` = HR files for an employee; `currentMonth` = first allowed month. */
export function validateLoan(
  values: LoanFormValues,
  { onBehalf, currentMonth }: { onBehalf: boolean; currentMonth: string },
): { errors: LoanFormErrors; body?: LoanInput } {
  const errors: LoanFormErrors = {};
  if (onBehalf && !values.employee_id) errors.employee_id = 'form.required';
  if (!values.loan_type_id) errors.loan_type_id = 'form.required';
  const amount = values.amount.trim() ? parseSar(values.amount) : null;
  if (!values.amount.trim()) errors.amount = 'form.required';
  else if (amount === null || amount < MIN_PRINCIPAL || amount > MAX_PRINCIPAL) errors.amount = 'request.error.amount';
  const countText = installmentsText(values);
  const count = values.by === 'count' && countText.trim() ? parseCount(countText) : null;
  const monthly = values.by === 'amount' ? parseSar(values.monthly) : null;
  if (values.by === 'amount') {
    if (!values.monthly.trim()) errors.monthly = 'form.required';
    else if (monthly === null || monthly < 1) errors.monthly = 'error.AMOUNT';
    else if (amount !== null && monthly > amount) errors.monthly = 'request.error.monthlyAbove';
    else if (amount !== null && Math.ceil(amount / monthly) > MAX_INSTALLMENTS) errors.monthly = 'request.error.monthlySmall';
  } else if (!countText.trim()) errors.installments = 'form.required';
  else if (count === null || count < 1 || count > MAX_INSTALLMENTS) errors.installments = 'request.error.count';
  else if (amount !== null && amount < count) errors.installments = 'request.error.tooMany';
  if (!values.first_month) errors.first_month = 'form.required';
  else if (!MONTH.test(values.first_month)) errors.first_month = 'request.error.month';
  else if (values.first_month < currentMonth) errors.first_month = 'request.error.pastMonth';
  if (values.note.length > NOTE_MAX) errors.note = 'form.tooLong';
  if (values.guarantors.length > NOTE_MAX) errors.guarantors = 'form.tooLong';
  if (Object.keys(errors).length > 0 || amount === null || (count === null && monthly === null)) return { errors };
  const body: LoanInput = {
    kind: values.kind,
    loan_type_id: values.loan_type_id,
    principal: amount,
    ...(monthly === null ? { installment_count: count } : { monthly_amount: monthly }),
    first_month: values.first_month,
    note: values.note.trim() || null,
    ...(values.guarantors.trim() ? { guarantor_names: values.guarantors.trim() } : {}),
  };
  if (onBehalf) body.employee_id = values.employee_id;
  return { errors, body };
}

/** The way that is sent: what was chosen while it is offered, else the type's own. */
export const wayOf = (choice: LoanPayoutChoice, chosen: LoanPayoutWay | ''): LoanPayoutWay =>
  chosen && choice.payout_ways.includes(chosen) ? chosen : choice.payout_ways.includes(choice.default_payout) ? choice.default_payout : (choice.payout_ways[0] ?? choice.default_payout);

/** The payout of a request, always with its way; by hand also the day it is due. */
export function requestedPayout(choice: LoanPayoutChoice | null, values: Pick<LoanFormValues, 'payout_way' | 'payout_due_on'>): Pick<LoanInput, 'payout_way' | 'payout_due_on'> {
  if (!choice) return {};
  const way = wayOf(choice, values.payout_way);
  return { payout_way: way, ...(way === 'OUTSIDE' && values.payout_due_on ? { payout_due_on: values.payout_due_on } : {}) };
}

/** The policy's rules about the whole request (409 `eligibility`), each with its sentence `request.policy.*`. */
const POLICY_RULES: readonly string[] = ['SERVICE_MONTHS', 'ONE_ACTIVE', 'PROBATION'];

/**
 * Why the server did not take a request, for its type and for the company's loan policy: texts at the fields, and the rules
 * that belong to none. `checks` = the lines of the preview; those about the wage are missing for who may not see it.
 */
export function requestRefusal({ details }: Pick<ApiFailure, 'details'>, checks: readonly Pick<EligibilityCheck, 'code' | 'outcome' | 'limit'>[] = []): { fields: LoanFormErrors; rules: string[] } {
  const fields: LoanFormErrors = {};
  const failed = (code: EligibilityCheck['code']) => checks.find((check) => check.code === code && check.outcome === 'FAIL');
  for (const { field, code } of details) {
    if (field === 'loan_type_id') fields.loan_type_id = code === 'TYPE_STOPPED' ? 'request.error.typeStopped' : 'request.error.typeGone';
    else if (field === 'kind') fields.loan_type_id = 'request.error.typeChanged';
    else if (code === 'ADVANCE_DISABLED') fields.loan_type_id = 'request.policy.ADVANCE_DISABLED';
    else if (field === 'installment_count' && code === 'ABOVE_MAX') fields.installments = 'request.policy.MAX_INSTALLMENTS';
    else if (field === 'principal' && code === 'BELOW_MIN') fields.amount = 'request.policy.MIN_AMOUNT';
    else if (field === 'principal' && code === 'ABOVE_MAX') {
      const wages = failed('MAX_WAGE_MULTIPLE');
      // A limit of 0: the policy counts the basic wage, and the contract has none (q998-6).
      fields.amount = wages?.limit === 0 ? 'request.policy.WAGE_ZERO' : wages ? 'request.policy.MAX_WAGE_MULTIPLE' : failed('MAX_AMOUNT') ? 'request.policy.MAX_AMOUNT' : 'request.policy.ABOVE';
    }
  }
  return { fields, rules: details.filter(({ field, code }) => field === 'eligibility' && POLICY_RULES.includes(code)).map(({ code }) => `request.policy.${code}`) };
}

/** The share of the principal already repaid, 0–100 (whole percent, rounded down). */
export function repaidPercent(loan: { principal: number; repaid: number }): number {
  return loan.principal > 0 ? Math.min(100, Math.floor((loan.repaid * 100) / loan.principal)) : 0;
}

/**
 * Approved but not paid out: the amount still to pay to the employee; null in every other stage. Nothing is
 * owed yet. A server from before T-0193 gives this amount as `outstanding`.
 */
export function toPayOut(loan: Pick<Loan, 'stage' | 'outstanding' | 'awaiting_payout_amount'>): number | null {
  return loan.stage === 'AWAITING_PAYOUT' ? (loan.awaiting_payout_amount ?? loan.outstanding) : null;
}

/** Installments no payroll run holds: the only ones that can still change. */
export function freeInstallments(loan: Pick<Loan, 'installments'>): LoanInstallment[] {
  return loan.installments.filter((item) => item.status === 'SCHEDULED' && !item.payroll_run_id);
}

/** Is the loan over and paid or forgiven? Then what was repaid is said of it too, as while it is being repaid. */
export const wasPaidOut = ({ stage }: Pick<Loan, 'stage'>): boolean => stage === 'REPAYING' || stage === 'REPAID' || stage === 'FORGIVEN';

/** `kept`: the run was sent, approved or locked, or its bank file went out; null = the reader may not see that run; `unread` = it could not be read. */
export type RunKeeps = (runId: string) => boolean | null | 'unread';

/** What a forgiving takes of what is open (`forgive.rs`): what a run keeps is still deducted. `unknown`: in a run the reader may not see. `unread`: in one that could not be read. */
export function forgivingOf(loan: Pick<Loan, 'installments'>, keeps: RunKeeps): { now: number; kept: number; unknown: number; unread: number; recalculate: boolean } {
  const sums = { now: 0, kept: 0, unknown: 0, unread: 0, recalculate: false };
  for (const { status, payroll_run_id: run, amount } of loan.installments) {
    if (status !== 'SCHEDULED') continue;
    const kept = run ? keeps(run) : false;
    sums[kept === null ? 'unknown' : kept === 'unread' ? 'unread' : kept ? 'kept' : 'now'] += amount;
    if (run && kept === false) sums.recalculate = true;
  }
  return sums;
}

/** The installments that payroll runs hold. */
export const heldSeqs = (loan: Pick<Loan, 'installments'>): number[] => loan.installments.filter((row) => row.status === 'SCHEDULED' && row.payroll_run_id).map(({ seq }) => seq);

/** `held` = what runs held before the forgiving. Did a run that was only calculated let one of them go? Then it is calculated again. */
export const leftARun = (held: readonly number[], after: Pick<Loan, 'installments'>): boolean => after.installments.some(({ seq, status }) => status === 'FORGIVEN' && held.includes(seq));

/**
 * What the server would accept from this person at this stage (`crates/loans/src/lifecycle.rs`).
 * Nobody acts on their own loan (OWN_LOAN), whatever they hold.
 */
export function loanActions(loan: Pick<Loan, 'stage' | 'installments' | 'payout_way'>, { own, can }: { own: boolean; can: (code: string) => boolean }) {
  const manage = !own && can(PERMISSION.loansManage);
  const changeable = loan.stage === 'REPAYING' && freeInstallments(loan).length > 0;
  return {
    // The payroll run pays the others (PAID_IN_RUN).
    disburse: !own && can(PERMISSION.loansDisburse) && loan.stage === 'AWAITING_PAYOUT' && loan.payout_way !== 'IN_RUN',
    cancel: manage && loan.stage === 'AWAITING_PAYOUT',
    settle: manage && changeable,
    postpone: manage && changeable,
    reschedule: manage && changeable,
    /** All that is left, and not by who manages loans as such: it has its own right. */
    forgive: !own && can(PERMISSION.loansForgive) && loan.stage === 'REPAYING',
    /** The only thing someone does on their own loan: ask. */
    requestChange: own && can(PERMISSION.loansRequest) && changeable,
  };
}

/** What the server would accept about things already recorded: the payout, and an approved early payment nobody paid. */
export function recordActions(loan: Pick<Loan, 'disbursement' | 'payout_way'>, { own, can }: { own: boolean; can: (code: string) => boolean }) {
  return {
    correctPayout: !own && can(PERMISSION.loansDisburse) && loan.disbursement !== null && loan.payout_way !== 'IN_RUN',
    endRequest: own ? (can(PERMISSION.loansRequest) ? ('withdraw' as const) : null) : can(PERMISSION.loansManage) ? ('close' as const) : null,
  };
}

/** The payroll run that pays a loan, as far as this reader may know it; null = none has it. */
export type PayoutRun = { known: true; month: string; open: boolean } | { known: false; loading: boolean } | null;

/** Is the loan on its way to the employee with a payroll run? */
export const paidByRun = (loan: Pick<Loan, 'stage' | 'payout_way'>): boolean => loan.stage === 'AWAITING_PAYOUT' && loan.payout_way === 'IN_RUN';

/** The month of the first installment of the schedule as it is now: paying the loan out may have moved it. */
export const scheduleStart = (loan: Pick<Loan, 'installments' | 'first_month'>): string =>
  loan.installments.filter((item) => item.state !== 'RESCHEDULED').map((item) => item.due_month).sort()[0] ?? loan.first_month;

/**
 * May the months of the schedule still move? The run that pays a loan moves a schedule that does not start after its own month, and
 * only when that payment is recorded. `month` = the month of that run; null while it is not known or no run has it: then nobody can
 * say yet, and a schedule that starts late enough stays as it is.
 */
export const startsAfterRun = (loan: Pick<Loan, 'stage' | 'payout_way' | 'installments' | 'first_month'>, month: string | null): boolean =>
  (loan.stage === 'AWAITING_APPROVAL' || loan.stage === 'AWAITING_PAYOUT') && loan.payout_way === 'IN_RUN' && (month === null || scheduleStart(loan) <= month);

/**
 * May this person change how the loan is paid out, and why not (`run_payout.rs`)? `why` null without `may`: there is nothing
 * to say, because it is paid or over, its run is being read, or he only reads his own loan.
 */
export function payoutWayChange(
  loan: Pick<Loan, 'stage' | 'payout_way' | 'payout_ways'>,
  { own, can, run }: { own: boolean; can: (code: string) => boolean; run: PayoutRun },
): { may: boolean; why: 'sent' | 'one' | 'own' | 'noRight' | null } {
  const no = (why: 'sent' | 'one' | 'own' | 'noRight' | null) => ({ may: false, why });
  if (!loan.payout_way || (loan.stage !== 'AWAITING_APPROVAL' && loan.stage !== 'AWAITING_PAYOUT')) return no(null);
  const acts = can(PERMISSION.loansDisburse) || can(PERMISSION.loansManage);
  if (own) return no(acts ? 'own' : null);
  if (!acts) return no('noRight');
  if (run && !run.known && run.loading) return no(null);
  if (run?.known && !run.open) return no('sent');
  // By hand it has a due date that changes too.
  return (loan.payout_ways?.length ?? 0) > 1 || loan.payout_way === 'OUTSIDE' ? { may: true, why: null } : no('one');
}

/** The regular installment (the first one; the last may differ by the remainder). */
export function regularInstallment(loan: { installments: ReadonlyArray<{ amount: number }> }): number {
  return loan.installments[0]?.amount ?? 0;
}

/** Characters as the server counts them (code points, not UTF-16 units). */
const lengthOf = (text: string) => [...text].length;

/** A payment made outside the system (the payout of a loan): the server's limits of `lifecycle.rs`. */
export interface PaymentValues {
  paid_on: string;
  method: PayoutMethod | '';
  reference: string;
  note: string;
}

export const EMPTY_PAYMENT: PaymentValues = { paid_on: '', method: '', reference: '', note: '' };
export const PAYOUT_METHODS: readonly PayoutMethod[] = ['BANK_TRANSFER', 'CASH', 'CHEQUE'];
export const REFERENCE_MAX = 60;
export const PAYMENT_NOTE_MAX = 300;

export type PaymentErrors = Partial<Record<keyof PaymentValues, string>>;

export function validatePayment(values: PaymentValues, today: string): { errors: PaymentErrors; body?: DisburseInput } {
  const errors: PaymentErrors = {};
  const reference = values.reference.trim();
  const note = values.note.trim();
  if (!values.paid_on) errors.paid_on = 'form.required';
  else if (values.paid_on > today) errors.paid_on = 'error.IN_THE_FUTURE';
  if (!values.method) errors.method = 'form.required';
  if (!reference && values.method === 'BANK_TRANSFER') errors.reference = 'payment.referenceRequired';
  else if (lengthOf(reference) > REFERENCE_MAX) errors.reference = 'form.tooLong';
  if (lengthOf(note) > PAYMENT_NOTE_MAX) errors.note = 'form.tooLong';
  if (Object.keys(errors).length > 0 || !values.method) return { errors };
  return { errors, body: { paid_on: values.paid_on, method: values.method, reference: reference || null, note: note || null } };
}

export type CorrectionErrors = PaymentErrors & { reason?: string };

/** The corrected payout record: like a payment without a note, with HR's reason, and different from the record. */
export function validateCorrection(
  values: PaymentValues,
  reason: string,
  record: NonNullable<Loan['disbursement']>,
  today: string,
): { errors: CorrectionErrors; body?: CorrectDisbursementInput } {
  const { errors: wrong, body } = validatePayment({ ...values, note: '' }, today);
  const errors: CorrectionErrors = { ...wrong };
  const reasonError = checkReason(reason);
  if (reasonError) errors.reason = reasonError;
  if (body && body.paid_on === record.paid_on && body.method === record.method && (body.reference ?? null) === record.reference) errors.paid_on = 'error.NOTHING_CHANGED';
  if (!body || Object.keys(errors).length > 0) return { errors };
  return {
    errors,
    body: { paid_on: body.paid_on, method: body.method, reference: body.reference, reason: reason.trim(), corrections_seen: record.corrections?.length ?? 0 },
  };
}

/**
 * A loan change refused by payroll (T-0164) → the loans i18n key of the sentence saying what
 * happened and what to do: PAYROLL_BUSY (a run, or another loan it holds, is being changed right
 * now: try again in a moment) and LOCKED_MONTH (the run of the month, or of a later one, was sent, approved, locked or
 * skipped). Null otherwise.
 */
export const PAYROLL_CONFLICT_KEYS: Readonly<Record<string, string>> = {
  PAYROLL_BUSY: 'conflict.PAYROLL_BUSY',
  LOCKED_MONTH: 'conflict.LOCKED_MONTH',
};

export function payrollConflictKey(failure: Pick<ApiFailure, 'details'>): string | null {
  for (const detail of failure.details) {
    const key = PAYROLL_CONFLICT_KEYS[detail.code];
    if (key) return key;
  }
  return null;
}

/** The fields a change of a loan can have, named as the server names them. */
export type ChangeField = 'reason' | 'installment_seqs' | 'installment_count' | 'monthly_amount' | 'from_month';

/** The fields of an employee's change request. */
export type RequestField = ChangeField | 'amount' | 'intended_on';

export const REASON_MIN = 10;
export const REASON_MAX = 300;

/** HR's reason for a direct change → its error, or null. */
export function checkReason(reason: string): string | null {
  const length = lengthOf(reason.trim());
  if (length === 0) return 'form.required';
  return length < REASON_MIN || length > REASON_MAX ? 'error.LENGTH' : null;
}

/** A new plan for what is left: a number of installments or a monthly amount, from a month on. */
export interface PlanValues {
  mode: 'count' | 'amount';
  count: string;
  amount: string;
  from_month: string;
}

export type PlanErrors = Partial<Record<'installment_count' | 'monthly_amount' | 'from_month', string>>;

/** Where a new plan starts unless another month is chosen: the first month that can still change. */
export function firstPlanMonth(loan: Pick<Loan, 'installments'>, currentMonth: string): string {
  const due = freeInstallments(loan)[0]?.due_month ?? currentMonth;
  return due < currentMonth ? currentMonth : due;
}

export function validatePlan(values: PlanValues, currentMonth: string): { errors: PlanErrors; body?: PlanInput } {
  const errors: PlanErrors = {};
  if (!values.from_month) errors.from_month = 'form.required';
  else if (!MONTH.test(values.from_month)) errors.from_month = 'request.error.month';
  else if (values.from_month < currentMonth) errors.from_month = 'request.error.pastMonth';
  const count = parseCount(values.count);
  const amount = parseSar(values.amount);
  if (values.mode === 'count') {
    if (!values.count.trim()) errors.installment_count = 'form.required';
    else if (count === null || count < 1 || count > MAX_INSTALLMENTS) errors.installment_count = 'request.error.count';
  } else if (!values.amount.trim()) errors.monthly_amount = 'form.required';
  else if (amount === null) errors.monthly_amount = 'error.AMOUNT';
  if (Object.keys(errors).length > 0) return { errors };
  return {
    errors,
    body: { from_month: values.from_month, ...(values.mode === 'count' ? { installment_count: count } : { monthly_amount: amount }) },
  };
}

/** An early payment: everything outside payroll runs, or a part and what the part changes. */
export interface SettleValues {
  part: 'all' | 'part';
  amount: string;
  effect: SettleEffect;
}

/** `amount: null` = the whole free balance, worked out by the server. */
export function validateSettle(values: SettleValues): { errors: { amount?: string }; body?: Pick<SettleInput, 'amount' | 'effect'> } {
  if (values.part === 'all') return { errors: {}, body: { amount: null, effect: null } };
  if (!values.amount.trim()) return { errors: { amount: 'form.required' } };
  const amount = parseSar(values.amount);
  return amount === null ? { errors: { amount: 'error.AMOUNT' } } : { errors: {}, body: { amount, effect: values.effect } };
}

/** Codes that belong to one field of a form → the sentence under that field. */
const FIELD_ERRORS: Readonly<Record<string, string>> = {
  REQUIRED: 'form.required',
  TOO_LONG: 'form.tooLong',
  IN_THE_FUTURE: 'error.IN_THE_FUTURE',
  BEFORE_APPROVAL: 'error.BEFORE_APPROVAL',
  LENGTH: 'error.LENGTH',
  INVALID_FORMAT: 'form.invalid',
  INVALID_VALUE: 'form.invalid',
  IN_THE_PAST: 'request.error.pastMonth',
  LOCKED_MONTH: 'conflict.LOCKED_MONTH',
  ABOVE_MAX: 'error.ABOVE_MAX',
  TOO_SMALL: 'error.TOO_SMALL',
  TOO_MANY_FOR_PRINCIPAL: 'request.error.tooMany',
  ABOVE_FREE_BALANCE: 'error.ABOVE_FREE_BALANCE',
  BELOW_ONE_INSTALLMENT: 'error.BELOW_ONE_INSTALLMENT',
  NOTHING_CHANGED: 'error.NOTHING_CHANGED',
};

/** Refusals of the loan's state, not of a field → a sentence saying what happened and what to do. */
export const REFUSALS: readonly string[] = [
  'OWN_LOAN',
  'CONSENT_REQUIRED',
  'CONSENT_REFUSED',
  'STALE',
  'ALREADY_DISBURSED',
  'PAID_IN_RUN',
  'BANK_FILE_EXPORTED',
  'NO_PAYOUT_NEEDED',
  'NOT_APPROVED',
  'APPROVED_REQUEST_OPEN',
  'NOT_AWAITING_PAYOUT',
  'NOT_ACTIVE',
  'NOT_DISBURSED',
  'NOT_REPAYING',
  'PENDING_REQUEST',
  'NOT_OPEN',
  'UNKNOWN',
  'IN_PAYROLL',
  'POSTPONE_LIMIT',
  'AFTER_EXIT',
  'NOTHING_TO_SETTLE',
  'NOTHING_TO_RESCHEDULE',
  'NOTHING_TO_FORGIVE',
  'TOO_MANY_CHANGES',
  // One month of the plan (T-0279).
  'MONTH_CLOSED',
  'MONTH_PASSED',
  'MONTH_HAS_INSTALLMENT',
  'MONTH_SKIPPED',
  'LAST_INSTALLMENT',
  'LAST_INSTALLMENT_TOO_SMALL',
  'ZERO_IS_SKIP',
  'ABOVE_BALANCE',
  'ALREADY_UNDONE',
  'UNDO_LATER_FIRST',
  'UNDO_TOO_LATE',
  // An addition to the guarantors or the description.
  'LOAN_CLOSED',
  'ALREADY_ADDED',
];

/** The same code means something else on these fields: the request or the payout record, not the schedule. */
export const ABOUT: Readonly<Record<string, string>> = {
  // A payment answers a request that is not approved any more.
  'change_request_id NOT_APPROVED': 'refused.REQUEST_NOT_APPROVED',
  'status NOT_OPEN': 'refused.REQUEST_ENDED',
  // The run that pays the loan out, not one that deducts an installment.
  'status IN_PAYROLL': 'refused.PAYOUT_IN_PAYROLL',
  'payout_way NOT_ALLOWED': 'refused.WAY_NOT_ALLOWED',
  'loan_id TOO_MANY': 'refused.TOO_MANY_ADDITIONS',
  'corrections_seen STALE': 'refused.CORRECTED_MEANWHILE',
  'corrections_seen TOO_MANY': 'refused.TOO_MANY_CORRECTIONS',
  // One month of the plan, not several chosen installments: the run that holds it was sent.
  'installment_seq NOT_OPEN': 'refused.MONTH_NOT_OPEN',
  'installment_seq IN_PAYROLL': 'refused.MONTH_CLOSED',
  'amount NOTHING_CHANGED': 'refused.SAME_AMOUNT',
  'amount OUT_OF_RANGE': 'refused.AMOUNT_RANGE',
};

/** An approved early payment stands before both a payment and a forgiving: what is to be done about it is not the same. */
export const beforeForgiving = (refused: string | null): string | null => (refused === 'refused.APPROVED_REQUEST_OPEN' ? `${refused}_FORGIVE` : refused);

/** `month` MONTH_CLOSED says more where it is about an installment that a sent run left over, not about a chosen month. */
export const closedFor = (refused: string | null, action: 'SETTLE' | 'POSTPONE'): string | null => (refused === 'refused.MONTH_CLOSED' ? `${refused}_${action}` : refused);

/** The sentence for a refused action; null = no known code (the general failure message is shown). */
export function refusalKey(failure: Pick<ApiFailure, 'details'>): string | null {
  for (const { field, code } of failure.details) {
    const about = ABOUT[`${field} ${code}`];
    if (about) return about;
  }
  const known = failure.details.find((detail) => REFUSALS.includes(detail.code));
  return known ? `refused.${known.code}` : payrollConflictKey(failure);
}

/** Known codes on the form's own fields → its field errors (empty = not about a field). */
export function fieldErrors<F extends string>(failure: Pick<ApiFailure, 'details'>, fields: readonly F[]): Partial<Record<F, string>> {
  const errors: Partial<Record<F, string>> = {};
  for (const detail of failure.details) {
    const field = fields.find((name) => name === detail.field);
    const text = field === 'intended_on' && detail.code === 'IN_THE_PAST' ? 'error.DAY_PAST' : FIELD_ERRORS[detail.code];
    if (field && text) errors[field] = text;
  }
  return errors;
}

/** Basis points → the number of a percentage, as text: 1234 → "12.34". */
export const percentOf = (bp: number | null): string => String((bp ?? 0) / 100);

/** The refusal while the employee's consent to the deduction is missing (T-0228): a signed paper helps. After his no it does not. */
export const CONSENT_MISSING = 'refused.CONSENT_REQUIRED';

/** The first of `codes` the server refused with. */
export const refusedWith = <C extends string>(failure: Pick<ApiFailure, 'details'>, codes: readonly C[]): C | null =>
  codes.find((code) => failure.details.some((detail) => detail.code === code)) ?? null;
