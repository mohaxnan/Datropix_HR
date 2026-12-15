import type { ApiFailure } from '@/lib/apiResult';
import { toLatinDigits } from '@/lib/digits';
import { shiftMonth } from '@/modules/leave/leaveModel';
import { parseSar } from '@/modules/payroll/payrollModel';
import type { LoanInput, LoanInstallment, LoanKind, LoanStatus } from './loanTypes';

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

export interface LoanFormValues {
  employee_id: string;
  kind: LoanKind;
  amount: string;
  installments: string;
  first_month: string;
  note: string;
}

export const EMPTY_LOAN_FORM: LoanFormValues = { employee_id: '', kind: 'LOAN', amount: '', installments: '', first_month: '', note: '' };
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
  const amount = values.amount.trim() ? parseSar(values.amount) : null;
  if (!values.amount.trim()) errors.amount = 'form.required';
  else if (amount === null || amount < MIN_PRINCIPAL || amount > MAX_PRINCIPAL) errors.amount = 'request.error.amount';
  const countText = installmentsText(values);
  const count = countText.trim() ? parseCount(countText) : null;
  if (!countText.trim()) errors.installments = 'form.required';
  else if (count === null || count < 1 || count > MAX_INSTALLMENTS) errors.installments = 'request.error.count';
  else if (amount !== null && amount < count) errors.installments = 'request.error.tooMany';
  if (!values.first_month) errors.first_month = 'form.required';
  else if (!MONTH.test(values.first_month)) errors.first_month = 'request.error.month';
  else if (values.first_month < currentMonth) errors.first_month = 'request.error.pastMonth';
  if (values.note.length > NOTE_MAX) errors.note = 'form.tooLong';
  if (Object.keys(errors).length > 0 || amount === null || count === null) return { errors };
  const body: LoanInput = {
    kind: values.kind,
    principal: amount,
    installment_count: count,
    first_month: values.first_month,
    note: values.note.trim() || null,
  };
  if (onBehalf) body.employee_id = values.employee_id;
  return { errors, body };
}

/** The share of the principal already repaid, 0–100 (whole percent, rounded down). */
export function repaidPercent(loan: { principal: number; repaid: number }): number {
  return loan.principal > 0 ? Math.min(100, Math.floor((loan.repaid * 100) / loan.principal)) : 0;
}

/** Early settlement is offered only on an active loan with scheduled installments left. */
export function canSettle(loan: { status: LoanStatus; installments: ReadonlyArray<{ status: string }> }): boolean {
  return loan.status === 'ACTIVE' && loan.installments.some((item) => item.status === 'SCHEDULED');
}

/** The regular installment (the first one; the last may differ by the remainder). */
export function regularInstallment(loan: { installments: ReadonlyArray<{ amount: number }> }): number {
  return loan.installments[0]?.amount ?? 0;
}

/**
 * A loan change refused by payroll (T-0164) → the loans i18n key of the sentence saying what
 * happened and what to do: PAYROLL_BUSY (a run of that month is being processed right now, try
 * again in a moment) and LOCKED_MONTH (the month's run is APPROVED or LOCKED). Null otherwise.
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
