import { http, HttpResponse, type RequestHandler } from 'msw';
import type { PayrollRun, Payslip, PayslipEmployee } from '@/modules/payroll/payrollTypes';
import type {
  RunPaymentItem,
  RunPaymentSummary,
  RunPayments,
  SalaryPayment,
  SalaryPaymentHistory,
  SalaryPaymentInput,
  SalaryPaymentUndoInput,
} from '@/modules/payroll/payments/paymentsModel';
import type { PayrollDb } from './payrollHandlers';

/** Who was paid from a locked run, as backend `payments.rs` (T-0150): SYNTHETIC data, the server's rules. */

/** The steps of one payslip, newest first, and the payment that stands now. Version = number of steps. */
export interface MockPlace {
  open: SalaryPayment | null;
  since: string | null;
  events: SalaryPaymentHistory['events'];
}

const COLLEAGUE = { id: '0c0000aa-0000-4000-8000-000000000001', employee_code: 'E0900', full_name_ar: 'زميل الرواتب', full_name_en: 'Payroll Colleague' };
type Actor = typeof COLLEAGUE | 'me';

function refused(status: 400 | 404 | 409, details: Array<{ field: string; code: string }> = []) {
  const code = { 400: 'VALIDATION_FAILED', 404: 'NOT_FOUND', 409: 'CONFLICT' }[status];
  return HttpResponse.json({ error: { code, message: 'mock', request_id: 'mock-request', details } }, { status });
}

const isTracked = (db: PayrollDb, run: PayrollRun) => run.status === 'LOCKED' && db.tracked.has(run.id);
const placeOf = (db: PayrollDb, slip: Payslip): MockPlace => db.places.get(slip.id) ?? { open: null, since: null, events: [] };
/** The signed-in mock user is the first employee. */
const isOwn = (db: PayrollDb, slip: Payslip) => slip.employee_id === db.people.employees[0]?.id;
const statusOf = (db: PayrollDb, slip: Payslip): RunPaymentItem['status'] =>
  slip.net_amount <= 0 ? 'NOTHING_TO_PAY' : placeOf(db, slip).open ? 'HANDED_OVER' : 'DUE';

type Facts = (db: PayrollDb, slip: Payslip) => PayslipEmployee;

function itemOf(db: PayrollDb, run: PayrollRun, slip: Payslip, facts: Facts): RunPaymentItem {
  const place = placeOf(db, slip);
  const status = statusOf(db, slip);
  const own = isOwn(db, slip);
  return {
    payslip_id: slip.id,
    employee: facts(db, slip),
    amount: slip.net_amount,
    status,
    version: place.events.length,
    due_since: status === 'DUE' ? (place.since ?? run.locked_at) : null,
    payment: place.open,
    allowed_actions: own || status === 'NOTHING_TO_PAY' ? [] : [status === 'DUE' ? 'RECORD' : 'UNDO'],
    is_own: own,
  };
}

export function summaryOfRun(db: PayrollDb, run: PayrollRun): RunPaymentSummary | null {
  if (run.status !== 'LOCKED') return null;
  const slips = db.payslips.get(run.id) ?? [];
  const sum = (wanted: (slip: Payslip) => boolean) => {
    const found = isTracked(db, run) ? slips.filter(wanted) : [];
    return { people: found.length, amount: found.reduce((total, slip) => total + slip.net_amount, 0) };
  };
  const due = sum((slip) => statusOf(db, slip) === 'DUE');
  const paid = sum((slip) => statusOf(db, slip) === 'HANDED_OVER');
  return {
    state: !isTracked(db, run) ? 'NOT_TRACKED' : due.people === 0 ? 'DONE' : paid.people > 0 ? 'PARTLY' : 'NOT_STARTED',
    to_pay: sum((slip) => slip.net_amount > 0),
    due,
    paid,
    below_zero: sum((slip) => slip.net_amount < 0),
  };
}

/** What the owner of a payslip may know; undefined for a month that nobody followed. */
export function paymentOfSlip(db: PayrollDb, run: PayrollRun, slip: Payslip) {
  if (!isTracked(db, run)) return undefined;
  const { open } = placeOf(db, slip);
  return { status: statusOf(db, slip), paid_on: open?.paid_on ?? null, method: open?.method ?? null };
}

/** From the lock on, the payments of a run are followed. Tests and the demo use it for a run locked earlier. */
export function trackRun(db: PayrollDb, run: PayrollRun): void {
  db.tracked.add(run.id);
  run.payment = summaryOfRun(db, run);
}

/** Records or undoes one payment, as `by`. */
function step(db: PayrollDb, slip: Payslip, by: Actor, change: { pay: Omit<SalaryPayment, 'recorded_at' | 'recorded_by' | 'recorded_by_membership_id'> } | { undo: string }) {
  const me = db.people.employees[0]!;
  const person = by === 'me' ? { id: me.id, employee_code: me.employee_code, full_name_ar: me.full_name_ar, full_name_en: me.full_name_en } : by;
  const at = new Date().toISOString();
  const before = placeOf(db, slip);
  const who = { by_membership_id: '44444444-4444-4444-8444-444444444444', by: person };
  if ('undo' in change) {
    db.places.set(slip.id, { open: null, since: at, events: [{ kind: 'UNDONE', at, ...who, reason: change.undo, payment: before.open! }, ...before.events] });
    return;
  }
  const payment: SalaryPayment = { ...change.pay, recorded_at: at, recorded_by: person, recorded_by_membership_id: who.by_membership_id };
  db.places.set(slip.id, { open: payment, since: null, events: [{ kind: 'RECORDED', at, ...who, reason: null, payment }, ...before.events] });
}

/** Somebody else records a transfer (the second browser of a test, or the demo). */
export function paidByColleague(db: PayrollDb, run: PayrollRun, slip: Payslip, paid_on = db.today): void {
  step(db, slip, COLLEAGUE, { pay: { paid_on, method: 'BANK_TRANSFER', reference: 'TRX-900', method_reason: null, note: null } });
  run.payment = summaryOfRun(db, run);
}

export function paymentHandlers(db: PayrollDb, facts: Facts): RequestHandler[] {
  const findRun = (id: unknown) => db.runs.find((run) => run.id === id);
  const listOf = (run: PayrollRun, slips: readonly Payslip[]): RunPayments => ({
    run_id: run.id,
    month: run.month,
    summary: summaryOfRun(db, run)!,
    methods: db.cashExempt ? ['BANK_TRANSFER', 'CASH'] : ['BANK_TRANSFER'],
    items: isTracked(db, run) ? slips.map((slip) => itemOf(db, run, slip, facts)) : [],
  });

  async function change<T extends SalaryPaymentInput | SalaryPaymentUndoInput>(runId: unknown, request: Request, wanted: 'DUE' | 'HANDED_OVER', apply: (slip: Payslip, input: T) => void) {
    const run = findRun(runId);
    if (!run) return refused(404);
    if (run.status !== 'LOCKED') return refused(409, [{ field: 'status', code: 'RUN_NOT_LOCKED' }]);
    if (!isTracked(db, run)) return refused(409, [{ field: 'status', code: 'NOT_TRACKED' }]);
    const input = (await request.json()) as T;
    if ('method' in input && input.method !== 'BANK_TRANSFER' && !(db.cashExempt && input.method === 'CASH')) {
      return refused(400, [{ field: 'method', code: input.method === 'CASH' ? 'CASH_NOT_EXEMPT' : 'NOT_OFFERED' }]);
    }
    const slips = db.payslips.get(run.id) ?? [];
    const chosen = input.payslips.map(({ payslip_id }) => slips.find((slip) => slip.id === payslip_id));
    const sent = JSON.stringify(input);
    const known = db.paymentKeys.get(input.idempotency_key);
    if (known !== undefined) {
      if (known !== sent) return refused(409, [{ field: 'idempotency_key', code: 'KEY_REUSED' }]);
      return HttpResponse.json(listOf(run, chosen as Payslip[]));
    }
    const bad = chosen.flatMap((slip, index) => (slip ? (isOwn(db, slip) ? [{ field: `payslips[${index}]`, code: 'OWN_SALARY' }] : []) : [{ field: `payslips[${index}]`, code: 'NOT_IN_RUN' }]));
    if (bad.length > 0) return refused(400, bad);
    const late = (chosen as Payslip[]).flatMap((slip, index) => {
      const status = statusOf(db, slip);
      const field = `payslips[${index}]`;
      if (status === 'NOTHING_TO_PAY') return [{ field, code: status }];
      if (wanted === 'DUE' && status === 'HANDED_OVER') return [{ field, code: 'ALREADY_PAID' }];
      return status !== wanted || placeOf(db, slip).events.length !== input.payslips[index]!.expected_version ? [{ field, code: 'STALE' }] : [];
    });
    if (late.length > 0) return refused(409, late);
    for (const slip of chosen as Payslip[]) apply(slip, input);
    db.paymentKeys.set(input.idempotency_key, sent);
    run.payment = summaryOfRun(db, run);
    return HttpResponse.json(listOf(run, chosen as Payslip[]));
  }

  return [
    http.get('*/v1/payroll/runs/:runId/payments', ({ params }) => {
      const run = findRun(params.runId);
      if (!run) return refused(404);
      if (run.status !== 'LOCKED') return refused(409, [{ field: 'status', code: 'RUN_NOT_LOCKED' }]);
      return HttpResponse.json(listOf(run, db.payslips.get(run.id) ?? []));
    }),
    http.post('*/v1/payroll/runs/:runId/payments/record', ({ params, request }) =>
      change<SalaryPaymentInput>(params.runId, request, 'DUE', (slip, input) =>
        step(db, slip, 'me', {
          pay: { paid_on: input.paid_on, method: input.method, reference: input.reference ?? null, method_reason: input.method_reason ?? null, note: input.note ?? null },
        }),
      ),
    ),
    http.post('*/v1/payroll/runs/:runId/payments/undo', ({ params, request }) =>
      change<SalaryPaymentUndoInput>(params.runId, request, 'HANDED_OVER', (slip, input) => step(db, slip, 'me', { undo: input.reason })),
    ),
    http.get('*/v1/payroll/payslips/:payslipId/payment-history', ({ params }) => {
      const slip = [...db.payslips.values()].flat().find((candidate) => candidate.id === params.payslipId);
      const run = findRun(slip?.run_id);
      if (!slip || !run) return refused(404);
      if (run.status !== 'LOCKED') return refused(409, [{ field: 'status', code: 'RUN_NOT_LOCKED' }]);
      if (!isTracked(db, run)) return refused(409, [{ field: 'status', code: 'NOT_TRACKED' }]);
      const body: SalaryPaymentHistory = {
        run_id: run.id,
        month: run.month,
        locked_at: run.locked_at!,
        item: itemOf(db, run, slip, facts),
        events: placeOf(db, slip).events,
      };
      return HttpResponse.json(body);
    }),
  ];
}
