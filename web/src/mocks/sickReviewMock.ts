import { http, HttpResponse, type RequestHandler } from 'msw';
import type { UnderpaidSickLeave } from '@/modules/payroll/payrollTypes';
import type { PayrollDb } from './payrollHandlers';

/** `GET /v1/payroll/underpaid-sick-leave` (T-0228): two payslips of the last locked run, synthetic amounts. */
export function createSickReviewHandlers(db: PayrollDb, count = 2): RequestHandler[] {
  return [
    http.get('*/v1/payroll/underpaid-sick-leave', () => {
      const run = db.runs.findLast((one) => one.status === 'LOCKED');
      const slips = run ? (db.payslips.get(run.id) ?? []).slice(0, count) : [];
      const items = slips.flatMap((slip, index): UnderpaidSickLeave[] => {
        const employee = db.people.employees.find((one) => one.id === slip.employee_id);
        if (!run || !employee) return [];
        const { id, employee_code, full_name_ar, full_name_en } = employee;
        return [
          {
            run_id: run.id,
            month: run.month,
            employee: { id, employee_code, full_name_ar, full_name_en },
            paid_deduction: 120_000,
            right_deduction: 40_000 * index,
            difference: 120_000 - 40_000 * index,
            waits_for: index === 0 ? 'NEXT_RUN' : 'FINAL_SETTLEMENT',
          },
        ];
      });
      return HttpResponse.json({ items, total_difference: items.reduce((sum, item) => sum + item.difference, 0) });
    }),
  ];
}
