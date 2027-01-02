import type { Schemas } from '@datropix/api-client';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type { PayrollRun, Payslip } from '@/modules/payroll/payrollTypes';
import { REOPEN_ACTION, REOPEN_BY_HAND, REOPEN_REASON, RUN_ENTITY } from '@/modules/payroll/reopen/reopenModel';
import { paidByHand } from './outsidePaymentsMock';
import type { PayrollDb } from './payrollHandlers';
import { liveTransferOf } from './transfersMock';

/**
 * Reopening a locked run as `backend/crates/payroll/src/reopen.rs` (T-0244 S2): the same checks in the same order, the
 * same 400 / 403 / 404 / 409 answers, the copies of the locked payslips (`reopened-payslips`) and the audit entry with the
 * written reason (`GET /v1/audit/events` for `payroll_run` only; every other audit read falls through).
 */

/** The payslip line codes the lock settles for good (loans, advances, penalties, refunds, custody). */
export const SETTLED_LINE_CODES: readonly string[] = [
  'LOAN_INSTALLMENT',
  'ADVANCE_RECOVERY',
  'DISCIPLINARY_DEDUCTION',
  'SUSPENSION_UNPAID',
  'DISCIPLINARY_REFUND',
  'CUSTODY_DAMAGE',
];

type Copy = Schemas['ReopenedPayslip'];
type AuditEvent = Schemas['AuditEventView'];

export interface ReopenMock {
  /** false = the caller does not hold `payroll.run.reopen` (403). */
  allowed: boolean;
  /** The locked payslips copied by each reopening, by run id. */
  copies: Map<string, Copy[]>;
  /** The audit entries of the reopenings, the latest first. */
  audit: AuditEvent[];
  /** What was sent with each reopening, for tests. */
  sent: Schemas['PayrollRunReopenInput'][];
}

export const createReopenMock = (): ReopenMock => ({ allowed: true, copies: new Map(), audit: [], sent: [] });

function error(status: number, code: string, details: Array<{ field: string; code: string }> = []) {
  return HttpResponse.json({ error: { code, message: 'mock', request_id: 'mock-request', details } }, { status });
}

const conflict = (field: string, code: string) => error(409, 'CONFLICT', [{ field, code }]);

/** As `in_the_way`: the first thing that keeps the run locked, as the `run` detail code. */
export function keptLocked(db: PayrollDb, run: PayrollRun): string | null {
  const slips = db.payslips.get(run.id) ?? [];
  // A carried salary still waiting for its later run does not count; a recorded payment does.
  const paidHere = slips.some((slip) => {
    const place = db.places.get(slip.id);
    return !!place && (place.open !== null || place.events.some(({ kind }) => kind === 'RECORDED'));
  });
  const paidWithIt = [...db.places.values()].some((place) => place.carry?.to === run.id && place.open !== null);
  if (paidHere || paidWithIt) return 'RUN_HAS_PAYMENTS';
  if (slips.some((slip) => liveTransferOf(db, slip))) return 'RUN_HAS_TRANSFER';
  if (paidByHand(db, run.id)) return 'RUN_PAID_BY_HAND';
  if (db.fixes.some((fix) => fix.run_id === run.id)) return 'RUN_HAS_CORRECTIONS';
  const laterSent = db.runs.some(
    (other) => other.legal_entity_id === run.legal_entity_id && other.period_start > run.period_start && other.reviewed_at !== null,
  );
  if (laterSent) return 'LATER_RUN_SENT';
  if (slips.some((slip) => slip.lines.some(({ code }) => SETTLED_LINE_CODES.includes(code)))) return 'RUN_SETTLED_DEDUCTIONS';
  return null;
}

/** As the server: exported after the last lock (or after the last reopening). */
const bankFileOut = (run: PayrollRun) =>
  !!run.wps_exported_at && (!run.reopened_at || Date.parse(run.wps_exported_at) > Date.parse(run.reopened_at));

function copyOf(run: PayrollRun, slip: Payslip, count: number, at: string): Copy {
  return {
    run_id: run.id,
    reopen_count: count,
    employee_id: slip.employee_id,
    employee_code: slip.employee_code,
    gross_amount: slip.gross_amount,
    deduction_amount: slip.deduction_amount,
    net_amount: slip.net_amount,
    employer_contribution: slip.employer_contribution,
    lines: slip.lines as unknown as Copy['lines'],
    approval_request_id: run.approval_request_id,
    locked_at: run.locked_at ?? at,
    copied_at: at,
  };
}

/** Reopens a locked run without any check (demo seeds and tests): what a successful POST does. */
export function reopenRun(db: PayrollDb, run: PayrollRun, reason: string, bankFileAcknowledged = false): PayrollRun {
  const mock = db.reopen;
  const at = new Date(Math.max(Date.now(), Date.parse(run.locked_at ?? '') + 1 || 0)).toISOString();
  const count = (run.reopen_count ?? 0) + 1;
  const before = { status: run.status, locked_at: run.locked_at, approval_request_id: run.approval_request_id, net_total: run.net_total, reopen_count: run.reopen_count ?? 0, wps_exported_at: run.wps_exported_at };
  const copies = (db.payslips.get(run.id) ?? []).map((slip) => copyOf(run, slip, count, at));
  mock.copies.set(run.id, [...(mock.copies.get(run.id) ?? []), ...copies]);
  Object.assign(run, { status: 'CALCULATED', needs_recalculation: true, approved_at: null, locked_at: null, reopen_count: count, reopened_at: at, payment: null });
  db.tracked.delete(run.id);
  const later = db.runs.filter((other) => other.period_start > run.period_start && (other.status === 'DRAFT' || other.status === 'CALCULATED'));
  for (const open of later) open.needs_recalculation = true;
  const me = db.people.employees[0];
  mock.audit.unshift({
    id: `9a000000-0000-4000-8000-${String(mock.audit.length + 1).padStart(12, '0')}`,
    occurred_at: at,
    actor_kind: 'USER',
    actor_user_id: '9b000000-0000-4000-8000-000000000001',
    action: REOPEN_ACTION,
    entity_type: RUN_ENTITY,
    entity_id: run.id,
    before: before as unknown as AuditEvent['before'],
    after: {
      status: 'CALCULATED',
      reason: REOPEN_BY_HAND,
      written_reason: reason,
      needs_recalculation: true,
      reopen_count: count,
      later_runs_to_calculate: later.length,
      payslips_copied: copies.length,
      bank_file_acknowledged: bankFileAcknowledged,
    } as unknown as AuditEvent['after'],
    has_encrypted_values: false,
    request_id: null,
    ip: null,
    actor_employee: me ? { id: me.id, employee_code: me.employee_code, full_name_ar: me.full_name_ar, full_name_en: me.full_name_en } : null,
    subject_employee: null,
  });
  return run;
}

export function createReopenHandlers(db: PayrollDb): RequestHandler[] {
  const mock = db.reopen;
  return [
    http.post('*/v1/payroll/runs/:runId/reopen', async ({ params, request }) => {
      if (!mock.allowed) return error(403, 'FORBIDDEN');
      const input = (await request.json()) as Schemas['PayrollRunReopenInput'];
      mock.sent.push(input);
      const reason = input.reason.trim();
      const length = [...reason].length;
      if (length < REOPEN_REASON.min || length > REOPEN_REASON.max) return error(400, 'VALIDATION_FAILED', [{ field: 'reason', code: 'LENGTH' }]);
      const run = db.runs.find(({ id }) => id === params.runId);
      if (!run) return error(404, 'NOT_FOUND');
      if ((run.reopen_count ?? 0) !== input.expected_reopen_count) return conflict('expected_reopen_count', 'STALE_VERSION');
      if (run.status !== 'LOCKED') return conflict('status', 'RUN_NOT_LOCKED');
      const kept = keptLocked(db, run);
      if (kept) return conflict('run', kept);
      const bank = bankFileOut(run);
      if (bank && !input.acknowledge_bank_file) return conflict('acknowledge_bank_file', 'BANK_FILE_EXPORTED');
      return HttpResponse.json(reopenRun(db, run, reason, bank));
    }),
    http.get('*/v1/payroll/runs/:runId/reopened-payslips', ({ params, request }) => {
      const url = new URL(request.url);
      const count = Number(url.searchParams.get('reopen_count'));
      if (!Number.isInteger(count) || count < 1 || count > 1000) return error(400, 'VALIDATION_FAILED', [{ field: 'reopen_count', code: 'OUT_OF_RANGE' }]);
      if (!db.runs.some(({ id }) => id === params.runId)) return error(404, 'NOT_FOUND');
      const items = (mock.copies.get(String(params.runId)) ?? [])
        .filter((copy) => copy.reopen_count === count)
        .sort((a, b) => a.employee_code.localeCompare(b.employee_code));
      const limit = Math.min(Number(url.searchParams.get('limit') ?? 50) || 50, 200);
      const cursor = url.searchParams.get('cursor');
      const after = cursor ? items.filter((copy) => copy.employee_code > cursor) : items;
      const page = after.slice(0, limit);
      const more = after.length > limit;
      return HttpResponse.json({ items: page, page: { has_more: more, next_cursor: more ? page[page.length - 1]!.employee_code : null } });
    }),
    http.get('*/v1/audit/events', ({ request }) => {
      const query = new URL(request.url).searchParams;
      // Only the reads of this mock; the audit page has its own.
      if (query.get('entity_type') !== RUN_ENTITY) return undefined;
      const entity = query.get('entity_id');
      const action = query.get('action');
      const items = mock.audit.filter((event) => (!entity || event.entity_id === entity) && (!action || event.action === action));
      return HttpResponse.json({ items, page: { has_more: false, next_cursor: null } });
    }),
  ];
}
