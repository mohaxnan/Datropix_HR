import { http, HttpResponse, type RequestHandler } from 'msw';
import type { Schemas } from '@datropix/api-client';
import type {
  OutsidePayment,
  OutsidePaymentInput,
  OutsidePaymentItem,
  OutsidePaymentTakeBackInput,
  OutsidePayments,
} from '@/modules/payroll/outsidePayments/outsidePaymentsModel';
import { MAX_AMOUNTS, earliestDay } from '@/modules/payroll/outsidePayments/outsidePaymentsModel';
import type { PayrollRun, Payslip, PayslipEmployee } from '@/modules/payroll/payrollTypes';
import type { PayrollDb } from './payrollHandlers';

/** What was paid by hand outside a locked run, as backend `outside_payments.rs` (T-0280 S3m-3): SYNTHETIC data, the server's rules. */

export interface OutsideRecord {
  runId: string;
  employeeId: string;
  code: string;
  key: string;
  payment: OutsidePayment;
}
export interface OutsideMock {
  /** Newest first. */
  records: OutsideRecord[];
  /** false = the caller does not hold `payroll.run.pay_outside`. */
  allowed: boolean;
  /** What was sent, for tests. */
  sent: OutsidePaymentInput[];
}
export const createOutsideMock = (): OutsideMock => ({ records: [], allowed: true, sent: [] });

const ME = '0c0000aa-0000-4000-8000-0000000000aa';
const COLLEAGUE = { id: '0c0000aa-0000-4000-8000-000000000001', employee_code: 'E0900', full_name_ar: 'زميل الرواتب', full_name_en: 'Payroll Colleague' };

function refused(status: 400 | 403 | 404 | 409, details: Array<{ field: string; code: string }> = []) {
  const code = { 400: 'VALIDATION_FAILED', 403: 'FORBIDDEN', 404: 'NOT_FOUND', 409: 'CONFLICT' }[status];
  return HttpResponse.json({ error: { code, message: 'mock', request_id: 'mock-request', details } }, { status });
}

type Facts = (db: PayrollDb, slip: Payslip) => PayslipEmployee;
/** The signed-in mock user is the first employee. */
const isOwn = (db: PayrollDb, employeeId: string) => employeeId === db.people.employees[0]?.id;
const standing = (db: PayrollDb, runId: string) => db.outside.records.filter((one) => one.runId === runId && !one.payment.taken_back);

/** As `any_standing`: then the run is not reopened. */
export const paidByHand = (db: PayrollDb, runId: string) => standing(db, runId).length > 0;

function answerOf(db: PayrollDb, run: PayrollRun, facts: Facts): OutsidePayments {
  const items: OutsidePaymentItem[] = [];
  for (const slip of db.payslips.get(run.id) ?? []) {
    const byCode = new Map<string, { name_ar: string; name_en: string; amount: number }>();
    for (const one of slip.facts.outside_run ?? []) {
      const known = byCode.get(one.code);
      byCode.set(one.code, { name_ar: one.name_ar, name_en: one.name_en, amount: (known?.amount ?? 0) + one.amount });
    }
    for (const [code, one] of byCode) {
      const mine = db.outside.records.filter((record) => record.runId === run.id && record.employeeId === slip.employee_id && record.code === code);
      const payment = mine.find((record) => !record.payment.taken_back)?.payment ?? null;
      const status = payment ? 'PAID' : one.amount > 0 ? 'DUE' : 'NOTHING_TO_PAY';
      const is_own = isOwn(db, slip.employee_id);
      const action: Schemas['OutsidePaymentAction'] | null = status === 'DUE' ? 'RECORD' : status === 'PAID' ? 'TAKE_BACK' : null;
      items.push({
        employee: facts(db, slip),
        code,
        ...one,
        status,
        payment,
        taken_back: mine.filter((record) => record.payment.taken_back).map((record) => record.payment),
        allowed_actions: action && db.outside.allowed && !is_own ? [action] : [],
        is_own,
      });
    }
  }
  items.sort((a, b) => a.employee.employee_code.localeCompare(b.employee.employee_code) || a.code.localeCompare(b.code));
  const sum = (status: OutsidePaymentItem['status']) => {
    const of = items.filter((item) => item.status === status);
    return { items: of.length, amount: of.reduce((total, { amount }) => total + amount, 0) };
  };
  return { run_id: run.id, month: run.month, due: sum('DUE'), paid: sum('PAID'), items };
}

/** A colleague records it: demo seeds, and tests of what happened meanwhile. */
export function recordByColleague(db: PayrollDb, run: PayrollRun, employeeId: string, code: string, amount: number, paidOn: string): OutsideRecord {
  const record: OutsideRecord = {
    runId: run.id,
    employeeId,
    code,
    key: crypto.randomUUID(),
    payment: { id: crypto.randomUUID(), amount, paid_on: paidOn, reference: null, recorded_at: new Date().toISOString(), recorded_by_membership_id: COLLEAGUE.id, recorded_by: COLLEAGUE, taken_back: null },
  };
  db.outside.records.unshift(record);
  return record;
}

export function outsidePaymentHandlers(db: PayrollDb, facts: Facts): RequestHandler[] {
  const own = () => {
    const me = db.people.employees[0];
    return me ? { id: me.id, employee_code: me.employee_code, full_name_ar: me.full_name_ar, full_name_en: me.full_name_en ?? '' } : null;
  };
  /** The run, or why not. */
  const lockedRun = (id: unknown, changes: boolean): PayrollRun | Response => {
    const run = db.runs.find((one) => one.id === id);
    if (changes && !db.outside.allowed) return refused(403);
    if (!run) return refused(404);
    return run.status === 'LOCKED' ? run : refused(409, [{ field: 'status', code: 'RUN_NOT_LOCKED' }]);
  };
  /** An empty or a too long list, or something named twice. */
  const listProblem = (field: string, keys: readonly string[]) => {
    if (keys.length === 0) return refused(400, [{ field, code: 'REQUIRED' }]);
    if (keys.length > MAX_AMOUNTS) return refused(400, [{ field, code: 'TOO_MANY' }]);
    const twice = keys.flatMap((key, n) => (keys.indexOf(key) < n ? [{ field: `${field}[${n}]`, code: 'DUPLICATE' }] : []));
    return twice.length > 0 ? refused(400, twice) : null;
  };

  return [
    http.get('*/v1/payroll/runs/:id/outside-payments', ({ params }) => {
      const run = lockedRun(params.id, false);
      return run instanceof Response ? run : HttpResponse.json(answerOf(db, run, facts));
    }),
    http.post('*/v1/payroll/runs/:id/outside-payments/record', async ({ params, request }) => {
      const input = (await request.json()) as OutsidePaymentInput;
      db.outside.sent.push(input);
      const run = lockedRun(params.id, true);
      if (run instanceof Response) return run;
      const list = listProblem('items', input.items.map((one) => `${one.employee_id}:${one.code}`));
      if (list) return list;
      const today = new Date(Date.now() + 3 * 3_600_000).toISOString().slice(0, 10);
      if (input.paid_on > today) return refused(400, [{ field: 'paid_on', code: 'FUTURE_DATE' }]);
      if (input.paid_on < earliestDay(run.month)) return refused(400, [{ field: 'paid_on', code: 'TOO_EARLY' }]);
      const reference = input.reference?.trim() || null;
      if ((reference?.length ?? 0) > 60) return refused(400, [{ field: 'reference', code: 'TOO_LONG' }]);
      const known = db.outside.records.filter((one) => one.key === input.idempotency_key);
      if (known.length > 0) {
        const text = (rows: Array<readonly [string, string, number]>) => JSON.stringify(rows.map(String).sort());
        const same =
          text(known.map((one) => [one.employeeId, one.code, one.payment.amount])) === text(input.items.map((one) => [one.employee_id, one.code, one.expected_amount])) &&
          known.every((one) => one.runId === run.id && one.payment.paid_on === input.paid_on && one.payment.reference === reference);
        return same ? HttpResponse.json(answerOf(db, run, facts)) : refused(409, [{ field: 'idempotency_key', code: 'KEY_REUSED' }]);
      }
      const now = new Map(answerOf(db, run, facts).items.map((item) => [`${item.employee.employee_id}:${item.code}`, item]));
      const wrong = { bad: [] as Array<{ field: string; code: string }>, conflict: [] as Array<{ field: string; code: string }> };
      input.items.forEach((one, n) => {
        const item = now.get(`${one.employee_id}:${one.code}`);
        const field = `items[${n}]`;
        if (!item) wrong.bad.push({ field, code: 'NOT_IN_RUN' });
        else if (item.is_own) wrong.bad.push({ field, code: 'OWN_AMOUNT' });
        else if (item.status === 'PAID') wrong.conflict.push({ field, code: 'ALREADY_PAID' });
        else if (item.status === 'NOTHING_TO_PAY') wrong.conflict.push({ field, code: 'NOTHING_TO_PAY' });
        else if (item.amount !== one.expected_amount) wrong.conflict.push({ field, code: 'STALE' });
      });
      if (wrong.bad.length > 0) return refused(400, wrong.bad);
      if (wrong.conflict.length > 0) return refused(409, wrong.conflict);
      for (const one of input.items) {
        db.outside.records.unshift({
          runId: run.id,
          employeeId: one.employee_id,
          code: one.code,
          key: input.idempotency_key,
          payment: { id: crypto.randomUUID(), amount: one.expected_amount, paid_on: input.paid_on, reference, recorded_at: new Date().toISOString(), recorded_by_membership_id: ME, recorded_by: own(), taken_back: null },
        });
      }
      return HttpResponse.json(answerOf(db, run, facts));
    }),
    http.post('*/v1/payroll/runs/:id/outside-payments/take-back', async ({ params, request }) => {
      const input = (await request.json()) as OutsidePaymentTakeBackInput;
      const run = lockedRun(params.id, true);
      if (run instanceof Response) return run;
      const list = listProblem('payment_ids', input.payment_ids);
      if (list) return list;
      const reason = input.reason.trim();
      if ([...reason].length < 10 || [...reason].length > 300) return refused(400, [{ field: 'reason', code: 'LENGTH' }]);
      const found = input.payment_ids.map((id) => db.outside.records.find((one) => one.runId === run.id && one.payment.id === id));
      const bad = found.flatMap((one, n) => (!one ? [{ field: `payment_ids[${n}]`, code: 'NOT_IN_RUN' }] : isOwn(db, one.employeeId) ? [{ field: `payment_ids[${n}]`, code: 'OWN_AMOUNT' }] : []));
      if (bad.length > 0) return refused(400, bad);
      const repeat = ({ payment }: OutsideRecord) => payment.taken_back?.by_membership_id === ME && payment.taken_back.reason === reason;
      const stale = found.flatMap((one, n) => (one!.payment.taken_back && !repeat(one!) ? [{ field: `payment_ids[${n}]`, code: 'STALE' }] : []));
      if (stale.length > 0) return refused(409, stale);
      for (const one of found) one!.payment = { ...one!.payment, taken_back: one!.payment.taken_back ?? { at: new Date().toISOString(), by_membership_id: ME, by: own(), reason } };
      return HttpResponse.json(answerOf(db, run, facts));
    }),
  ];
}
