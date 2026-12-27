import { http, HttpResponse, type RequestHandler } from 'msw';
import type { PayrollRun } from '@/modules/payroll/payrollTypes';
import { SKIP_REASON } from '@/modules/payroll/skip/skipModel';
import type { PayrollDb } from './payrollHandlers';

/**
 * Skipping a payroll month and taking the skip back, as `backend/crates/payroll/src/month_order.rs` (T-0244 S5): the same
 * checks in the same order and the same 400 / 404 / 409 answers. Loan schedules are not modelled: the mock only frees
 * what the run held ({@link PayrollDb.held}) and drops its payslips.
 */

function error(status: number, code: string, details: Array<{ field: string; code: string }> = []) {
  return HttpResponse.json({ error: { code, message: 'mock', request_id: 'mock-request', details } }, { status });
}

const conflict = (field: string, code: string) => error(409, 'CONFLICT', [{ field, code }]);

const isOpen = (run: PayrollRun) => run.status === 'DRAFT' || run.status === 'CALCULATED';

/** The legal entity has a run of a later month. */
const laterRunOf = (db: PayrollDb, run: PayrollRun) =>
  db.runs.some((other) => other.legal_entity_id === run.legal_entity_id && other.period_start > run.period_start);

/** Marks a run SKIPPED as the server does, without the checks (for seeds and tests). */
export function skipRun(db: PayrollDb, run: PayrollRun, reason: string): void {
  Object.assign(run, {
    status: 'SKIPPED',
    skip_reason: reason,
    skipped_at: new Date().toISOString(),
    employee_count: 0,
    gross_total: 0,
    deduction_total: 0,
    net_total: 0,
    employer_contribution_total: 0,
    warning_count: 0,
    needs_recalculation: false,
    calculated_at: null,
  } satisfies Partial<PayrollRun>);
  db.payslips.delete(run.id);
  db.held?.delete(run.id);
}

export function createSkipHandlers(db: PayrollDb): RequestHandler[] {
  const findRun = (id: string) => db.runs.find((run) => run.id === id);
  return [
    http.post('*/v1/payroll/runs/:runId/skip', async ({ params, request }) => {
      const { reason = '' } = (await request.json()) as { reason?: string };
      const trimmed = reason.trim();
      const length = [...trimmed].length;
      if (length < SKIP_REASON.min || length > SKIP_REASON.max) {
        return error(400, 'VALIDATION_FAILED', [{ field: 'reason', code: 'LENGTH' }]);
      }
      const run = findRun(String(params.runId));
      if (!run) return error(404, 'NOT_FOUND');
      if (!isOpen(run)) return conflict('status', 'RUN_NOT_OPEN');
      if (run.reviewed_at || run.approval_request_id) return conflict('status', 'WAS_SENT');
      if (db.entries.some((entry) => entry.run_id === run.id)) return conflict('run', 'HAS_ENTRIES');
      if (laterRunOf(db, run)) return conflict('month', 'LATER_RUN_EXISTS');
      skipRun(db, run, trimmed);
      return HttpResponse.json(run);
    }),
    http.post('*/v1/payroll/runs/:runId/unskip', ({ params }) => {
      const run = findRun(String(params.runId));
      if (!run) return error(404, 'NOT_FOUND');
      if (run.status !== 'SKIPPED') return conflict('status', 'NOT_SKIPPED');
      if (laterRunOf(db, run)) return conflict('month', 'LATER_RUN_EXISTS');
      Object.assign(run, { status: 'DRAFT', skip_reason: null, skipped_at: null } satisfies Partial<PayrollRun>);
      return HttpResponse.json(run);
    }),
  ];
}
