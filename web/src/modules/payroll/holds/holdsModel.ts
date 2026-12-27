import type { Schemas } from '@datropix/api-client';
import type { ApiFailure } from '@/lib/apiResult';
import { toLatinDigits } from '@/lib/digits';
import { PERMISSION, type Permissions } from '@/lib/permissions';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { PAYROLL_PATHS } from '../paths';
import { parseSar } from '../payrollModel';

// Court-order salary holds and the people a run leaves out (T-0244 S7). Every rule here repeats the server's
// (`backend/crates/payroll/src/holds.rs`, `exclusions.rs`): the screen checks first so a form is not sent in vain,
// the server decides.

export type SalaryHold = Schemas['SalaryHold'];
export type SalaryHoldInput = Schemas['SalaryHoldInput'];
export type SalaryHoldReleaseInput = Schemas['SalaryHoldReleaseInput'];
export type SalaryHoldRelease = Schemas['SalaryHoldRelease'];
export type SalaryHoldMonth = Schemas['SalaryHoldMonth'];
export type DebtKind = Schemas['SalaryHoldDebtKind'];
export type RunExclusions = Schemas['PayrollRunExclusions'];
export type ExclusionReason = Schemas['PayrollExclusionReason'];
export type ExcludedPerson = Schemas['PayrollExcludedPerson'];

/** The server's order of the reasons (SALARY_HELD first). */
export const EXCLUSION_REASONS: readonly ExclusionReason[] = ['SALARY_HELD', 'NO_CONTRACT', 'CONTRACT_ENDED', 'NET_ZERO', 'NET_NEGATIVE'];
export const DEBT_KINDS: readonly DebtKind[] = ['NAFAQA', 'OTHER'];

/** The warning when less than the order asks fits in the month. */
export const HOLD_LIMITED = 'SALARY_HOLD_LIMITED';

export const REFERENCE_MAX = 120;
export const REASON = { min: 10, max: 300 } as const;
const WHOLE_BP = 10_000;

// --- the hold form -----------------------------------------------------------------------------------

export interface HoldValues {
  reference: string;
  debt_kind: DebtKind | '';
  /** `YYYY-MM`. */
  from_month: string;
  unit: 'SHARE' | 'AMOUNT';
  share: string;
  amount: string;
  reason: string;
}
export type HoldErrors = Partial<Record<keyof HoldValues, string>>;

export const emptyHold = (month: string): HoldValues => ({ reference: '', debt_kind: '', from_month: month, unit: 'SHARE', share: '', amount: '', reason: '' });

/** "25" or "33.33" (% of the wage due) → basis points 1–10000; null otherwise. */
export function parseHoldShare(text: string): number | null {
  const match = /^(\d{1,3})(?:[.٫](\d{1,2}))?$/.exec(toLatinDigits(text).replace(/[%٪\s]/g, ''));
  if (!match) return null;
  const bp = Number(match[1]) * 100 + Number((match[2] ?? '').padEnd(2, '0'));
  return bp >= 1 && bp <= WHOLE_BP ? bp : null;
}

const MONTH = /^\d{4}-(0[1-9]|1[0-2])$/;
const length = (text: string) => [...text].length;

function checkReason(reason: string): string | null {
  const count = length(reason.trim());
  return count === 0 ? 'form.required' : count < REASON.min || count > REASON.max ? 'holds.error.reasonLength' : null;
}

function checkReference(reference: string): string | null {
  const trimmed = reference.trim();
  return !trimmed ? 'form.required' : length(trimmed) > REFERENCE_MAX ? 'holds.error.referenceTooLong' : null;
}

export function validateHold(values: HoldValues): { errors: HoldErrors; body?: SalaryHoldInput } {
  const errors: HoldErrors = {};
  const reference = checkReference(values.reference);
  if (reference) errors.reference = reference;
  if (!values.debt_kind) errors.debt_kind = 'holds.error.debtKind';
  if (!values.from_month) errors.from_month = 'form.required';
  else if (!MONTH.test(values.from_month)) errors.from_month = 'holds.error.month';
  const share = values.unit === 'SHARE' ? parseHoldShare(values.share) : null;
  const amount = values.unit === 'AMOUNT' ? parseSar(values.amount) : null;
  if (values.unit === 'SHARE' && share === null) errors.share = values.share.trim() ? 'holds.error.share' : 'form.required';
  if (values.unit === 'AMOUNT' && amount === null) errors.amount = values.amount.trim() ? 'form.amount' : 'form.required';
  const reason = checkReason(values.reason);
  if (reason) errors.reason = reason;
  if (Object.keys(errors).length > 0 || !values.debt_kind) return { errors };
  return {
    errors,
    body: {
      reason_code: 'COURT_ORDER',
      document_reference: values.reference.trim(),
      debt_kind: values.debt_kind,
      from_month: values.from_month,
      ...(values.unit === 'SHARE' ? { share_bp: share } : { month_amount: amount }),
      reason: values.reason.trim(),
    },
  };
}

/** What the server refuses: under its field, or `whole` = about the person or the month (a sentence above the form). */
export function holdServerErrors(failure: Pick<ApiFailure, 'code' | 'details'>): { errors: HoldErrors; whole: string | null } {
  const errors: HoldErrors = {};
  let whole: string | null = failure.code === 'NOT_FOUND' ? 'holds.error.employeeNotFound' : null;
  for (const { field, code } of failure.details) {
    if (code === 'OWN_PAYSLIP') whole = 'holds.error.own';
    else if (code === 'ALREADY_HELD') whole = 'holds.error.alreadyHeld';
    else if (code === 'MONTH_SENT') errors.from_month = 'holds.error.monthSent';
    else if (field === 'from_month') errors.from_month = 'holds.error.month';
    else if (field === 'document_reference') errors.reference = code === 'TOO_LONG' ? 'holds.error.referenceTooLong' : 'form.required';
    else if (field === 'share_bp') errors.share = 'holds.error.share';
    else if (field === 'month_amount') errors.amount = code === 'ONE_OF_TWO' ? 'holds.error.oneOfTwo' : 'holds.error.amountRange';
    else if (field === 'reason') errors.reason = 'holds.error.reasonLength';
    else if (field === 'debt_kind') errors.debt_kind = 'holds.error.debtKind';
  }
  return { errors, whole };
}

// --- the release ------------------------------------------------------------------------------------

export type ReleaseMode = 'STOP' | 'GIVE_BACK';

export interface ReleaseValues {
  mode: ReleaseMode;
  cancel_reference: string;
  reason: string;
}
export type ReleaseErrors = Partial<Record<keyof ReleaseValues, string>>;

export const EMPTY_RELEASE: ReleaseValues = { mode: 'STOP', cancel_reference: '', reason: '' };

/** A plain release never sends a cancel reference (the server refuses it: NOT_ALLOWED). */
export function validateRelease(values: ReleaseValues): { errors: ReleaseErrors; body?: SalaryHoldReleaseInput } {
  const errors: ReleaseErrors = {};
  const giveBack = values.mode === 'GIVE_BACK';
  if (giveBack) {
    const reference = checkReference(values.cancel_reference);
    if (reference) errors.cancel_reference = reference;
  }
  const reason = checkReason(values.reason);
  if (reason) errors.reason = reason;
  if (Object.keys(errors).length > 0) return { errors };
  return {
    errors,
    body: giveBack
      ? { reason: values.reason.trim(), give_back: true, cancel_reference: values.cancel_reference.trim() }
      : { reason: values.reason.trim(), give_back: false },
  };
}

export function releaseServerErrors(failure: Pick<ApiFailure, 'code' | 'details'>): { errors: ReleaseErrors; whole: string | null } {
  const errors: ReleaseErrors = {};
  let whole: string | null = failure.code === 'NOT_FOUND' ? 'holds.error.holdNotFound' : null;
  for (const { field, code } of failure.details) {
    if (code === 'OWN_PAYSLIP') whole = 'holds.error.ownRelease';
    else if (code === 'ALREADY_RELEASED') whole = 'holds.error.alreadyReleased';
    else if (code === 'HELD_RUN_SENT') whole = 'holds.error.heldRunSent';
    else if (code === 'TOO_MANY_CORRECTIONS') whole = 'holds.error.tooManyCorrections';
    else if (field === 'cancel_reference') errors.cancel_reference = code === 'TOO_LONG' ? 'holds.error.referenceTooLong' : code === 'NOT_ALLOWED' ? 'holds.error.cancelNotAllowed' : 'form.required';
    else if (field === 'reason') errors.reason = 'holds.error.reasonLength';
  }
  return { errors, whole };
}

// --- what a release would do: the server's preview (u811-16) -------------------------------------------

export type SalaryHoldReleasePreview = Schemas['SalaryHoldReleasePreview'];

export type ReleaseBlockCode = Schemas['SalaryHoldReleaseBlockCode'];

/**
 * The sentence of a preview's `blocked_by`, by its code (the 409 the release would answer). HELD_RUN_SENT: lock that
 * run first. TOO_MANY_CORRECTIONS: that payslip takes no more corrections; support resolves it. A code this screen
 * does not know yet gets a general sentence, never another code's advice (u859-3).
 */
export function releaseBlockedKey(code: string): string {
  switch (code) {
    case 'HELD_RUN_SENT':
      return 'holds.release.blocked';
    case 'TOO_MANY_CORRECTIONS':
      return 'holds.release.blockedCorrections';
    default:
      return 'holds.release.blockedOther';
  }
}

export const totalOf = (months: ReadonlyArray<{ amount: number }>): number => months.reduce((sum, one) => sum + one.amount, 0);

// --- left-out people --------------------------------------------------------------------------------

/** Where a left-out person is put right, and the key of its words (`exclusions.fix.*`); null = no way in. */
export interface ExclusionFix {
  href: string;
  label: 'hold' | 'contract' | 'payslip';
}

export function exclusionFixOf(reason: ExclusionReason, employeeId: string, runId: string, { can }: Pick<Permissions, 'can'>): ExclusionFix | null {
  switch (reason) {
    case 'SALARY_HELD':
      // The hold is in his file, Pay tab (it needs the employee file to open).
      return can(PERMISSION.employeeRead) ? { href: PEOPLE_PATHS.employeePay(employeeId), label: 'hold' } : null;
    case 'NO_CONTRACT':
    case 'CONTRACT_ENDED':
      return can(PERMISSION.employeeRead) ? { href: PEOPLE_PATHS.employeeContract(employeeId), label: 'contract' } : null;
    case 'NET_ZERO':
    case 'NET_NEGATIVE':
      // His payslip in this run lists every deduction; the reader of the run may open it.
      return { href: PAYROLL_PATHS.payslip(runId, employeeId), label: 'payslip' };
    default:
      return null;
  }
}

/** What the page shows instead of the list; `hidden` = the reader may not see it (403). */
export type ExclusionsProblem = 'hidden' | 'notFound' | 'notCalculated' | 'failed';

export function exclusionsProblemOf(failure: ApiFailure): ExclusionsProblem {
  if (failure.kind === 'denied') return 'hidden';
  if (failure.code === 'NOT_FOUND') return 'notFound';
  if (failure.details.some((detail) => detail.code === 'NOT_CALCULATED')) return 'notCalculated';
  return 'failed';
}
