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
  CarriedSalary,
  RunCarriedSalaries,
  SalaryCarry,
  SalaryCarryInput,
  SalaryCarryStep,
} from '@/modules/payroll/payments/paymentsModel';
import { OPEN_RUN } from '@/modules/payroll/payments/paymentsModel';
import type { OpenSalary } from '@/modules/payroll/waiting/waitingModel';
import type { PayrollDb } from './payrollHandlers';
import { liveTransferOf, recordedSingly, undoneSingly } from './transfersMock';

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
  /** It goes with a later salary (T-0150 slice 3); `to` = the later run once it was sent, else the earliest later run. */
  carry?: { to: string | null } | null;
  carrySteps?: SalaryCarryStep[];
}

export const COLLEAGUE = { id: '0c0000aa-0000-4000-8000-000000000001', employee_code: 'E0900', full_name_ar: 'زميل الرواتب', full_name_en: 'Payroll Colleague' };
export type Person = typeof COLLEAGUE;
type Actor = Person | 'me';

export function refused(status: 400 | 404 | 409, details: Array<{ field: string; code: string }> = []) {
  const code = { 400: 'VALIDATION_FAILED', 404: 'NOT_FOUND', 409: 'CONFLICT' }[status];
  return HttpResponse.json({ error: { code, message: 'mock', request_id: 'mock-request', details } }, { status });
}

export const isTracked = (db: PayrollDb, run: PayrollRun) => run.status === 'LOCKED' && db.tracked.has(run.id);
export const placeOf = (db: PayrollDb, slip: Payslip): MockPlace => db.places.get(slip.id) ?? { open: null, since: null, events: [] };
/** The signed-in mock user is the first employee. */
export const isOwn = (db: PayrollDb, slip: Payslip) => slip.employee_id === db.people.employees[0]?.id;
export const statusOf = (db: PayrollDb, slip: Payslip): RunPaymentItem['status'] =>
  slip.net_amount <= 0 ? 'NOTHING_TO_PAY' : placeOf(db, slip).open ? (placeOf(db, slip).receipt?.status ?? 'HANDED_OVER') : 'DUE';

export type Facts = (db: PayrollDb, slip: Payslip) => PayslipEmployee;

// --- with the next salary (as `carry.rs`) ------------------------------------------------------------

export const runOfSlip = (db: PayrollDb, slip: Payslip) => db.runs.find((run) => run.id === slip.run_id);
/** Later runs of the same legal entity, the earliest first. */
function laterRuns(db: PayrollDb, run: PayrollRun): PayrollRun[] {
  return db.runs.filter((one) => one.legal_entity_id === run.legal_entity_id && one.month > run.month).sort((a, b) => a.month.localeCompare(b.month));
}
/** The run a carried salary goes with: the one it was fixed to, else the earliest later open run, else none yet. */
function targetOf(db: PayrollDb, slip: Payslip): PayrollRun | null {
  const carry = placeOf(db, slip).carry;
  if (!carry) return null;
  if (carry.to) return db.runs.find((run) => run.id === carry.to) ?? null;
  const own = runOfSlip(db, slip);
  return (own && laterRuns(db, own).find((run) => OPEN_RUN.has(run.status))) ?? null;
}
export function carriedOf(db: PayrollDb, slip: Payslip): SalaryCarry | null {
  if (!placeOf(db, slip).carry) return null;
  const target = targetOf(db, slip);
  return { run_id: target?.id ?? null, month: target?.month ?? null, fixed: !!target && !OPEN_RUN.has(target.status) };
}
/** Unpaid salaries of earlier months that go with `run`. */
export function earlierOf(db: PayrollDb, run: PayrollRun): Payslip[] {
  return [...db.payslips.entries()]
    .filter(([runId]) => runId !== run.id)
    .flatMap(([, slips]) => slips)
    .filter((slip) => targetOf(db, slip)?.id === run.id);
}
export const versionOf = (place: MockPlace) => place.events.length + (place.carrySteps?.length ?? 0);

/**
 * The mock ties a carried salary to the open run it goes with at once, so that sending that run fixes it (the server
 * writes the run when it is sent, which the mock has no hook for). Without a later run it waits for the next one.
 */
function tie(db: PayrollDb, slip: Payslip): { to: string | null } {
  const own = runOfSlip(db, slip);
  return { to: (own && laterRuns(db, own).find((run) => OPEN_RUN.has(run.status))?.id) ?? null };
}

/** Puts one salary with the next one, as HR does on the payments page (tests and the demo). */
export function carrySalary(db: PayrollDb, slip: Payslip, reason = 'لا حساب بنكي صالح حتى الآن'): void {
  const before = placeOf(db, slip);
  db.places.set(slip.id, { ...before, carry: tie(db, slip) });
  const target = targetOf(db, slip);
  const step: SalaryCarryStep = { kind: 'CARRIED', at: CHANGED_AT(), by: COLLEAGUE, reason, month: target?.month ?? null };
  db.places.set(slip.id, { ...placeOf(db, slip), carrySteps: [step, ...(before.carrySteps ?? [])] });
  const run = runOfSlip(db, slip);
  if (run) run.payment = summaryOfRun(db, run);
}

const shownReceipt = ({ receipt }: MockPlace): Receipt | null =>
  receipt ? { via: receipt.via, received_on: receipt.received_on, note: receipt.note, at: receipt.at, by_membership_id: receipt.by_membership_id, by: receipt.by } : null;

/** As `receipts.rs`: his own "received" ends it, and a payment with a sheet is undone only after the sheet. */
/**
 * As `receipts.rs` and `carry.rs`: his own "received" ends it, a payment with a sheet is undone only after the sheet. A
 * carried salary is taken back while its later run is open, and paid on the page of that run once it is locked.
 */
function actionsOf(status: RunPaymentItem['status'], { receipt }: MockPlace, carried: SalaryCarry | null, onLater = false): RunPaymentItem['allowed_actions'] {
  if (status === 'DUE' && carried) return onLater ? ['RECORD'] : carried.fixed ? [] : ['UNDO_CARRY'];
  if (status === 'DUE') return ['RECORD', 'CARRY'];
  if (status === 'HANDED_OVER' || status === 'NOT_RECEIVED') return carried && !onLater ? [] : ['RECORD_RECEIPT', 'UNDO'];
  return status === 'RECEIVED' && receipt?.via === 'SIGNED_SHEET' ? ['UNDO_RECEIPT'] : [];
}

function itemOf(db: PayrollDb, run: PayrollRun, slip: Payslip, facts: Facts): RunPaymentItem {
  const place = placeOf(db, slip);
  const status = statusOf(db, slip);
  const own = isOwn(db, slip);
  const carried = carriedOf(db, slip);
  const home = runOfSlip(db, slip) ?? run;
  const transfer = liveTransferOf(db, slip);
  const held = transfer?.state === 'PREPARED';
  return {
    payslip_id: slip.id,
    employee: facts(db, slip),
    amount: slip.net_amount,
    status,
    version: versionOf(place),
    due_since: status === 'DUE' ? (place.since ?? home.locked_at) : null,
    payment: place.open,
    receipt: shownReceipt(place),
    has_login: !db.withoutLogin?.has(slip.employee_id),
    allowed_actions: own || held ? [] : actionsOf(status, place, carried, home.id !== run.id),
    is_own: own,
    run_id: home.id,
    month: home.month,
    carried,
    transfer_id: transfer?.id ?? null,
  };
}

export function summaryOfRun(db: PayrollDb, run: PayrollRun): RunPaymentSummary | null {
  if (run.status !== 'LOCKED') return null;
  const slips = db.payslips.get(run.id) ?? [];
  const sum = (wanted: (slip: Payslip) => boolean) => {
    const found = isTracked(db, run) ? slips.filter(wanted) : [];
    return { people: found.length, amount: found.reduce((total, slip) => total + slip.net_amount, 0) };
  };
  const here = (slip: Payslip) => !placeOf(db, slip).carry;
  const due = sum((slip) => here(slip) && statusOf(db, slip) === 'DUE');
  const paid = sum((slip) => here(slip) && ['HANDED_OVER', 'RECEIVED'].includes(statusOf(db, slip)));
  const denied = sum((slip) => here(slip) && statusOf(db, slip) === 'NOT_RECEIVED');
  const withLater = sum((slip) => !here(slip) && slip.net_amount > 0);
  // Apart from all the other numbers: salaries of earlier months that go with this one.
  const earlier = isTracked(db, run) ? earlierOf(db, run) : [];
  const sumOf = (wanted: (slip: Payslip) => boolean) => {
    const found = earlier.filter(wanted);
    return { people: found.length, amount: found.reduce((total, slip) => total + slip.net_amount, 0) };
  };
  const earlierDue = sumOf((slip) => statusOf(db, slip) === 'DUE');
  const earlierDenied = sumOf((slip) => statusOf(db, slip) === 'NOT_RECEIVED');
  const open = due.people + denied.people + earlierDue.people + earlierDenied.people;
  return {
    state: !isTracked(db, run) ? 'NOT_TRACKED' : open === 0 ? 'DONE' : paid.people + denied.people > 0 ? 'PARTLY' : 'NOT_STARTED',
    to_pay: sum((slip) => slip.net_amount > 0),
    due,
    paid,
    not_received: denied,
    with_later: withLater,
    awaiting_receipt: sum((slip) => here(slip) && statusOf(db, slip) === 'HANDED_OVER').people,
    below_zero: sum((slip) => slip.net_amount < 0),
    ...(earlier.length > 0
      ? { earlier: { to_pay: sumOf(() => true), due: earlierDue, paid: sumOf((slip) => ['HANDED_OVER', 'RECEIVED'].includes(statusOf(db, slip))), not_received: earlierDenied } }
      : {}),
  };
}

/** What the owner of a payslip may know; undefined for a month that nobody followed. */
export function paymentOfSlip(db: PayrollDb, run: PayrollRun, slip: Payslip) {
  if (!isTracked(db, run)) return undefined;
  const { open } = placeOf(db, slip);
  // The block under the net (the server keeps it as it was at the lock; here it is read now).
  const earlier = earlierOf(db, run)
    .filter((one) => one.employee_id === slip.employee_id)
    .map((one) => ({ run_id: one.run_id, month: runOfSlip(db, one)?.month ?? '', amount: one.net_amount }));
  return { status: statusOf(db, slip), paid_on: open?.paid_on ?? null, method: open?.method ?? null, carried: carriedOf(db, slip), earlier };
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
export function step(db: PayrollDb, slip: Payslip, by: Actor, change: { pay: Omit<SalaryPayment, 'recorded_at' | 'recorded_by' | 'recorded_by_membership_id'> } | { undo: string }) {
  const me = db.people.employees[0]!;
  const person = by === 'me' ? { id: me.id, employee_code: me.employee_code, full_name_ar: me.full_name_ar, full_name_en: me.full_name_en } : by;
  const at = new Date().toISOString();
  const before = placeOf(db, slip);
  const who = { by_membership_id: '44444444-4444-4444-8444-444444444444', by: person };
  if ('undo' in change) {
    // A carried salary stays with its later run (carry.rs decision 2).
    db.places.set(slip.id, { ...before, open: null, receipt: null, since: at, events: [{ kind: 'UNDONE', at, ...who, reason: change.undo, payment: before.open! }, ...before.events] });
    return;
  }
  const payment: SalaryPayment = { ...change.pay, recorded_at: at, recorded_by: person, recorded_by_membership_id: who.by_membership_id };
  db.places.set(slip.id, { ...before, open: payment, receipt: null, since: null, events: [{ kind: 'RECORDED', at, ...who, reason: null, payment }, ...before.events] });
}

/** Somebody else records a transfer (the second browser of a test, or the demo). */
export function paidByColleague(db: PayrollDb, run: PayrollRun, slip: Payslip, paid_on = db.today): void {
  step(db, slip, COLLEAGUE, { pay: { paid_on, method: 'BANK_TRANSFER', reference: 'TRX-900', method_reason: null, note: null } });
  run.payment = summaryOfRun(db, run);
}

/** Whole days from an instant to today (the mock's today is a civil date). */
const daysSince = (db: PayrollDb, at: string) => Math.max(0, Math.round((Date.parse(`${db.today}T00:00:00Z`) - Date.parse(at.slice(0, 10) + 'T00:00:00Z')) / 86_400_000));

/**
 * As `open_payments.rs` (T-0231): the net pay of every followed locked payslip that its owner does not have, the oldest
 * month first. A salary that goes with a later one is a CARRIED row with `with_month` (T-0231 slice 2).
 */
export function openSalariesOf(db: PayrollDb, facts: Facts): OpenSalary[] {
  return db.runs
    .filter((run) => isTracked(db, run))
    .sort((a, b) => a.month.localeCompare(b.month))
    .flatMap((run) =>
      (db.payslips.get(run.id) ?? [])
        .filter((slip) => ['DUE', 'NOT_RECEIVED'].includes(statusOf(db, slip)))
        .sort((a, b) => a.employee_code.localeCompare(b.employee_code))
        .map((slip): OpenSalary => {
          const place = placeOf(db, slip);
          // T-0231 slice 2: a salary that goes with a later one is a row of its own, never in `due`.
          const carried = place.carry && statusOf(db, slip) === 'DUE' ? carriedOf(db, slip) : null;
          const status: OpenSalary['status'] = carried ? 'CARRIED' : (statusOf(db, slip) as 'DUE' | 'NOT_RECEIVED');
          const since =
            status === 'CARRIED'
              ? (place.carrySteps?.[0]?.at ?? `${db.today}T00:00:00Z`)
              : status === 'DUE'
                ? (place.since ?? run.locked_at ?? `${db.today}T00:00:00Z`)
                : (place.receipt?.at ?? `${db.today}T00:00:00Z`);
          return {
            payslip_id: slip.id,
            run_id: run.id,
            legal_entity_id: run.legal_entity_id,
            month: run.month,
            employee: facts(db, slip),
            amount: slip.net_amount,
            status,
            since,
            days_waiting: daysSince(db, since),
            is_own: isOwn(db, slip),
            with_month: carried?.month ?? null,
          };
        }),
    );
}

function openSalaryPage(db: PayrollDb, facts: Facts, url: URL) {
  const query = url.searchParams;
  const month = query.get('month');
  if (month !== null && !/^\d{4}-\d{2}$/.test(month)) return refused(400, [{ field: 'month', code: 'INVALID_FORMAT' }]);
  const q = (query.get('q') ?? '').toLowerCase();
  if (q.length > 100) return refused(400, [{ field: 'q', code: 'TOO_LONG' }]);
  const wanted = (key: string, value: string) => query.get(key) === null || query.get(key) === value;
  const rows = openSalariesOf(db, facts).filter(
    (item) =>
      wanted('legal_entity_id', item.legal_entity_id) &&
      wanted('month', item.month) &&
      wanted('status', item.status) &&
      item.days_waiting >= Number(query.get('min_days') ?? 0) &&
      (!q || [item.employee.employee_code, item.employee.full_name_ar ?? '', item.employee.full_name_en ?? ''].some((text) => text.toLowerCase().includes(q))),
  );
  const sum = (status: OpenSalary['status']) => {
    const found = rows.filter((item) => item.status === status);
    return { salaries: found.length, amount: found.reduce((total, item) => total + item.amount, 0) };
  };
  const limit = Number(query.get('limit') ?? 50);
  const from = Number(query.get('cursor') ?? 0);
  const more = from + limit < rows.length;
  return HttpResponse.json({
    due: sum('DUE'),
    not_received: sum('NOT_RECEIVED'),
    carried: sum('CARRIED'),
    people: new Set(rows.map((item) => item.employee.employee_id)).size,
    items: rows.slice(from, from + limit),
    page: { has_more: more, next_cursor: more ? String(from + limit) : null },
  });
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
    items: isTracked(db, run) ? slips.filter((slip) => slip.run_id === run.id).map((slip) => itemOf(db, run, slip, facts)) : [],
    earlier: isTracked(db, run) ? earlierOf(db, run).filter((slip) => slips.includes(slip)).map((slip) => itemOf(db, run, slip, facts)) : [],
  });

  /** The run the payslip belongs to: a salary can be paid with a later one. */
  const homeOf = (slip: Payslip, run: PayrollRun) => runOfSlip(db, slip) ?? run;

  type Action = RunPaymentItem['allowed_actions'][number];
  /** Why one person is refused: the codes of `payments.rs` and `receipts.rs`. */
  function refusalOf(run: PayrollRun, slip: Payslip, action: Action, input: object, version: number): string | null {
    const status = statusOf(db, slip);
    const place = placeOf(db, slip);
    const sheet = place.receipt?.via === 'SIGNED_SHEET';
    const carried = carriedOf(db, slip);
    const onLater = slip.run_id !== run.id;
    if (status === 'NOTHING_TO_PAY') return status;
    if ((action === 'RECORD' || action === 'CARRY') && status !== 'DUE') return 'ALREADY_PAID';
    if ((action === 'RECORD' || action === 'CARRY') && carried && !onLater) return 'CARRIED';
    if ((action === 'RECORD' || action === 'CARRY') && liveTransferOf(db, slip)?.state === 'PREPARED') return 'IN_TRANSFER';
    if (action === 'UNDO_CARRY' && carried?.fixed) return 'CARRY_FIXED';
    if (action === 'RECORD_RECEIPT' && status === 'RECEIVED') return 'ALREADY_RECEIVED';
    if ((action === 'UNDO' || action === 'UNDO_RECEIPT') && status === 'RECEIVED' && !sheet) return 'RECEIVED_BY_EMPLOYEE';
    if (action === 'UNDO' && status === 'RECEIVED') return 'RECEIPT_RECORDED';
    if (!actionsOf(status, place, carried, onLater).includes(action) || versionOf(place) !== version) return 'STALE';
    if (action === 'UNDO' && db.loans?.repaid(homeOf(slip, run), slip.employee_id)) return 'LOAN_REPAID';
    if (action !== 'RECORD_RECEIPT') return null;
    const signed = (input as SalaryReceiptInput).received_on;
    if (signed < place.open!.paid_on) return 'SHEET_BEFORE_PAYMENT';
    return place.deniedOn && signed < place.deniedOn ? 'SHEET_BEFORE_DENIAL' : null;
  }

  async function change<T extends SalaryPaymentInput | SalaryPaymentUndoInput | SalaryReceiptInput | SalaryCarryInput>(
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
    // A salary of an earlier month that goes with this run is named by its own payslip here.
    const slips = [...(db.payslips.get(run.id) ?? []), ...earlierOf(db, run)];
    const chosen = input.payslips.map(({ payslip_id }) => slips.find((slip) => slip.id === payslip_id));
    const sent = JSON.stringify(input);
    const known = db.paymentKeys.get(input.idempotency_key);
    if (known !== undefined) {
      if (known !== sent) return refused(409, [{ field: 'idempotency_key', code: 'KEY_REUSED' }]);
      return HttpResponse.json(listOf(run, chosen as Payslip[]));
    }
    const bad = chosen.flatMap((slip, index) => (slip ? (isOwn(db, slip) ? [{ field: `payslips[${index}]`, code: 'OWN_SALARY' }] : []) : [{ field: `payslips[${index}]`, code: 'NOT_IN_RUN' }]));
    if (bad.length > 0) return refused(400, bad);
    // Later runs exist and none is open: nothing can go with them (NO_OPEN_RUN).
    if (action === 'CARRY' && laterRuns(db, run).length > 0 && !laterRuns(db, run).some((one) => OPEN_RUN.has(one.status))) {
      return refused(409, [{ field: 'status', code: 'NO_OPEN_RUN' }]);
    }
    const late = (chosen as Payslip[]).flatMap((slip, index) => {
      const code = refusalOf(run, slip, action, input, input.payslips[index]!.expected_version);
      return code ? [{ field: `payslips[${index}]`, code }] : [];
    });
    if (late.length > 0) return refused(late.every(({ code }) => code.startsWith('SHEET_')) ? 400 : 409, late);
    for (const slip of chosen as Payslip[]) {
      apply(slip, input);
      if (action === 'RECORD' && 'paid_on' in input) db.loans?.paid(homeOf(slip, run), slip.employee_id, input);
      if (action === 'UNDO') db.loans?.unpaid(homeOf(slip, run), slip.employee_id);
    }
    if (action === 'RECORD' && 'paid_on' in input) recordedSingly(db, run, chosen as Payslip[], input.paid_on, input.reference ?? null, me());
    if (action === 'UNDO' && 'reason' in input) undoneSingly(db, chosen as Payslip[], input.reason, me());
    db.paymentKeys.set(input.idempotency_key, sent);
    run.payment = summaryOfRun(db, run);
    for (const slip of chosen as Payslip[]) {
      const home = runOfSlip(db, slip);
      if (home && home !== run) home.payment = summaryOfRun(db, home);
    }
    return HttpResponse.json(listOf(run, chosen as Payslip[]));
  }

  /** One step to a later salary or back, by me. */
  function carryStep(slip: Payslip, kind: 'CARRIED' | 'UNDONE', reason: string) {
    const before = placeOf(db, slip);
    const carry = kind === 'CARRIED' ? tie(db, slip) : null;
    const month = (carry?.to ? db.runs.find((run) => run.id === carry.to)?.month : targetOf(db, slip)?.month) ?? null;
    const step: SalaryCarryStep = { kind, at: CHANGED_AT(), by: me(), reason, month };
    db.places.set(slip.id, { ...before, carry, carrySteps: [step, ...(before.carrySteps ?? [])] });
  }

  /** As `GET …/carried-salaries`: any status of the run; for a locked one only those not paid yet. */
  function carriedList(run: PayrollRun): RunCarriedSalaries {
    const calculated = (db.payslips.get(run.id)?.length ?? 0) > 0;
    const items: CarriedSalary[] = earlierOf(db, run)
      .filter((slip) => run.status !== 'LOCKED' || statusOf(db, slip) === 'DUE')
      .map((slip) => {
        const carried = carriedOf(db, slip)!;
        return {
          payslip_id: slip.id,
          run_id: slip.run_id,
          month: runOfSlip(db, slip)?.month ?? '',
          employee: facts(db, slip),
          amount: slip.net_amount,
          version: versionOf(placeOf(db, slip)),
          in_run: calculated ? (db.payslips.get(run.id) ?? []).some((one) => one.employee_id === slip.employee_id) : null,
          can_undo: !carried.fixed && !isOwn(db, slip),
        };
      })
      .sort((a, b) => a.employee.employee_code.localeCompare(b.employee.employee_code) || a.month.localeCompare(b.month));
    const counted = items.filter((item) => item.in_run !== false);
    return { run_id: run.id, month: run.month, people: counted.length, amount: counted.reduce((sum, item) => sum + item.amount, 0), items };
  }

  return [
    http.get('*/v1/payroll/open-payments', ({ request }) => openSalaryPage(db, facts, new URL(request.url))),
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
    http.post('*/v1/payroll/runs/:runId/payments/carry', ({ params, request }) =>
      change<SalaryCarryInput>(params.runId, request, 'CARRY', (slip, input) => carryStep(slip, 'CARRIED', input.reason)),
    ),
    http.post('*/v1/payroll/runs/:runId/payments/carry/undo', ({ params, request }) =>
      change<SalaryPaymentUndoInput>(params.runId, request, 'UNDO_CARRY', (slip, input) => carryStep(slip, 'UNDONE', input.reason)),
    ),
    http.get('*/v1/payroll/runs/:runId/carried-salaries', ({ params }) => {
      const run = findRun(params.runId);
      if (!run) return refused(404);
      return HttpResponse.json(carriedList(run));
    }),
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
        carry_steps: placeOf(db, slip).carrySteps ?? [],
      };
      return HttpResponse.json(body);
    }),
  ];
}
