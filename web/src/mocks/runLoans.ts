import type { Schemas } from '@datropix/api-client';
import type { PayLine, PayrollRun, PayslipSource } from '@/modules/payroll/payrollTypes';
import { consentCheck, stops } from './loansConsent';
import type { LoansDb } from './loansHandlers';
import { paidWithRun, refresh, unpaidWithRun } from './loansRules';
import type { PayrollDb } from './payrollHandlers';

/** The installments a run holds (T-0279), between the payroll mock and the loans mock: as `crates/loans/src/payroll.rs`. */
export interface RunLoans {
  /** Everything due up to the month of the run, and what it held before; a line per kind of loan, a source per installment. */
  take(run: PayrollRun, employeeId: string): PayslipSource[];
  /** The loans the run pays to him (`run_payout.rs`), after everything else: a line and a source for each; `waits` = one is left out. */
  payOut(run: PayrollRun, employeeId: string, gets: boolean): { lines: PayLine[]; sources: PayslipSource[]; waits: boolean };
  /** How many loans the run carries and nobody was paid yet. */
  payouts(runId: string): number;
  /** The payment of his salary is recorded: the loans on it are paid out. */
  paid(run: PayrollRun, employeeId: string, payment: Pick<Schemas['DisburseInput'], 'paid_on' | 'method' | 'reference'>): void;
  /** It may not be taken back: a loan on it is being repaid (LOAN_REPAID). */
  repaid(run: PayrollRun, employeeId: string): boolean;
  /** It is taken back: the loans on it wait again. */
  unpaid(run: PayrollRun, employeeId: string): void;
  /** The run was deleted: its installments are free. */
  free(runId: string): void;
  /** The run was locked: its installments are deducted. */
  deduct(run: PayrollRun): void;
}

const TYPE = { LOAN: { kind: 'LOAN', name_ar: 'سلفة', name_en: 'Loan' }, ADVANCE: { kind: 'ADVANCE', name_ar: 'سلفة على الراتب', name_en: 'Salary advance' } } as const;
const CODE = { LOAN: 'LOAN_INSTALLMENT', ADVANCE: 'ADVANCE_RECOVERY' } as const;

export function linkRunLoans(payroll: PayrollDb, loans: LoansDb): void {
  const isClosed = (run: PayrollRun) => ['REVIEWED', 'APPROVED', 'LOCKED'].includes(run.status);
  const pays = (run: PayrollRun, employeeId: string) => payroll.people.employees.find(({ id }) => id === employeeId)?.legal_entity_id === run.legal_entity_id && !run.is_trial;
  const held = (runId: string) => loans.loans.flatMap((loan) => loan.installments.filter((item) => item.status === 'SCHEDULED' && item.payroll_run_id === runId).map((item) => ({ loan, item })));
  const carried = (runId: string, employeeId?: string) => loans.loans.filter((loan) => loan.payout_run_id === runId && (!employeeId || loan.employee_id === employeeId));
  loans.runs = {
    closed: (runId) => payroll.runs.some((run) => run.id === runId && isClosed(run)),
    closedIn: (employeeId, month) => payroll.runs.some((run) => run.month === month && pays(run, employeeId) && isClosed(run)),
    openFrom: (employeeId, month) => payroll.runs.filter((run) => run.month >= month && pays(run, employeeId) && !isClosed(run)).map(({ id }) => id),
    recalculate: (runIds) => {
      for (const run of payroll.runs) if (runIds.has(run.id) && run.status === 'CALCULATED') run.needs_recalculation = true;
    },
  };
  payroll.loans = {
    take(run, employeeId) {
      const mine = loans.loans.filter((loan) => loan.employee_id === employeeId && loan.stage === 'REPAYING');
      return mine.flatMap((loan) => {
        const due = loan.installments.filter((item) => item.status === 'SCHEDULED' && item.due_month <= run.month && (item.payroll_run_id === null || item.payroll_run_id === run.id));
        // A trial takes nothing out of the loans.
        if (!run.is_trial) for (const item of due) item.payroll_run_id = run.id;
        refresh(loans, loan);
        return due.map((item): PayslipSource => ({ code: CODE[loan.kind], record_kind: 'LOAN', record_id: loan.id, amount: item.amount, loan_type: TYPE[loan.kind] }));
      });
    },
    payOut(run, employeeId, gets) {
      const waiting = loans.loans.filter((loan) => loan.employee_id === employeeId && loan.stage === 'AWAITING_PAYOUT' && loan.payout_way === 'IN_RUN' && (loan.payout_run_id === run.id || (!loan.payout_run_id && !isClosed(run))));
      const paid = waiting.filter((loan) => gets && !stops(consentCheck(loans, loan)));
      if (!run.is_trial) for (const loan of waiting) loan.payout_run_id = paid.includes(loan) ? run.id : null;
      const named = paid.map((loan) => ({ loan, name_ar: loan.loan_type?.name_ar ?? TYPE[loan.kind].name_ar, name_en: loan.loan_type?.name_en ?? TYPE[loan.kind].name_en }));
      return {
        lines: named.map(({ loan, name_ar, name_en }): PayLine => ({ code: 'LOAN_PAYOUT', kind: 'EARNING', name_ar: `صرف ${name_ar}`, name_en: `${name_en} paid out`, amount: loan.principal, quantity: null, unit: null, rate_bp: null })),
        sources: named.map(({ loan, name_ar, name_en }): PayslipSource => ({ code: 'LOAN_PAYOUT', record_kind: 'LOAN', record_id: loan.id, amount: loan.principal, loan_type: { kind: loan.kind, name_ar, name_en } })),
        waits: paid.length < waiting.length,
      };
    },
    payouts: (runId) => carried(runId).filter((loan) => !loan.disbursement).length,
    paid(run, employeeId, payment) {
      for (const loan of carried(run.id, employeeId)) if (!loan.disbursement) paidWithRun(loans, loan, run.month, payment);
    },
    repaid: (run, employeeId) =>
      carried(run.id, employeeId).some((loan) => loan.disbursement && (loan.stage !== 'REPAYING' || loan.installments.some((item) => item.status === 'DEDUCTED' || item.status === 'SETTLED' || (item.payroll_run_id && loans.runs!.closed(item.payroll_run_id))))),
    unpaid(run, employeeId) {
      for (const loan of carried(run.id, employeeId)) if (loan.disbursement) unpaidWithRun(loans, loan, run.month);
    },
    free(runId) {
      for (const loan of carried(runId)) if (!loan.disbursement) loan.payout_run_id = null;
      for (const { loan, item } of held(runId)) {
        item.payroll_run_id = null;
        refresh(loans, loan);
      }
    },
    deduct(run) {
      for (const { loan, item } of held(run.id)) {
        Object.assign(item, { status: 'DEDUCTED', closed_at: run.locked_at });
        refresh(loans, loan);
      }
    },
  };
}
