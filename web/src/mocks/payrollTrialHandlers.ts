import { http, HttpResponse, type RequestHandler } from 'msw';
import { isMonth } from '@/modules/payroll/paths';
import type { PayrollRun, PayrollRunInput } from '@/modules/payroll/payrollTypes';
import { wasLocked } from '@/modules/payroll/trial/trialModel';
import type { PayrollDb } from './payrollHandlers';

/**
 * Trial runs and the run summary PDF as `backend/crates/payroll/src/trial.rs` and `summary_pdf.rs` (T-0244 S9): the
 * same refusals on the same fields. Placed before the general payroll routes; a request none of them refuses
 * passes on to those (the resolver returns nothing).
 */

export interface TrialMock {
  /** false = the caller does not hold `payroll.run.export` (403 on the summary PDF). */
  exportAllowed: boolean;
  /** Every summary PDF given out, for tests (the server audits each one). */
  summaryPdfs: Array<{ runId: string; language: string }>;
}

const stores = new WeakMap<PayrollDb, TrialMock>();

export function trialOf(db: PayrollDb): TrialMock {
  let store = stores.get(db);
  if (!store) {
    store = { exportAllowed: true, summaryPdfs: [] };
    stores.set(db, store);
  }
  return store;
}

function error(status: number, code: string, details: Array<{ field: string; code: string }> = []) {
  return HttpResponse.json({ error: { code, message: 'mock', request_id: 'mock-request', details } }, { status });
}

/** A run of the legal entity was ever locked (LOCKED now, or reopened after a lock). */
const everLocked = (db: PayrollDb, legalEntityId: string) => db.runs.some((run) => run.legal_entity_id === legalEntityId && wasLocked(run));
const liveRunLocked = () => error(409, 'CONFLICT', [{ field: 'legal_entity_id', code: 'LIVE_RUN_LOCKED' }]);
const trialRun = () => error(409, 'CONFLICT', [{ field: 'status', code: 'TRIAL_RUN' }]);

export function createTrialHandlers(db: PayrollDb, newRun: (legalEntityId: string, month: string) => PayrollRun): RequestHandler[] {
  const find = (id: unknown) => db.runs.find((run) => run.id === String(id));
  return [
    http.post('*/v1/payroll/trial-runs', async ({ request }) => {
      const input = (await request.json()) as PayrollRunInput;
      if (!isMonth(input.month)) return error(400, 'VALIDATION_FAILED', [{ field: 'month', code: 'INVALID_FORMAT' }]);
      if (everLocked(db, input.legal_entity_id)) return liveRunLocked();
      if (db.runs.some((run) => run.legal_entity_id === input.legal_entity_id && run.month === input.month)) {
        return error(409, 'CONFLICT', [{ field: 'month', code: 'DUPLICATE' }]);
      }
      const run = { ...newRun(input.legal_entity_id, input.month), is_trial: true };
      db.runs.push(run);
      return HttpResponse.json(run, { status: 201 });
    }),
    // Calculated only while the legal entity has no locked run.
    http.post('*/v1/payroll/runs/:runId/calculate', ({ params }) => {
      const run = find(params.runId);
      return run?.is_trial && everLocked(db, run.legal_entity_id) ? liveRunLocked() : undefined;
    }),
    // No entry enters a trial run (one, bulk, Excel commit; the Excel check still runs): it would be deleted with it.
    ...['*/v1/payroll/runs/:runId/entries', '*/v1/payroll/runs/:runId/entries/bulk', '*/v1/payroll/runs/:runId/entries-excel'].map((path) =>
      http.post(path, ({ params }) => (find(params.runId)?.is_trial ? trialRun() : undefined)),
    ),
    // Never sent, so never approved, locked or paid; never skipped either.
    http.post('*/v1/payroll/runs/:runId/review', ({ params }) => (find(params.runId)?.is_trial ? trialRun() : undefined)),
    http.post('*/v1/payroll/runs/:runId/skip', ({ params }) => (find(params.runId)?.is_trial ? trialRun() : undefined)),
    // No run is locked while a trial run of its legal entity exists; the detail names the trial month.
    http.post('*/v1/payroll/runs/:runId/lock', ({ params }) => {
      const run = find(params.runId);
      const trial = run && db.runs.filter((other) => other.is_trial && other.legal_entity_id === run.legal_entity_id).sort((a, b) => a.month.localeCompare(b.month))[0];
      return trial
        ? error(409, 'CONFLICT', [
            { field: 'run', code: 'TRIAL_RUN_EXISTS' },
            { field: `trial_month:${trial.month}`, code: trial.status },
          ])
        : undefined;
    }),
    http.get('*/v1/payroll/runs/:runId/summary/pdf', ({ params, request }) => {
      const store = trialOf(db);
      if (!store.exportAllowed) return error(403, 'FORBIDDEN');
      const run = find(params.runId);
      if (!run) return error(404, 'NOT_FOUND');
      if (run.status === 'DRAFT' || !run.calculated_at) return error(409, 'CONFLICT', [{ field: 'status', code: 'NOT_CALCULATED' }]);
      const language = new URL(request.url).searchParams.get('language') ?? 'AR';
      if (language !== 'AR' && language !== 'EN') return error(400, 'VALIDATION_FAILED', [{ field: 'language', code: 'INVALID' }]);
      store.summaryPdfs.push({ runId: run.id, language });
      return new HttpResponse(new Blob(['%PDF-mock'], { type: 'application/pdf' }), { headers: { 'Content-Type': 'application/pdf' } });
    }),
  ];
}
