import { http, HttpResponse, type RequestHandler } from 'msw';
import type { MyPayslipItem, SalaryAnswerInput, MySummary } from '@/modules/me/meTypes';
import type { CustodyDb } from './custodyHandlers';
import {
  type DisciplineDb,
  acknowledge,
  fileObjection,
  submitStatement,
  timelineOf,
  toMyViolation,
  withdrawObjection,
} from './disciplineHandlers';
import type { LettersDb } from './lettersHandlers';
import type { PeopleDb } from './peopleData';

/**
 * `/v1/me/*` (T-0126) for `vite --mode mock`: the signed-in user is employee 0 (as
 * `/v1/leave/me` answers); custody, letters and violations come from those modules' mock DBs, so a
 * confirmation on the home page shows on "My custody" too. Synthetic data only.
 */
export interface MeDb {
  people: PeopleDb;
  custody: CustodyDb;
  letters: LettersDb;
  discipline: DisciplineDb;
  employeeId: string | null;
  payslips: MyPayslipItem[];
  today: string;
}

function monthBefore(month: string, n: number): string {
  const [y, m] = month.split('-').map(Number) as [number, number];
  const index = y * 12 + (m - 1) - n;
  return `${Math.floor(index / 12)}-${String((index % 12) + 1).padStart(2, '0')}`;
}

function lastDay(month: string): string {
  const [y, m] = month.split('-').map(Number) as [number, number];
  return `${month}-${String(new Date(Date.UTC(y, m, 0)).getUTCDate()).padStart(2, '0')}`;
}

export function syntheticPayslips(today: string, count = 3): MyPayslipItem[] {
  const current = today.slice(0, 7);
  return Array.from({ length: count }, (_, i) => {
    const month = monthBefore(current, i + 1);
    const gross = 1_200_000 + i * 10_000;
    const deduction = 120_000 + i * 5_000;
    return {
      payslip_id: `00000000-0000-4000-8000-0000000001${String(i).padStart(2, '0')}`,
      run_id: `00000000-0000-4000-8000-0000000002${String(i).padStart(2, '0')}`,
      month,
      period_start: `${month}-01`,
      period_end: lastDay(month),
      gross_amount: gross,
      deduction_amount: deduction,
      net_amount: gross - deduction,
      locked_at: `${lastDay(month)}T12:00:00Z`,
      // The newest is still due, the one before was paid, older months were not followed.
      ...(i === 0
        ? { payment: { status: 'DUE' as const, paid_on: null, method: null } }
        : i === 1
          ? { payment: { status: 'HANDED_OVER' as const, paid_on: lastDay(month), method: 'BANK_TRANSFER' as const, receipt_via: null, can_answer: true, version: 1 } }
          : {}),
    };
  });
}

export function createMeDb(input: { people: PeopleDb; custody: CustodyDb; letters: LettersDb; discipline: DisciplineDb }): MeDb {
  const today = input.custody.today;
  return { ...input, employeeId: input.people.employees[0]?.id ?? null, payslips: syntheticPayslips(today), today };
}

export function summaryOf(db: MeDb): MySummary {
  const me = db.people.employees.find((employee) => employee.id === db.employeeId);
  if (!me) {
    return {
      employee_id: null, employee_code: null, full_name_ar: null, full_name_en: null, as_of: db.today,
      leave_balances: null, attendance_today: null, pending_requests: null, custody_open: null,
      custody_unacknowledged: null, open_violations: null, latest_payslip: null, recent_letters: null,
    };
  }
  const open = db.custody.assignments.filter((item) => item.employee_id === me.id && item.status === 'OPEN');
  return {
    employee_id: me.id,
    employee_code: me.employee_code,
    full_name_ar: me.full_name_ar,
    full_name_en: me.full_name_en,
    as_of: db.today,
    leave_balances: {
      employee_id: me.id,
      as_of: db.today,
      items: [
        { leave_type_code: 'ANNUAL', balance_rule: 'ACCRUAL', entitled_x100: 2100, adjustment_x100: 0, used_x100: 500, pending_x100: 0, available_x100: 1600 },
        { leave_type_code: 'SICK', balance_rule: 'SICK_TIERS', entitled_x100: 12000, adjustment_x100: 0, used_x100: 200, pending_x100: 0, available_x100: 11800 },
      ],
    } as MySummary['leave_balances'],
    attendance_today: { date: db.today, punch_count: 1, first_in: `${db.today}T04:58:00Z`, last_out: null },
    pending_requests: 1,
    custody_open: open.length,
    custody_unacknowledged: open.filter((item) => !item.acknowledged).length,
    open_violations: db.discipline.violations.filter((v) => v.employee_id === me.id && v.status === 'PENDING_APPROVAL').length,
    latest_payslip: db.payslips[0] ?? null,
    recent_letters: db.letters.letters.filter((letter) => letter.employee_id === me.id).slice(0, 5),
  };
}

/** The employee view, as the server sends it (T-0131): HR's internal fields left out. */
export { toMyViolation };

function notFound() {
  return HttpResponse.json({ error: { code: 'NOT_FOUND', message: 'not found', request_id: null, details: [] } }, { status: 404 });
}

function conflict(field: string, code: string) {
  return HttpResponse.json({ error: { code: 'CONFLICT', message: 'mock', request_id: null, details: [{ field, code }] } }, { status: 409 });
}

/** The employee's own case pages (T-0142): anyone else's violation is a 404. */
function myViolationHandlers(db: MeDb): RequestHandler[] {
  const mine = (id: unknown) => db.discipline.violations.find((v) => v.id === String(id) && v.employee_id === db.employeeId);
  return [
    http.get('*/v1/me/violations/:id', ({ params }) => {
      const v = mine(params.id);
      return v ? HttpResponse.json(toMyViolation(db.discipline, v)) : notFound();
    }),
    http.get('*/v1/me/violations/:id/timeline', ({ params }) => {
      const v = mine(params.id);
      return v ? HttpResponse.json(timelineOf(db.discipline, v)) : notFound();
    }),
    http.post('*/v1/me/violations/:id/statement', async ({ params, request }) => {
      const v = mine(params.id);
      if (!v) return notFound();
      const { text } = (await request.json()) as { text: string };
      const problem = submitStatement(db.discipline, v, text);
      return problem ? conflict('statement_due_on', problem) : HttpResponse.json(toMyViolation(db.discipline, v));
    }),
    http.post('*/v1/me/violations/:id/acknowledge', ({ params }) => {
      const v = mine(params.id);
      if (!v) return notFound();
      acknowledge(db.discipline, v);
      return HttpResponse.json(toMyViolation(db.discipline, v));
    }),
    http.post('*/v1/me/violations/:id/objection', async ({ params, request }) => {
      const v = mine(params.id);
      if (!v) return notFound();
      if (v.status !== 'APPROVED' || v.objection_id) return conflict('objection', 'ALREADY_OBJECTED');
      if (!v.objection_deadline || db.discipline.today > v.objection_deadline) return conflict('objection_deadline', 'OBJECTION_DEADLINE_PASSED');
      const exemption = db.discipline.exemptions.get(v.id);
      if (exemption && exemption.taken_money !== 'KEEP') return conflict('status', 'ALREADY_EXEMPTED');
      const { text } = (await request.json()) as { text: string };
      return HttpResponse.json(fileObjection(db.discipline, v.id, text), { status: 201 });
    }),
    http.post('*/v1/me/violations/:id/objection/withdraw', ({ params }) => {
      const v = mine(params.id);
      if (!v) return notFound();
      const objection = withdrawObjection(db.discipline, v);
      return objection ? HttpResponse.json(objection) : conflict('objection', 'NOT_OPEN');
    }),
  ];
}

function page<T>(items: T[], url: URL) {
  const limit = Number(url.searchParams.get('limit') ?? 50);
  const start = Number(url.searchParams.get('cursor') ?? 0);
  const slice = items.slice(start, start + limit);
  const next = start + limit < items.length ? String(start + limit) : null;
  return { items: slice, page: { has_more: next !== null, next_cursor: next } };
}

export function createMeHandlers(db: MeDb): RequestHandler[] {
  return [
    http.get('*/v1/me/summary', () => HttpResponse.json(summaryOf(db))),
    http.get('*/v1/me/payslips', ({ request }) => HttpResponse.json(page(db.employeeId ? db.payslips : [], new URL(request.url)))),
    http.get('*/v1/me/payslips/:runId', ({ params }) => {
      const slip = db.payslips.find((item) => item.run_id === params.runId);
      return slip && db.employeeId ? HttpResponse.json(slip) : notFound();
    }),
    // As `receipts.rs` answer_own: the same answer again changes nothing; his own "received" is final.
    http.post('*/v1/me/payslips/:runId/receipt', async ({ params, request }) => {
      const payment = db.payslips.find((item) => item.run_id === params.runId)?.payment;
      if (!payment || !db.employeeId) return notFound();
      const { answer, note, expected_version } = (await request.json()) as SalaryAnswerInput;
      const refused = (status: number, field: string, code: string) =>
        HttpResponse.json({ error: { code: status === 409 ? 'CONFLICT' : 'VALIDATION_FAILED', message: 'mock', request_id: null, details: [{ field, code }] } }, { status });
      if (note && answer === 'RECEIVED') return refused(400, 'note', 'NOT_ALLOWED');
      if (payment.status !== answer) {
        if (!payment.can_answer || payment.version !== expected_version) return refused(409, 'expected_version', 'STALE');
        Object.assign(payment, {
          status: answer,
          receipt_via: answer === 'RECEIVED' ? 'EMPLOYEE' : null,
          can_answer: answer !== 'RECEIVED',
          version: (payment.version ?? 0) + 1,
        });
      }
      return HttpResponse.json(payment);
    }),
    http.get('*/v1/me/payslips/:runId/pdf', ({ params }) => {
      const slip = db.payslips.find((item) => item.run_id === params.runId);
      if (!slip || !db.employeeId) {
        return HttpResponse.json({ error: { code: 'NOT_FOUND', message: 'not found', request_id: null, details: [] } }, { status: 404 });
      }
      return new HttpResponse(new Blob(['%PDF-1.7 synthetic payslip'], { type: 'application/pdf' }), {
        headers: { 'Content-Type': 'application/pdf', 'Cache-Control': 'no-store' },
      });
    }),
    http.get('*/v1/me/violations', ({ request }) => {
      const url = new URL(request.url);
      const status = url.searchParams.get('status');
      const mine = db.discipline.violations
        .filter((v) => v.employee_id === db.employeeId && (!status || v.status === status))
        .map((v) => toMyViolation(db.discipline, v));
      return HttpResponse.json(page(mine, url));
    }),
    ...myViolationHandlers(db),
  ];
}
