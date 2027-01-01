import type { PayrollRun, PayslipSource } from '@/modules/payroll/payrollTypes';
import type { LoansDb } from './loansHandlers';
import { refresh } from './loansRules';
import type { PayrollDb } from './payrollHandlers';

/** The installments a run holds (T-0279), between the payroll mock and the loans mock: as `crates/loans/src/payroll.rs`. */
export interface RunLoans {
  /** Everything due up to the month of the run, and what it held before; a line per kind of loan, a source per installment. */
  take(run: PayrollRun, employeeId: string): PayslipSource[];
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
    free(runId) {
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
