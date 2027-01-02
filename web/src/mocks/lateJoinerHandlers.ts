import type { Schemas } from '@datropix/api-client';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type { PayLine } from '@/modules/payroll/payrollTypes';
import type { PayrollDb } from './payrollHandlers';

type Item = Schemas['PayrollLateJoiner'];

const refuse = (status: number, code: string, field?: string, detail?: string) =>
  HttpResponse.json({ error: { code, message: 'mock', request_id: 'mock', details: field ? [{ field, code: detail }] : [] } }, { status });
const isOpen = (status: string) => status === 'DRAFT' || status === 'CALCULATED';

const monthName = (month: string, language: 'ar' | 'en') =>
  new Intl.DateTimeFormat(`${language}-u-ca-gregory-nu-latn`, { month: 'long', year: 'numeric', timeZone: 'UTC' }).format(new Date(`${month}-01T00:00:00Z`));

/** What a calculation adds to the payslip of somebody whose earlier month is decided to be paid. */
export function earlierMonthLines(db: PayrollDb, employeeId: string): PayLine[] {
  return (db.lateJoiners ?? [])
    .filter(({ employee, decision }) => employee.id === employeeId && decision?.decision === 'PAY' && !decision.changed)
    .map(({ month, total, decision }) => ({
      code: 'EARLIER_MONTH_PAY',
      kind: 'EARNING',
      amount: total,
      quantity: null,
      unit: null,
      rate_bp: null,
      name_ar: `أجر ${monthName(month, 'ar')}`,
      name_en: `Pay of ${monthName(month, 'en')}`,
      earlier_month: { id: decision!.id, month },
    }));
}

/** The months of people whose runs were locked without them (`late_joiners.rs` of the server); which there are is put in by the test. */
export function createLateJoinerHandlers(db: PayrollDb): RequestHandler[] {
  const at = (runId: unknown, employeeId: unknown, month: string) => {
    const run = db.runs.find(({ id }) => id === runId);
    const index = (db.lateJoiners ?? []).findIndex((one) => one.employee.id === employeeId && one.month === month);
    return { run, index, item: db.lateJoiners?.[index] };
  };
  const put = (index: number, item: Item) => {
    db.lateJoiners = db.lateJoiners!.map((one, other) => (other === index ? item : one));
    db.runs = db.runs.map((run) => (run.status === 'CALCULATED' ? { ...run, needs_recalculation: true } : run));
  };
  return [
    http.get('*/v1/payroll/runs/:run/late-joiners', ({ params }) => {
      const run = db.runs.find(({ id }) => id === params.run);
      if (!run) return refuse(404, 'NOT_FOUND');
      const slips = db.payslips.get(run.id) ?? [];
      const items = (db.lateJoiners ?? [])
        .filter(({ decision, month }) => month < run.month && (decision || isOpen(run.status)))
        .map((one) => {
          const paid = one.decision && slips.some(({ lines }) => lines.some(({ earlier_month }) => earlier_month?.id === one.decision!.id));
          return paid ? { ...one, decision: { ...one.decision!, paid_in_run_id: run.id, can_take_back: isOpen(run.status) } } : one;
        });
      return HttpResponse.json({ items });
    }),
    http.post('*/v1/payroll/runs/:run/late-joiners/:employee/decision', async ({ params, request }) => {
      const input = (await request.json()) as Schemas['LateJoinerDecisionInput'];
      const { run, index, item } = at(params.run, params.employee, input.month);
      if (!run) return refuse(404, 'NOT_FOUND');
      if (!isOpen(run.status)) return refuse(409, 'CONFLICT', 'status', 'RUN_NOT_OPEN');
      if (!item) return refuse(409, 'CONFLICT', 'employee_id', 'NOT_A_LATE_JOINER');
      if (item.decision) return refuse(409, 'CONFLICT', 'decision', 'DECIDED');
      if (input.decision === 'PAY') {
        if (item.problem) return refuse(409, 'CONFLICT', 'decision', 'CANNOT_BE_WORKED_OUT');
        if (input.check !== item.check) return refuse(409, 'CONFLICT', 'check', 'CHANGED');
      } else if ([...(input.reason ?? '').trim()].length < 10) return refuse(400, 'VALIDATION_FAILED', 'reason', 'LENGTH');
      const decided: Item = {
        ...item,
        check: null,
        problem: null,
        decision: { id: crypto.randomUUID(), decision: input.decision, reason: input.reason ?? null, decided_by: null, decided_at: new Date().toISOString(), paid_in_run_id: null, can_take_back: true, changed: false },
      };
      put(index, decided);
      return HttpResponse.json(decided);
    }),
    http.post('*/v1/payroll/runs/:run/late-joiners/:employee/take-back', async ({ params, request }) => {
      const input = (await request.json()) as Schemas['LateJoinerTakeBackInput'];
      const { run, index, item } = at(params.run, params.employee, input.month);
      if (!run || !item?.decision) return refuse(404, 'NOT_FOUND');
      if (!isOpen(run.status)) return refuse(409, 'CONFLICT', 'status', 'RUN_NOT_OPEN');
      if (item.decision.decision === 'IN_SETTLEMENT') return refuse(409, 'CONFLICT', 'decision', 'IN_SETTLEMENT');
      put(index, { ...item, decision: null, check: `again-${item.decision.id}` });
      return HttpResponse.json({ items: db.lateJoiners });
    }),
  ];
}
