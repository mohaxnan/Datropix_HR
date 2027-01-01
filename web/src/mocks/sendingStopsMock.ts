import { http, HttpResponse, type RequestHandler } from 'msw';
import type { AllowedByCourt, CourtDecision, CourtDecisionInput, PayrollRun, Payslip, RunEntry, SendingStop, StopEntry } from '@/modules/payroll/payrollTypes';
import type { PayrollDb } from './payrollHandlers';

/**
 * What the law stops, for `payrollHandlers.ts` (T-0229, backend `payroll::{sending,deduction_limit}`), simplified: the
 * wage due is everything earned, and everything deducted counts. Synthetic data only.
 */
export interface LawMock {
  decisions: (CourtDecision & { employee_id: string })[];
  /** `employee|month|amount` of an attendance difference → the date of the consent. */
  consents: Map<string, string>;
  /** Employee id → the last day of a contract that is over. */
  ended: Map<string, { on: string; article_37: boolean }>;
}

export const createLawMock = (): LawMock => ({ decisions: [], consents: new Map(), ended: new Map() });

const T0 = '2026-12-01T07:00:00Z';

function error(status: number, code: string, details: Array<{ field: string; code: string }> = []) {
  return HttpResponse.json({ error: { code, message: 'mock', request_id: 'mock-request', details } }, { status });
}

/** The most that may be deducted: half, or what a court allowed. */
function limitOf(db: PayrollDb, slip: Payslip): number {
  const half = Math.floor(slip.gross_amount / 2);
  const court = db.law.decisions.find((one) => one.employee_id === slip.employee_id && one.ended_at === null);
  if (!court) return half;
  return Math.max(half, Math.min(slip.gross_amount, court.month_amount ?? Math.floor((slip.gross_amount * (court.share_bp ?? 0)) / 10_000)));
}

const shown = (slip: Payslip) => (entry: RunEntry): StopEntry => ({
  entry_id: entry.id,
  code: entry.code,
  ...(entry.name_ar ? { name_ar: entry.name_ar, name_en: entry.name_en } : {}),
  amount: entry.amount ?? slip.lines.find((line) => line.code === entry.code)?.amount ?? 0,
  ...(entry.days ? { days: entry.days } : {}),
  can_split: (entry.days ?? entry.amount ?? 0) > 1,
  can_move: true,
});

export function sendingStops(db: PayrollDb, run: PayrollRun): SendingStop[] {
  if (run.status !== 'CALCULATED') return [];
  return (db.payslips.get(run.id) ?? []).flatMap((slip): SendingStop[] => {
    const person = db.people.employees.find((one) => one.id === slip.employee_id)!;
    const { id, employee_code, full_name_ar, full_name_en } = person;
    const none = { employee: { id, employee_code, full_name_ar, full_name_en }, amount: null, limit: null, over_by: null, entries: [], contract_ended_on: null, article_37: false };
    const ended = db.law.ended.get(id);
    if (ended) return [{ ...none, code: 'CONTRACT_ENDED', contract_ended_on: ended.on, article_37: ended.article_37 }];
    const typed = db.entries.filter((entry) => entry.run_id === run.id && entry.employee_id === id && entry.kind === 'DEDUCTION');
    const limit = limitOf(db, slip);
    const bare = typed.filter((entry) => entry.code === 'PRIOR_OVERPAYMENT' && !entry.consent_on);
    const stops = slip.facts.formula_stops ?? [];
    return [
      ...(stops.length > 0 ? [{ ...none, code: 'FORMULA_STOPPED' as const, formula_stops: stops }] : []),
      ...(slip.deduction_amount > limit
        ? [{ ...none, code: 'DEDUCTIONS_OVER_HALF' as const, amount: slip.deduction_amount, limit, over_by: slip.deduction_amount - limit, entries: typed.map(shown(slip)) }]
        : []),
      ...(bare.length > 0 ? [{ ...none, code: 'CONSENT_MISSING' as const, amount: bare.reduce((sum, entry) => sum + (entry.amount ?? 0), 0), entries: bare.map(shown(slip)) }] : []),
    ];
  });
}

/** Above half although nobody is stopped: a court allowed it, or did until its decision was ended. */
export function allowedByCourt(db: PayrollDb, run: PayrollRun): AllowedByCourt[] {
  return (db.payslips.get(run.id) ?? []).flatMap((slip) => {
    const half = Math.floor(slip.gross_amount / 2);
    const decision = db.law.decisions.findLast((one) => one.employee_id === slip.employee_id);
    if (!decision || slip.deduction_amount <= half || (decision.ended_at && run.status === 'CALCULATED')) return [];
    const { id, employee_code, full_name_ar, full_name_en } = db.people.employees.find((one) => one.id === slip.employee_id)!;
    return [{ employee: { id, employee_code, full_name_ar, full_name_en }, amount: slip.deduction_amount, half, over_by: slip.deduction_amount - half, decided_on: decision.ended_at ? null : decision.decided_on }];
  });
}

/** The lock: somebody is above half now, because his court decision was ended. */
export const lockOverHalf = (db: PayrollDb, run: PayrollRun): boolean =>
  db.law.decisions.some((one) => one.ended_at !== null) && (db.payslips.get(run.id) ?? []).some((slip) => slip.deduction_amount > limitOf(db, slip));

export function lawHandlers(db: PayrollDb): RequestHandler[] {
  const findRun = (id: unknown) => db.runs.find((run) => run.id === id);
  const own = (id: unknown) => id === db.people.employees[0]?.id;
  const view = (decision: LawMock['decisions'][number]): CourtDecision => {
    const { employee_id, ...shownOf } = decision;
    return employee_id ? shownOf : decision;
  };
  return [
    http.get('*/v1/payroll/runs/:runId/sending-stops', ({ params }) => {
      const run = findRun(params.runId);
      return run ? HttpResponse.json({ items: sendingStops(db, run), allowed_by_court: allowedByCourt(db, run) }) : error(404, 'NOT_FOUND');
    }),
    http.post('*/v1/payroll/runs/:runId/attendance-differences/consent', async ({ params, request }) => {
      const run = findRun(params.runId);
      if (!run) return error(404, 'NOT_FOUND');
      const { employee_id, month, amount, consent_on } = (await request.json()) as { employee_id: string; month: string; amount: number; consent_on?: string | null };
      if (consent_on && consent_on > db.today) return error(400, 'VALIDATION_FAILED', [{ field: 'consent_on', code: 'IN_THE_FUTURE' }]);
      if (own(employee_id)) return error(403, 'FORBIDDEN', [{ field: 'employee_id', code: 'OWN_PAYSLIP' }]);
      if (run.status !== 'DRAFT' && run.status !== 'CALCULATED') return error(409, 'CONFLICT', [{ field: 'status', code: 'RUN_NOT_OPEN' }]);
      if (!(db.attendance.differences.get(employee_id) ?? []).some((one) => one.month === month && one.amount === amount)) {
        return error(409, 'CONFLICT', [{ field: 'amount', code: 'CHANGED' }]);
      }
      const key = `${employee_id}|${month}|${amount}`;
      if (consent_on) db.law.consents.set(key, consent_on);
      else db.law.consents.delete(key);
      run.needs_recalculation = true;
      return HttpResponse.json(run);
    }),
    http.get('*/v1/payroll/employees/:employeeId/court-decisions', ({ params }) =>
      HttpResponse.json({ items: db.law.decisions.filter((one) => one.employee_id === params.employeeId).reverse().map(view) }),
    ),
    http.post('*/v1/payroll/employees/:employeeId/court-decisions', async ({ params, request }) => {
      const employee_id = String(params.employeeId);
      if (own(employee_id)) return error(403, 'FORBIDDEN', [{ field: 'employee_id', code: 'OWN_PAYSLIP' }]);
      if (db.law.decisions.some((one) => one.employee_id === employee_id && one.ended_at === null)) {
        return error(409, 'CONFLICT', [{ field: 'employee_id', code: 'DECISION_IN_FORCE' }]);
      }
      const input = (await request.json()) as CourtDecisionInput;
      const decision = {
        employee_id,
        id: `97000000-0000-4000-8000-${String(db.law.decisions.length + 1).padStart(12, '0')}`,
        reference: input.reference,
        decided_on: input.decided_on,
        month_amount: input.month_amount ?? null,
        share_bp: input.share_bp ?? null,
        created_at: T0,
        created_by: null,
        ended_at: null,
      };
      db.law.decisions.push(decision);
      return HttpResponse.json(view(decision), { status: 201 });
    }),
    http.post('*/v1/payroll/court-decisions/:decisionId/end', ({ params }) => {
      const decision = db.law.decisions.find((one) => one.id === params.decisionId);
      if (!decision) return error(404, 'NOT_FOUND');
      decision.ended_at ??= new Date().toISOString();
      return HttpResponse.json(view(decision));
    }),
  ];
}
