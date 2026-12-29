import type { Schemas } from '@datropix/api-client';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type { PayrollRun, PayrollSkipItem, PayrollSkipItemKind, PayrollSkipItems } from '@/modules/payroll/payrollTypes';
import { SKIP_REASON } from '@/modules/payroll/skip/skipModel';
import { groupIdOfRun } from './payGroupsMock';
import type { PayrollDb } from './payrollHandlers';

/**
 * Skipping a payroll month and taking the skip back, as `backend/crates/payroll/src/month_order.rs` and `skip_items.rs`
 * (T-0244 S5 + safeguards 0105): the same checks in the same order and the same 400 / 404 / 409 answers. What a month
 * gives back is seeded per run ({@link seedSkipItems}); the mock's people with a positive gross on the run's payslips are
 * the wages due. Loan schedules are not modelled.
 */

type SeedItem = Omit<PayrollSkipItem, 'id' | 'outcome' | 'outcome_reason' | 'decided_at' | 'closable'>;

interface SkipMock {
  /** What the run's calculation holds, by run id (what a skip would give back). */
  held: Map<string, SeedItem[]>;
  /** What each skip stored, by run id. */
  stored: Map<string, PayrollSkipItem[]>;
  /** What was sent with each skip, for tests. */
  sent: Schemas['PayrollRunSkipInput'][];
  /** What was sent with each close, for tests. */
  closed: Schemas['PayrollSkipItemCloseInput'][];
}

const mocks = new WeakMap<PayrollDb, SkipMock>();

export function skipMockOf(db: PayrollDb): SkipMock {
  let mock = mocks.get(db);
  if (!mock) {
    mock = { held: new Map(), stored: new Map(), sent: [], closed: [] };
    mocks.set(db, mock);
  }
  return mock;
}

/** What a skip of this run would give back (tests and the demo). */
export function seedSkipItems(db: PayrollDb, runId: string, items: SeedItem[]): void {
  skipMockOf(db).held.set(runId, items);
}

const KINDS: readonly PayrollSkipItemKind[] = ['PENALTY', 'SUSPENSION', 'CUSTODY_CHARGE', 'ATTENDANCE_DIFFERENCE', 'LOAN_INSTALLMENT'];
const CLOSABLE: ReadonlySet<PayrollSkipItemKind> = new Set(['PENALTY', 'SUSPENSION', 'CUSTODY_CHARGE', 'LOAN_INSTALLMENT']);

function error(status: number, code: string, details: Array<{ field: string; code: string }> = []) {
  return HttpResponse.json({ error: { code, message: 'mock', request_id: 'mock-request', details } }, { status });
}

const conflict = (field: string, code: string, extra: Array<{ field: string; code: string }> = []) =>
  error(409, 'CONFLICT', [{ field, code }, ...extra]);

const isOpen = (run: PayrollRun) => run.status === 'DRAFT' || run.status === 'CALCULATED';

const reasonOk = (reason: unknown) => {
  const length = typeof reason === 'string' ? [...reason.trim()].length : 0;
  return length >= SKIP_REASON.min && length <= SKIP_REASON.max;
};

/** The pay group has a run of a later month (the runs of the entity's other groups do not count). */
const laterRunOf = (db: PayrollDb, run: PayrollRun) => {
  const group = groupIdOfRun(db, run);
  return db.runs.some((other) => groupIdOfRun(db, other) === group && other.period_start > run.period_start);
};

/** People whose month has a wage due in the run's calculation. */
const wagesDue = (db: PayrollDb, run: PayrollRun) => (db.payslips.get(run.id) ?? []).filter((slip) => slip.gross_amount > 0).length;

function listOf(run: PayrollRun, items: PayrollSkipItem[], wagesDueCount: number | null): PayrollSkipItems {
  const sorted = [...items].sort(
    (a, b) => KINDS.indexOf(a.kind) - KINDS.indexOf(b.kind) || a.employee.employee_code.localeCompare(b.employee.employee_code),
  );
  const totals = KINDS.flatMap((kind) => {
    const of = sorted.filter((item) => item.kind === kind);
    return of.length ? [{ kind, count: of.length, amount: of.reduce((sum, item) => sum + item.amount, 0) }] : [];
  });
  return {
    run_id: run.id,
    month: run.month,
    status: run.status,
    wages_due_count: wagesDueCount,
    items: sorted,
    totals,
    next_run_note: 'SKIPPED_WAGE_NOT_ADDED',
  };
}

const previewOf = (mock: SkipMock, run: PayrollRun): PayrollSkipItem[] =>
  (mock.held.get(run.id) ?? []).map((item) => ({ ...item, id: null, outcome: null, outcome_reason: null, decided_at: null, closable: false }));

/** Marks a run SKIPPED as the server does, without the checks (for seeds and tests); returns what it gave back. */
export function skipRun(db: PayrollDb, run: PayrollRun, reason: string): PayrollSkipItems {
  const mock = skipMockOf(db);
  const stored = previewOf(mock, run).map((item, index) => ({
    ...item,
    id: `95000000-0000-4000-8000-${String(++db.seq * 100 + index).padStart(12, '0')}`,
    closable: CLOSABLE.has(item.kind),
  }));
  mock.stored.set(run.id, stored);
  mock.held.delete(run.id);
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
  return listOf(run, stored, null);
}

export function createSkipHandlers(db: PayrollDb): RequestHandler[] {
  const findRun = (id: string) => db.runs.find((run) => run.id === id);
  const mock = () => skipMockOf(db);
  return [
    http.post('*/v1/payroll/runs/:runId/skip', async ({ params, request }) => {
      const body = (await request.json()) as Schemas['PayrollRunSkipInput'];
      if (!reasonOk(body.reason)) return error(400, 'VALIDATION_FAILED', [{ field: 'reason', code: 'LENGTH' }]);
      const run = findRun(String(params.runId));
      if (!run) return error(404, 'NOT_FOUND');
      if (!isOpen(run)) return conflict('status', 'RUN_NOT_OPEN');
      if (run.reviewed_at || run.approval_request_id) return conflict('status', 'WAS_SENT');
      if (db.entries.some((entry) => entry.run_id === run.id)) return conflict('run', 'HAS_ENTRIES');
      if (laterRunOf(db, run)) return conflict('month', 'LATER_RUN_EXISTS');
      const due = wagesDue(db, run);
      if (due > 0 && body.wages_paid_outside !== true) {
        return conflict('wages_paid_outside', 'WAGES_DUE_CONFIRM', [{ field: `wages_due_count:${due}`, code: 'WAGES_DUE' }]);
      }
      mock().sent.push(body);
      const released = skipRun(db, run, body.reason.trim());
      return HttpResponse.json({ run, released });
    }),
    http.get('*/v1/payroll/runs/:runId/skip-items', ({ params }) => {
      const run = findRun(String(params.runId));
      if (!run) return error(404, 'NOT_FOUND');
      if (run.status === 'SKIPPED') return HttpResponse.json(listOf(run, mock().stored.get(run.id) ?? [], null));
      if (!isOpen(run)) return conflict('status', 'RUN_NOT_OPEN');
      return HttpResponse.json(listOf(run, previewOf(mock(), run), wagesDue(db, run)));
    }),
    http.post('*/v1/payroll/runs/:runId/skip-items/:itemId/close', async ({ params, request }) => {
      const body = (await request.json()) as Schemas['PayrollSkipItemCloseInput'];
      if (!reasonOk(body.reason)) return error(400, 'VALIDATION_FAILED', [{ field: 'reason', code: 'LENGTH' }]);
      const run = findRun(String(params.runId));
      if (!run) return error(404, 'NOT_FOUND');
      if (run.status !== 'SKIPPED') return conflict('status', 'NOT_SKIPPED');
      const item = (mock().stored.get(run.id) ?? []).find(({ id }) => id === params.itemId);
      if (!item) return error(404, 'NOT_FOUND');
      if (!CLOSABLE.has(item.kind)) return conflict('kind', 'NO_ACTION');
      // A loan installment is only settled outside: that one installment (q828-9).
      if (item.kind === 'LOAN_INSTALLMENT' && body.outcome === 'CANCELLED') return conflict('outcome', 'SETTLE_ONLY');
      if (item.outcome) return conflict('outcome', 'CLOSED_ALREADY');
      mock().closed.push(body);
      Object.assign(item, { outcome: body.outcome, outcome_reason: body.reason.trim(), decided_at: new Date().toISOString(), closable: false });
      return HttpResponse.json(item);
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
