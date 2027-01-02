import type { ApiClient } from '@datropix/api-client';
import type { ClientResult } from '@/lib/apiResult';
import type { Loan, LoanInstallment } from '@/modules/loans/loanTypes';
import { loansApi } from '@/modules/loans/loansApi';
import { carriedOf, itemKey } from '../../payrollModel';
import type { PayrollRun, Payslip } from '../../payrollTypes';
import { isLoanItem } from './loanItems';

/** Every loan of one employee, however many pages they are. */
export async function readLoans(client: ApiClient, employeeId: string): Promise<ClientResult<Loan[]>> {
  const items: Loan[] = [];
  let cursor: string | undefined;
  for (;;) {
    const page = await loansApi.list(client, { employee_id: employeeId, cursor });
    if (!page.data) return { response: page.response, error: page.error };
    items.push(...page.data.items);
    if (!page.data.page.has_more || !page.data.page.next_cursor) return { data: items, response: page.response };
    cursor = page.data.page.next_cursor;
  }
}

/** The installments this run takes from the wage, or took. */
export const inRun = (loan: Pick<Loan, 'installments'>, run: Pick<PayrollRun, 'id'>): LoanInstallment[] =>
  loan.installments.filter((item) => item.payroll_run_id === run.id && (item.status === 'SCHEDULED' || item.status === 'DEDUCTED'));

/** What one loan is in this run. */
export function loanInRun(loan: Loan, run: Pick<PayrollRun, 'id' | 'month'>) {
  const taken = inRun(loan, run);
  const open = loan.installments.filter((item) => item.status === 'SCHEDULED');
  const ofMonth = open.filter((item) => item.due_month === run.month);
  const due = ofMonth.find((item) => item.payroll_run_id === run.id) ?? ofMonth[0];
  const skipped = (loan.skipped_months ?? []).find((skip) => skip.month === run.month) ?? null;
  const monthly = taken.length > 0 ? taken.reduce((sum, item) => sum + item.amount, 0) : due ? due.amount : skipped ? 0 : (loan.next_installment?.amount ?? 0);
  return {
    monthsLeft: open.length,
    monthly,
    /** Months before this one that the run takes too. */
    late: taken.filter((item) => item.due_month < run.month).map((item) => item.due_month),
    /** The installment of this very month, while it can still be skipped. */
    due: due && (due.payroll_run_id === null || due.payroll_run_id === run.id) ? due : null,
    skipped,
  };
}

/**
 * What the half-wage limit moved from this run to a later one: nothing of the loan was taken (`all`), or not everything due
 * (`part`). The payslip says that the limit moved loan money, the loan which installments the run did not take. A trial holds
 * no installment: there the sources of the payslip say what it took (q979-1), oldest installment first and each one whole.
 * Null also when nobody knows: the run is behind the loans, or a trial finds the installments with another run, has a loan
 * deduction without its sources, or took an amount that the first installments due do not add up to (they changed since, q979-7).
 */
export function putOff(loan: Pick<Loan, 'id' | 'installments'>, run: Pick<PayrollRun, 'id' | 'month' | 'needs_recalculation' | 'is_trial'>, payslip: Pick<Payslip, 'facts' | 'lines'>): 'all' | 'part' | null {
  if (run.needs_recalculation) return null;
  if (!carriedOf(payslip).some(({ code, reason }) => reason === 'ART_93_HALF_WAGE_CAP' && isLoanItem(`DEDUCTION:${code}`))) return null;
  if (run.is_trial) {
    const due = loan.installments.filter((item) => item.due_month <= run.month && item.status === 'SCHEDULED' && item.amount > 0).sort((a, b) => a.due_month.localeCompare(b.due_month) || a.seq - b.seq);
    const sources = (payslip.facts.sources ?? []).filter(({ record_kind, code }) => record_kind === 'LOAN' && isLoanItem(`DEDUCTION:${code}`));
    if (sources.length === 0 && payslip.lines.some((line) => line.amount > 0 && isLoanItem(itemKey(line)))) return null;
    const mine = sources.filter(({ record_id }) => record_id === loan.id);
    if (due.some((item) => item.payroll_run_id !== null) || mine.some(({ amount }) => amount === null)) return null;
    let rest = mine.reduce((sum, { amount }) => sum + (amount ?? 0), 0);
    let whole = 0;
    while (rest > 0 && whole < due.length) rest -= due[whole++]!.amount;
    return rest !== 0 || whole === due.length ? null : whole > 0 ? 'part' : 'all';
  }
  const left = loan.installments.some(
    ({ due_month, status, payroll_run_id }) =>
      payroll_run_id !== run.id && ((due_month <= run.month && status === 'SCHEDULED') || (due_month === run.month && status === 'DEDUCTED')),
  );
  return left ? (inRun(loan, run).length > 0 ? 'part' : 'all') : null;
}

/** Paid to the employee with this run, or waiting for a run that pays it (T-0279 S5). */
export const paysOut = (loan: Loan, run: Pick<PayrollRun, 'id' | 'is_trial'>, payslip: Pick<Payslip, 'facts'>) =>
  inTrial(loan, run, payslip) || (loan.payout_way === 'IN_RUN' && (loan.payout_run_id === run.id || (loan.stage === 'AWAITING_PAYOUT' && !loan.payout_run_id)));

/** On the payslip of a trial run, which pays nothing: the loan itself knows nothing of it, only the sources of the payslip do. */
export const inTrial = (loan: Pick<Loan, 'id'>, run: Pick<PayrollRun, 'is_trial'>, payslip: Pick<Payslip, 'facts'>) =>
  Boolean(run.is_trial) && (payslip.facts.sources ?? []).some(({ code, record_id }) => code === 'LOAN_PAYOUT' && record_id === loan.id);

/** Repaid in this run or being repaid; the others are over, or not paid out yet. */
export const isRunning = (loan: Loan, run: Pick<PayrollRun, 'id'>) => loan.stage === 'REPAYING' || inRun(loan, run).length > 0;
export const isOver = (loan: Loan) => loan.stage === 'REPAID' || loan.stage === 'FORGIVEN';
