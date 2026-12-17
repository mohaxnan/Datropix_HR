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
  SalaryReceiptInput,
} from '@/modules/payroll/payments/paymentsModel';
import type { PayrollDb } from './payrollHandlers';

/** Who was paid from a locked run, as backend `payments.rs` (T-0150): SYNTHETIC data, the server's rules. */

type Receipt = NonNullable<RunPaymentItem['receipt']>;

/** The steps of one payslip, newest first, and the payment that stands now. Version = number of steps. */
export interface MockPlace {
  open: SalaryPayment | null;
  /** What is said about the open payment now; null = nothing yet. */
  receipt?: (Receipt & { status: 'RECEIVED' | 'NOT_RECEIVED' }) | null;
  /** The day he said that nothing arrived: an older sheet never overrules it, also after undoing the payment. */
  deniedOn?: string | null;
  since: string | null;
  events: SalaryPaymentHistory['events'];
}

const COLLEAGUE = { id: '0c0000aa-0000-4000-8000-000000000001', employee_code: 'E0900', full_name_ar: 'زميل الرواتب', full_name_en: 'Payroll Colleague' };
type Person = typeof COLLEAGUE;
type Actor = Person | 'me';

function refused(status: 400 | 404 | 409, details: Array<{ field: string; code: string }> = []) {
  const code = { 400: 'VALIDATION_FAILED', 404: 'NOT_FOUND', 409: 'CONFLICT' }[status];
  return HttpResponse.json({ error: { code, message: 'mock', request_id: 'mock-request', details } }, { status });
}

const isTracked = (db: PayrollDb, run: PayrollRun) => run.status === 'LOCKED' && db.tracked.has(run.id);
const placeOf = (db: PayrollDb, slip: Payslip): MockPlace => db.places.get(slip.id) ?? { open: null, since: null, events: [] };
/** The signed-in mock user is the first employee. */
const isOwn = (db: PayrollDb, slip: Payslip) => slip.employee_id === db.people.employees[0]?.id;
const statusOf = (db: PayrollDb, slip: Payslip): RunPaymentItem['status'] =>
  slip.net_amount <= 0 ? 'NOTHING_TO_PAY' : placeOf(db, slip).open ? (placeOf(db, slip).receipt?.status ?? 'HANDED_OVER') : 'DUE';

type Facts = (db: PayrollDb, slip: Payslip) => PayslipEmployee;

const shownReceipt = ({ receipt }: MockPlace): Receipt | null =>
  receipt ? { via: receipt.via, received_on: receipt.received_on, note: receipt.note, at: receipt.at, by_membership_id: receipt.by_membership_id, by: receipt.by } : null;

/** As `receipts.rs`: his own "received" ends it, and a payment with a sheet is undone only after the sheet. */
function actionsOf(status: RunPaymentItem['status'], { receipt }: MockPlace): RunPaymentItem['allowed_actions'] {
  if (status === 'DUE') return ['RECORD'];
  if (status === 'HANDED_OVER' || status === 'NOT_RECEIVED') return ['RECORD_RECEIPT', 'UNDO'];
  return status === 'RECEIVED' && receipt?.via === 'SIGNED_SHEET' ? ['UNDO_RECEIPT'] : [];
}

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
    receipt: shownReceipt(place),
    has_login: !db.withoutLogin?.has(slip.employee_id),
    allowed_actions: own ? [] : actionsOf(status, place),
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
  const paid = sum((slip) => ['HANDED_OVER', 'RECEIVED'].includes(statusOf(db, slip)));
  const denied = sum((slip) => statusOf(db, slip) === 'NOT_RECEIVED');
  return {
    state: !isTracked(db, run) ? 'NOT_TRACKED' : due.people + denied.people === 0 ? 'DONE' : paid.people + denied.people > 0 ? 'PARTLY' : 'NOT_STARTED',
    to_pay: sum((slip) => slip.net_amount > 0),
    due,
    paid,
    not_received: denied,
    awaiting_receipt: sum((slip) => statusOf(db, slip) === 'HANDED_OVER').people,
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

const CHANGED_AT = () => new Date().toISOString();

/** What happens to the receipt of one payment. */
function receiptStep(
  db: PayrollDb,
  slip: Payslip,
  by: Person,
  change: { answer: 'RECEIVED' | 'NOT_RECEIVED'; note: string | null } | { sheet: string } | { undo: string },
) {
  const at = CHANGED_AT();
  const before = placeOf(db, slip);
  const who = { by_membership_id: '44444444-4444-4444-8444-444444444444', by };
  const log = (kind: SalaryPaymentHistory['events'][number]['kind'], more: object) => [{ kind, at, ...who, reason: null, payment: before.open!, ...more }, ...before.events];
  if ('undo' in change) {
    // What he said before the sheet holds again.
    const said = before.deniedOn ? before.events.find(({ kind }) => kind === 'NOT_RECEIVED') : undefined;
    const receipt = said ? { status: 'NOT_RECEIVED' as const, via: null, received_on: null, note: said.note ?? null, at: said.at, by_membership_id: said.by_membership_id, by: said.by } : null;
    db.places.set(slip.id, { ...before, receipt, events: log('RECEIPT_UNDONE', { reason: change.undo }) });
  } else if ('sheet' in change) {
    db.places.set(slip.id, {
      ...before,
      receipt: { status: 'RECEIVED', via: 'SIGNED_SHEET', received_on: change.sheet, note: null, at, ...who },
      events: log('RECEIVED', { received_on: change.sheet }),
    });
  } else {
    const denied = change.answer === 'NOT_RECEIVED';
    db.places.set(slip.id, {
      ...before,
      deniedOn: denied ? db.today : before.deniedOn,
      receipt: { status: change.answer, via: denied ? null : 'EMPLOYEE', received_on: null, note: change.note, at, ...who },
      events: log(change.answer, { note: change.note }),
    });
  }
}

/** The employee answers from his own page (the second browser of a test, or the demo). */
export function employeeAnswers(db: PayrollDb, run: PayrollRun, slip: Payslip, answer: 'RECEIVED' | 'NOT_RECEIVED', note: string | null = null): void {
  const { id, employee_code, full_name_ar, full_name_en } = db.people.employees.find((one) => one.id === slip.employee_id)!;
  receiptStep(db, slip, { id, employee_code, full_name_ar, full_name_en }, { answer, note });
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
    db.places.set(slip.id, { open: null, deniedOn: before.deniedOn, since: at, events: [{ kind: 'UNDONE', at, ...who, reason: change.undo, payment: before.open! }, ...before.events] });
    return;
  }
  const payment: SalaryPayment = { ...change.pay, recorded_at: at, recorded_by: person, recorded_by_membership_id: who.by_membership_id };
  db.places.set(slip.id, { open: payment, deniedOn: before.deniedOn, since: null, events: [{ kind: 'RECORDED', at, ...who, reason: null, payment }, ...before.events] });
}

/** Somebody else records a transfer (the second browser of a test, or the demo). */
export function paidByColleague(db: PayrollDb, run: PayrollRun, slip: Payslip, paid_on = db.today): void {
  step(db, slip, COLLEAGUE, { pay: { paid_on, method: 'BANK_TRANSFER', reference: 'TRX-900', method_reason: null, note: null } });
  run.payment = summaryOfRun(db, run);
}

export function paymentHandlers(db: PayrollDb, facts: Facts): RequestHandler[] {
  const findRun = (id: unknown) => db.runs.find((run) => run.id === id);
  const me = (): Person => {
    const { id, employee_code, full_name_ar, full_name_en } = db.people.employees[0]!;
    return { id, employee_code, full_name_ar, full_name_en };
  };
  const listOf = (run: PayrollRun, slips: readonly Payslip[]): RunPayments => ({
    run_id: run.id,
    month: run.month,
    summary: summaryOfRun(db, run)!,
    methods: db.cashExempt ? ['BANK_TRANSFER', 'CASH'] : ['BANK_TRANSFER'],
    items: isTracked(db, run) ? slips.map((slip) => itemOf(db, run, slip, facts)) : [],
  });

  type Action = RunPaymentItem['allowed_actions'][number];
  /** Why one person is refused: the codes of `payments.rs` and `receipts.rs`. */
  function refusalOf(slip: Payslip, action: Action, input: object, version: number): string | null {
    const status = statusOf(db, slip);
    const place = placeOf(db, slip);
    const sheet = place.receipt?.via === 'SIGNED_SHEET';
    if (status === 'NOTHING_TO_PAY') return status;
    if (action === 'RECORD' && status !== 'DUE') return 'ALREADY_PAID';
    if (action === 'RECORD_RECEIPT' && status === 'RECEIVED') return 'ALREADY_RECEIVED';
    if ((action === 'UNDO' || action === 'UNDO_RECEIPT') && status === 'RECEIVED' && !sheet) return 'RECEIVED_BY_EMPLOYEE';
    if (action === 'UNDO' && status === 'RECEIVED') return 'RECEIPT_RECORDED';
    if (!actionsOf(status, place).includes(action) || place.events.length !== version) return 'STALE';
    if (action !== 'RECORD_RECEIPT') return null;
    const signed = (input as SalaryReceiptInput).received_on;
    if (signed < place.open!.paid_on) return 'SHEET_BEFORE_PAYMENT';
    return place.deniedOn && signed < place.deniedOn ? 'SHEET_BEFORE_DENIAL' : null;
  }

  async function change<T extends SalaryPaymentInput | SalaryPaymentUndoInput | SalaryReceiptInput>(
    runId: unknown,
    request: Request,
    action: Action,
    apply: (slip: Payslip, input: T) => void,
  ) {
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
      const code = refusalOf(slip, action, input, input.payslips[index]!.expected_version);
      return code ? [{ field: `payslips[${index}]`, code }] : [];
    });
    if (late.length > 0) return refused(late.every(({ code }) => code.startsWith('SHEET_')) ? 400 : 409, late);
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
      change<SalaryPaymentInput>(params.runId, request, 'RECORD', (slip, input) =>
        step(db, slip, 'me', {
          pay: { paid_on: input.paid_on, method: input.method, reference: input.reference ?? null, method_reason: input.method_reason ?? null, note: input.note ?? null },
        }),
      ),
    ),
    http.post('*/v1/payroll/runs/:runId/payments/undo', ({ params, request }) =>
      change<SalaryPaymentUndoInput>(params.runId, request, 'UNDO', (slip, input) => step(db, slip, 'me', { undo: input.reason })),
    ),
    http.post('*/v1/payroll/runs/:runId/payments/received', ({ params, request }) =>
      change<SalaryReceiptInput>(params.runId, request, 'RECORD_RECEIPT', (slip, input) => receiptStep(db, slip, me(), { sheet: input.received_on })),
    ),
    http.post('*/v1/payroll/runs/:runId/payments/received/undo', ({ params, request }) =>
      change<SalaryPaymentUndoInput>(params.runId, request, 'UNDO_RECEIPT', (slip, input) => receiptStep(db, slip, me(), { undo: input.reason })),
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
