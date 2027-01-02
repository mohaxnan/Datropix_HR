import type { Schemas } from '@datropix/api-client';
import type { ApiFailure } from '@/lib/apiResult';
import type { Settlement } from '../eosTypes';

// The salary up to the last working day in the settlement (T-0290 S-F1): each month no payroll run has paid, calculated as a run does it.
// Which months, how much and what blocks is the server's (`payroll/src/last_salary.rs`).

export type SalaryMonth = Schemas['SettlementSalaryMonth'];
export type SalaryMonthInput = Schemas['SettlementSalaryMonthInput'];
export type SalaryDecision = Schemas['SettlementSalaryDecision'];

export const SALARY_REASON_MIN = 10;
export const SALARY_REASON_MAX = 300;
/** Each is said on the card of the salary: about one month, or above them. */
export const SALARY_WARNINGS: readonly string[] = ['SALARY_IN_SENT_RUN', 'SALARY_NOT_CALCULATED', 'SALARY_PAID_TOO_LONG', 'SALARY_SENT_RUN_TOO_LONG', 'SALARY_CHANGED', 'SALARY_PART_BY_HAND', 'SALARY_DEDUCTIONS_LEFT', 'SALARY_BANK_FILE_EXPORTED', 'SALARY_RUN_CLOSED'];

export const salaryOf = (s: Settlement): SalaryMonth[] => s.salary_months ?? [];

/**
 * What the settlement does with a month. `HERE`: it is in the net. `STUCK`: it should be, and cannot be calculated; the settlement is not sent
 * so. `SKIPPED`: its run was skipped and nobody chose. `RUN`, `SENT_TOO_LONG` (a sent run goes past his last day) and `TOO_LONG` (a locked one did)
 * are only said.
 */
export type SalaryStand = 'HERE' | 'STUCK' | 'LEFT_OUT' | 'SKIPPED' | 'RUN' | 'SENT_TOO_LONG' | 'TOO_LONG';
export function standOf({ state, decision, counts }: SalaryMonth): SalaryStand {
  if (state === 'RUN_NOT_LOCKED') return 'RUN';
  if (state === 'PAID_TOO_LONG') return 'TOO_LONG';
  if (state === 'SENT_RUN_TOO_LONG') return 'SENT_TOO_LONG';
  if (decision === 'LEAVE_OUT') return 'LEFT_OUT';
  if (counts) return 'HERE';
  return state === 'SKIPPED' && decision === null ? 'SKIPPED' : 'STUCK';
}
/** The run of a month closed after the settlement was sent: what was calculated then may be out of date. Nothing of it matters once it is cancelled. */
export const ranMeanwhile = (s: Pick<Settlement, 'status' | 'warnings'>): boolean => s.status !== 'CANCELLED' && s.warnings.includes('SALARY_RUN_CLOSED');
/** What becomes of a month that is left out: no run can take it any more when its run closed without him. */
export const whyLeftOut = ({ problem }: Pick<SalaryMonth, 'problem'>) => (problem === 'RUN_CLOSED' ? 'salary.leftOutClosed' : 'salary.why.LEFT_OUT');
/** Nothing was taken from attendance: nobody had confirmed the days, or the sheet was dismissed then and is asked for again (T-0326). */
const WITHOUT_SHEET: ReadonlySet<string> = new Set(['NOT_REVIEWED', 'LEFT_OUT']);

/**
 * The month of his last day was calculated before the attendance sheet of this settlement was confirmed: it still counts nothing for attendance,
 * and the next calculation takes those days. An earlier month may rightly stay so, its days are not on that sheet.
 */
export function sheetNotCounted(s: Settlement): SalaryMonth | null {
  const sheet = s.attendance_sheet;
  if (s.status !== 'DRAFT' || sheet?.state !== 'CONFIRMED' || sheet.changed) return null;
  return salaryOf(s).find((one) => one.counts && one.problem === null && WITHOUT_SHEET.has(one.attendance) && one.to >= s.last_working_day) ?? null;
}
export const isStuck = (s: Settlement) => salaryOf(s).some((one) => standOf(one) === 'STUCK');

/** A month that cannot be calculated can only be left out; what a run pays or paid is not decided here. */
export function decisionsFor(one: SalaryMonth): readonly SalaryDecision[] {
  const stand = standOf(one);
  return stand === 'RUN' || stand === 'TOO_LONG' || stand === 'SENT_TOO_LONG' ? [] : stand === 'STUCK' ? ['LEAVE_OUT'] : ['PAY', 'LEAVE_OUT'];
}

export type SalaryErrors = Partial<Record<'decision' | 'reason', string>>;
export function checkDecision(one: SalaryMonth, decision: SalaryDecision | '', typed: string): { errors: SalaryErrors; body: SalaryMonthInput | null } {
  const reason = typed.trim();
  const size = [...reason].length;
  if (!decision) return { errors: { decision: 'form.required' }, body: null };
  if (decision === 'LEAVE_OUT' && (size < SALARY_REASON_MIN || size > SALARY_REASON_MAX)) return { errors: { reason: size === 0 ? 'form.required' : 'salary.reasonLength' }, body: null };
  return { errors: {}, body: { decision, reason: decision === 'LEAVE_OUT' ? reason : null, seen_amount: one.amount } };
}

/** What was sent is what stands. */
export const stands = (now: Settlement, month: string, sent: SalaryMonthInput): boolean =>
  salaryOf(now).some((one) => one.month === month && decisionsFor(one).length > 0 && one.decision === sent.decision && one.reason === (sent.reason ?? null));

/** Why the salary stops sending. */
export const salaryStop = (failure: Pick<ApiFailure, 'details'>) =>
  (['SALARY_NOT_CALCULATED', 'SALARY_CHANGED'] as const).find((code) => failure.details.some((detail) => detail.field === 'salary_months' && detail.code === code)) ?? null;

/** Payroll works on a run of this employee: the same again in a moment. */
export const isPayrollBusy = (failure: Pick<ApiFailure, 'details'>): boolean => failure.details.some((detail) => detail.field === 'month' && detail.code === 'PAYROLL_BUSY');

/** The lines that make the amount; what the company pays to the insurance is none. */
export const linesOfMonth = (one: SalaryMonth) => one.lines.filter(({ kind, amount }) => kind !== 'EMPLOYER' && amount !== 0);

/** Is a sent run to pay this month? One that goes past his last day also has the days up to it, in the month he leaves: `from` is the day after it. */
export const inSentRun = (one: Pick<SalaryMonth, 'state' | 'from' | 'month'>): boolean => one.state === 'RUN_NOT_LOCKED' || (one.state === 'SENT_RUN_TOO_LONG' && one.from !== `${one.month}-01`);

/** Months the paper he signs must name, because its net is without them: a run pays them, or nobody chose. */
export const notHere = (s: Settlement): SalaryMonth[] => salaryOf(s).filter((one) => inSentRun(one) || ['LEFT_OUT', 'SKIPPED', 'STUCK'].includes(standOf(one)));
