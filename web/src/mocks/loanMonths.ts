import type { Schemas } from '@datropix/api-client';
import { monthOf } from '@/modules/leave/leaveModel';
import type { Loan, LoanInstallment } from '@/modules/loans/loanTypes';
import { type LoanChange, type Plan, applyChange, planOf } from '@/modules/payroll/run/loans/loanPlan';
import { consentCheck, stops } from './loansConsent';
import { type LoansDb, loanUuid } from './loansHandlers';
import { Refusal, record } from './loansRules';

/**
 * One month of a loan (T-0279): skip it, take the skip back, change its amount, after `crates/loans/src/month_changes.rs`. The
 * plan itself is the one of the page (`loanPlan.ts`, tested with the server's cases); what only the server knows stands here:
 * the runs, the version, the employee's consent, who did it.
 */

/** What the payroll mock tells the loans (`runLoans.ts`); without it no run closes a month. */
export interface LoanRuns {
  /** The run was sent, approved or locked. */
  closed(runId: string): boolean;
  /** A bank file of it was exported, also when it was reopened since. */
  bankFile?(runId: string): boolean;
  /** Such a run pays the employee in this month. */
  closedIn(employeeId: string, month: string): boolean;
  /** Runs that are only calculated ask for a new calculation. */
  recalculate(runIds: ReadonlySet<string>): void;
  /** The open runs of the employee, from this month on. */
  openFrom(employeeId: string, month: string): string[];
}

type Input = Schemas['SkipLoanMonthInput'] | Schemas['UndoLoanSkipInput'] | Schemas['ChangeLoanMonthAmountInput'];

const invalid = (field: string, code: string) => new Refusal(400, [{ field, code }]);
const conflict = (field: string, code: string) => new Refusal(409, [{ field, code }]);
const now = () => new Date().toISOString();

/** The signed-in person as the server names him. */
export function loanActor(db: LoansDb): Schemas['EmployeeRef'] | null {
  const me = db.people.employees.find(({ id }) => id === db.meEmployeeId);
  return me ? { id: me.id, employee_code: me.employee_code, full_name_ar: me.full_name_ar, full_name_en: me.full_name_en } : null;
}

const FIELD: Readonly<Record<string, string>> = { UNDO_LATER_FIRST: 'skip_id', UNDO_TOO_LATE: 'skip_id', LAST_INSTALLMENT_TOO_SMALL: 'amount', ZERO_IS_SKIP: 'amount', NOTHING_CHANGED: 'amount', ABOVE_BALANCE: 'amount', OUT_OF_RANGE: 'amount' };
const WRONG: readonly string[] = ['ZERO_IS_SKIP', 'NOTHING_CHANGED', 'ABOVE_BALANCE', 'OUT_OF_RANGE'];

/** The month a skip gives back, as the server sees it now: null = it can come back. */
function undoProblem(db: LoansDb, loan: Loan, skip: Schemas['LoanSkippedMonth'], plan: Plan): { field: string; code: string } | null {
  const undone = applyChange(plan, { id: '', kind: 'undo', month: skip.month, skipId: skip.id });
  if (!undone.ok) return { field: 'skip_id', code: undone.code };
  if (skip.month < monthOf(db.today)) return { field: 'month', code: 'MONTH_PASSED' };
  if (db.runs?.closedIn(loan.employee_id, skip.month)) return { field: 'month', code: 'MONTH_CLOSED' };
  return null;
}

/** What every read of the loan says about its skips. */
export function refreshSkips(db: LoansDb, loan: Loan) {
  if (!loan.skipped_months?.length) return;
  const plan = planOf(loan);
  for (const skip of loan.skipped_months) skip.can_undo = loan.stage === 'REPAYING' && loan.employee_id !== db.meEmployeeId && undoProblem(db, loan, skip, plan) === null;
}

export function changeMonth(db: LoansDb, loan: Loan, kind: LoanChange['kind'], input: Input, skipId: string) {
  const reason = input.reason?.trim() || null;
  if ((reason ?? '').length > 300) throw invalid('reason', 'TOO_LONG');
  if (loan.employee_id === db.meEmployeeId) throw invalid('loan_id', 'OWN_LOAN');
  if (loan.stage !== 'REPAYING') throw conflict('status', loan.stage === 'AWAITING_PAYOUT' ? 'NOT_DISBURSED' : 'NOT_ACTIVE');
  if (loan.schedule_version !== input.schedule_version) throw conflict('schedule_version', 'STALE');
  const plan = planOf(loan);
  const seq = 'installment_seq' in input ? input.installment_seq : 0;
  const row = loan.installments.find((item) => item.seq === seq);
  const undone = loan.skipped_months?.find(({ id }) => id === skipId);
  if (kind === 'undo') {
    if (!undone) throw conflict('skip_id', 'ALREADY_UNDONE');
    const problem = undoProblem(db, loan, undone, plan);
    if (problem) throw new Refusal(409, [problem]);
  } else {
    if (row?.status !== 'SCHEDULED') throw conflict('installment_seq', 'NOT_OPEN');
    if (row.payroll_run_id && db.runs?.closed(row.payroll_run_id)) throw conflict('installment_seq', 'IN_PAYROLL');
    if (db.runs?.closedIn(loan.employee_id, row.due_month)) throw conflict('month', 'MONTH_CLOSED');
  }
  const id = loanUuid('a5000000', ++db.seq);
  const month = undone?.month ?? row!.due_month;
  const change: LoanChange = kind === 'skip' ? { id, kind, month, row: String(seq) } : kind === 'undo' ? { id, kind, month, skipId } : { id, kind, month, row: String(seq), amount: 'amount' in input ? input.amount : 0 };
  const result = applyChange(plan, change);
  if (!result.ok) throw WRONG.includes(result.code) ? invalid('amount', result.code) : conflict(FIELD[result.code] ?? 'installment_seq', result.code);
  const written = result.plan.open.filter((one) => one.seq === null);
  if (written.some((one) => db.runs?.closedIn(loan.employee_id, one.month))) throw conflict('month', 'MONTH_CLOSED');
  const after = result.plan.open.map((one) => ({ due_month: one.month, amount: one.amount }));
  const [before, then] = [consentCheck(db, loan), consentCheck(db, loan, after)];
  if (stops(then) && (then?.together ?? 0) > (before?.together ?? 0)) throw conflict('consent', 'CONSENT_REQUIRED');

  const kept = new Set(result.plan.open.map((one) => one.seq));
  const gone = loan.installments.filter((item) => item.status === 'SCHEDULED' && !kept.has(item.seq));
  const runs = new Set(gone.flatMap((item) => (item.payroll_run_id ? [item.payroll_run_id] : [])));
  const from = [...gone.map((item) => item.due_month), ...written.map((one) => one.month)].sort()[0]!;
  for (const run of db.runs?.openFrom(loan.employee_id, from) ?? []) runs.add(run);
  for (const item of gone) Object.assign(item, { status: 'CANCELLED', state: 'RESCHEDULED', closed_at: now(), payroll_run_id: null });
  loan.schedule_version += 1;
  let next = Math.max(...loan.installments.map((item) => item.seq));
  const back = skipId ? (db.skipSources.get(skipId) ?? null) : null;
  for (const one of written) {
    // The returned month belongs again to the skip it had been added for.
    const skip = kind === 'undo' && one.month === month ? back : one.skip;
    const item: LoanInstallment = { seq: ++next, due_month: one.month, amount: one.amount, status: 'SCHEDULED', state: 'SCHEDULED', payroll_run_id: null, closed_at: null, postponed_from_month: null, schedule_version: loan.schedule_version };
    loan.installments.push(skip ? { ...item, added_by_skip_id: skip } : item);
  }
  const actor = loanActor(db);
  if (kind === 'skip') {
    db.skipSources.set(id, row!.added_by_skip_id ?? null);
    loan.skipped_months = [...(loan.skipped_months ?? []), { id, month, skipped_amount: row!.amount, counted: false, can_undo: true, skipped_at: now(), skipped_by: actor }].sort((a, b) => a.month.localeCompare(b.month));
  } else if (undone) loan.skipped_months = loan.skipped_months!.filter((one) => one !== undone);
  const added = kind === 'undo' ? plan.open.find((one) => one.skip === skipId)?.month : kind === 'skip' ? written.find((one) => one.skip === id)?.month : plan.open.at(-1)!.month;
  const event = { skip: 'MONTH_SKIPPED', undo: 'SKIP_UNDONE', amount: 'AMOUNT_CHANGED' }[kind] as Schemas['LoanEventKind'];
  record(db, loan, event, {
    month,
    to_month: added ?? null,
    amount: kind === 'undo' ? undone!.skipped_amount : kind === 'skip' ? row!.amount : (change as { amount: number }).amount,
    ...(kind === 'amount' ? { amount_before: row!.amount } : {}),
    reason,
    actor,
  });
  loan.last_month_change = { kind: event, month, at: now(), by: actor };
  db.runs?.recalculate(runs);
}
