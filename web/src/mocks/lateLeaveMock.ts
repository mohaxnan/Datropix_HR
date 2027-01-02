import { http, HttpResponse, type RequestHandler } from 'msw';
import type { LateLeave, LateLeaveSum } from '@/modules/payroll/lateLeave/lateLeaveModel';
import type { PayrollDb } from './payrollHandlers';
import { matchesName, pageOf, sumOf } from './payrollMonthHandlers';

const refuse = (status: number, code: string, field?: string, why?: string) =>
  HttpResponse.json({ error: { code, message: 'mock', request_id: 'mock-request', details: field && why ? [{ field, code: why }] : [] } }, { status });

/** The sums of these rows; those with the amount 0 are counted apart. */
export const lateLeaveSum = (rows: readonly LateLeave[]): LateLeaveSum => ({ ...sumOf(rows), without_effect: rows.filter(({ amount }) => amount === 0).length });

/** Four payslips of the last locked run, synthetic amounts: too little taken, too much taken of somebody who left, one whose wage is not known, and one whose day was taken as an absence already. */
export function exampleLateLeave(db: PayrollDb): LateLeave[] {
  const run = db.runs.findLast((one) => one.status === 'LOCKED');
  if (!run) return [];
  const day = (n: number, taken_x100: number, right_x100: number) => ({ date: `${run.month}-${String(n).padStart(2, '0')}`, taken_x100, right_x100 });
  const examples = [
    { days: [day(10, 0, 100), day(11, 0, 100), day(13, 0, 50)], amount: -50_000 },
    { days: [day(20, 100, 0)], amount: 20_000 },
    { days: [day(5, 0, 100)], amount: null },
    { days: [day(7, 0, 100)], amount: 0 },
  ];
  return (db.payslips.get(run.id) ?? []).slice(0, examples.length).flatMap((slip, index): LateLeave[] => {
    const employee = db.people.employees.find((one) => one.id === slip.employee_id);
    if (!employee) return [];
    const { id, employee_code, full_name_ar, full_name_en } = employee;
    const { days, amount } = examples[index]!;
    return [
      {
        run_id: run.id,
        legal_entity_id: run.legal_entity_id,
        month: run.month,
        employee: { id, employee_code, full_name_ar, full_name_en },
        state: 'OPEN',
        days,
        taken_days_x100: days.reduce((sum, one) => sum + one.taken_x100, 0),
        right_days_x100: days.reduce((sum, one) => sum + one.right_x100, 0),
        amount,
        waits_for: index === 1 ? 'FINAL_SETTLEMENT' : 'NEXT_RUN',
        own_record: false,
        check: `check-${index}`,
        // eslint-disable-next-line datropix/logical-properties-only -- the name in the contract
        left: null,
      },
    ];
  });
}

/** `/v1/payroll/late-unpaid-leave` (T-0294). */
export function createLateLeaveHandlers(db: PayrollDb): RequestHandler[] {
  const rows = () => (db.lateLeave ??= exampleLateLeave(db));
  const rowOf = (params: Record<string, unknown>) => rows().find((row) => row.run_id === params.run && row.employee.id === params.employee);
  const LEFT = '*/v1/payroll/late-unpaid-leave/:run/:employee/left';
  return [
    http.get('*/v1/payroll/late-unpaid-leave', ({ request }) => {
      const url = new URL(request.url);
      const asked = (key: string) => url.searchParams.get(key);
      const found = rows()
        .filter(
          (row) =>
            row.state === (asked('state') ?? 'OPEN') &&
            (!asked('legal_entity_id') || row.legal_entity_id === asked('legal_entity_id')) &&
            (!asked('month') || row.month === asked('month')) &&
            (!asked('employee_id') || row.employee.id === asked('employee_id')) &&
            matchesName(row.employee, asked('q')),
        )
        .sort((a, b) => a.month.localeCompare(b.month));
      return HttpResponse.json({ sum: lateLeaveSum(found), ...pageOf(found, url) });
    }),
    http.put(LEFT, async ({ params, request }) => {
      const row = rowOf(params);
      if (!row) return refuse(404, 'NOT_FOUND');
      if (row.own_record) return refuse(403, 'FORBIDDEN', 'employee_id', 'OWN_RECORD');
      const { reason, check } = (await request.json()) as { reason: string; check: string };
      if (reason.trim().length < 10 || reason.trim().length > 300) return refuse(400, 'VALIDATION_FAILED', 'reason', 'LENGTH');
      if (row.state === 'LEFT') return refuse(409, 'CONFLICT', 'state', 'LEFT');
      if (row.check !== check) return refuse(409, 'CONFLICT', 'check', 'CHANGED');
      row.state = 'LEFT';
      row.left = { reason: reason.trim(), by: null, at: `${db.today}T09:00:00Z` };
      return HttpResponse.json(row);
    }),
    http.delete(LEFT, ({ params }) => {
      const row = rowOf(params);
      if (!row || row.state !== 'LEFT') return refuse(404, 'NOT_FOUND');
      if (row.own_record) return refuse(403, 'FORBIDDEN', 'employee_id', 'OWN_RECORD');
      row.state = 'OPEN';
      row.left = null;
      return HttpResponse.json(row);
    }),
  ];
}
