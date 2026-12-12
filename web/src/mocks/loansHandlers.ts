import { todayCivilDate } from '@datropix/date-utils';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { monthOf, shiftMonth } from '@/modules/leave/leaveModel';
import type { EarlySettlement, Loan, LoanInput } from '@/modules/loans/loanTypes';
import { MAX_INSTALLMENTS, MAX_PRINCIPAL, MIN_PRINCIPAL, NOTE_MAX, installmentPlan } from '@/modules/loans/loansModel';
import { type PeopleDb, createPeopleDb } from './peopleData';

/**
 * MSW handlers for `/v1/loans/*` (paths and shapes of the T-0122 backend `routes/loans.rs` +
 * `crates/loans/src/loans.rs`): list (company or one employee), request (straight to PENDING),
 * detail with the schedule, early settlement. `approveLoan` stands in for the approvals decision.
 * Synthetic data only.
 */

const T0 = '2026-12-01T07:00:00Z';
const pad = (n: number) => n.toString(16).padStart(12, '0');
const uuid = (prefix: string, n: number) => `${prefix}-0000-4000-8000-${pad(n)}`;

export interface LoansDb {
  people: PeopleDb;
  loans: Loan[];
  /** The employee a request without `employee_id` is for (the signed-in user; `/v1/leave/me`). */
  meEmployeeId: string;
  today: string;
  seq: number;
}

function build(db: LoansDb, employeeId: string, input: Omit<LoanInput, 'employee_id'>, status: Loan['status']): Loan {
  const plan = installmentPlan(input.principal, input.installment_count, input.first_month);
  const loan: Loan = {
    id: uuid('a0000000', ++db.seq),
    employee_id: employeeId,
    kind: input.kind,
    principal: input.principal,
    installment_count: input.installment_count,
    first_month: input.first_month,
    status,
    completed_via: null,
    approval_request_id: uuid('a1000000', db.seq),
    repaid: 0,
    outstanding: status === 'ACTIVE' ? input.principal : 0,
    note: input.note ?? null,
    installments: plan.map((item) => ({ ...item, status: 'SCHEDULED', payroll_run_id: null, closed_at: null })),
    decided_at: status === 'PENDING' ? null : T0,
    completed_at: null,
    created_at: T0,
  };
  db.loans.push(loan);
  return loan;
}

/** Installments before the current month were deducted by payroll. */
function deductPast(db: LoansDb, loan: Loan) {
  const current = monthOf(db.today);
  for (const item of loan.installments) {
    if (item.status === 'SCHEDULED' && item.due_month < current) Object.assign(item, { status: 'DEDUCTED', payroll_run_id: uuid('90000000', item.seq), closed_at: T0 });
  }
  refresh(loan, 'PAYROLL');
}

function refresh(loan: Loan, via: Loan['completed_via']) {
  const closed = loan.installments.filter((item) => item.status === 'DEDUCTED' || item.status === 'SETTLED');
  loan.repaid = closed.reduce((sum, item) => sum + item.amount, 0);
  loan.outstanding = loan.status === 'ACTIVE' ? loan.principal - loan.repaid : 0;
  if (loan.status === 'ACTIVE' && !loan.installments.some((item) => item.status === 'SCHEDULED')) {
    Object.assign(loan, { status: 'COMPLETED', outstanding: 0, completed_via: via, completed_at: T0 });
  }
}

/** Seeds: an active loan half repaid (employee 1 = "me"), a pending advance, a completed loan. */
export function createLoansDb({
  people = createPeopleDb(),
  today = todayCivilDate(),
  withLoans = true,
}: { people?: PeopleDb; today?: string; withLoans?: boolean } = {}): LoansDb {
  const db: LoansDb = { people, loans: [], meEmployeeId: people.employees[0]?.id ?? '', today, seq: 0 };
  const [first, second, third] = people.employees;
  if (!withLoans || !first || !second || !third) return db;
  const current = monthOf(today);
  deductPast(db, build(db, first.id, { kind: 'LOAN', principal: 1_200_000, installment_count: 6, first_month: shiftMonth(current, -3), note: 'ظرف عائلي' }, 'ACTIVE'));
  build(db, second.id, { kind: 'ADVANCE', principal: 500_000, installment_count: 1, first_month: shiftMonth(current, 1) }, 'PENDING');
  deductPast(db, build(db, third.id, { kind: 'LOAN', principal: 300_000, installment_count: 3, first_month: shiftMonth(current, -8) }, 'ACTIVE'));
  return db;
}

/** The approvals decision (approved): the loan becomes ACTIVE. */
export function approveLoan(db: LoansDb, loanId: string): void {
  const loan = db.loans.find((candidate) => candidate.id === loanId);
  if (loan?.status === 'PENDING') {
    Object.assign(loan, { status: 'ACTIVE', decided_at: T0 });
    refresh(loan, 'PAYROLL');
  }
}

/** What an end-of-service settlement deducts for one employee (scheduled installments of active loans). */
export function outstandingFor(db: LoansDb, employeeId: string): number {
  return db.loans
    .filter((loan) => loan.employee_id === employeeId && loan.status === 'ACTIVE')
    .flatMap((loan) => loan.installments)
    .filter((item) => item.status === 'SCHEDULED')
    .reduce((sum, item) => sum + item.amount, 0);
}

function error(status: number, code: string, details: Array<{ field: string; code: string }> = []) {
  return HttpResponse.json({ error: { code, message: 'mock', request_id: 'mock-request', details } }, { status });
}

export function createLoansHandlers(db: LoansDb): RequestHandler[] {
  const find = (id: string) => db.loans.find((loan) => loan.id === id);
  return [
    http.get('*/v1/loans', ({ request }) => {
      const query = new URL(request.url).searchParams;
      const status = query.get('status');
      const employee = query.get('employee_id');
      const items = [...db.loans].reverse().filter((loan) => (!status || loan.status === status) && (!employee || loan.employee_id === employee));
      return HttpResponse.json({ items, page: { has_more: false, next_cursor: null } });
    }),
    http.post('*/v1/loans', async ({ request }) => {
      const input = (await request.json()) as LoanInput;
      const employeeId = input.employee_id ?? db.meEmployeeId;
      const employee = db.people.employees.find((candidate) => candidate.id === employeeId);
      if (!employee) return error(422, 'VALIDATION_FAILED', [{ field: 'employee_id', code: input.employee_id ? 'NOT_FOUND' : 'NOT_LINKED' }]);
      if (employee.status !== 'ACTIVE') return error(422, 'VALIDATION_FAILED', [{ field: 'employee_id', code: 'INACTIVE' }]);
      const problems: Array<{ field: string; code: string }> = [];
      if (!(input.principal >= MIN_PRINCIPAL && input.principal <= MAX_PRINCIPAL)) problems.push({ field: 'principal', code: 'OUT_OF_RANGE' });
      if (!(input.installment_count >= 1 && input.installment_count <= MAX_INSTALLMENTS)) problems.push({ field: 'installment_count', code: 'OUT_OF_RANGE' });
      else if (input.principal < input.installment_count) problems.push({ field: 'installment_count', code: 'TOO_MANY_FOR_PRINCIPAL' });
      if (!/^\d{4}-\d{2}$/.test(input.first_month ?? '')) problems.push({ field: 'first_month', code: 'INVALID_FORMAT' });
      else if (input.first_month < monthOf(db.today)) problems.push({ field: 'first_month', code: 'IN_THE_PAST' });
      if ((input.note ?? '').length > NOTE_MAX) problems.push({ field: 'note', code: 'TOO_LONG' });
      if (problems.length > 0) return error(422, 'VALIDATION_FAILED', problems);
      return HttpResponse.json(build(db, employeeId, input, 'PENDING'), { status: 201 });
    }),
    http.get('*/v1/loans/:loanId', ({ params }) => {
      const loan = find(String(params.loanId));
      return loan ? HttpResponse.json(loan) : error(404, 'NOT_FOUND');
    }),
    http.post('*/v1/loans/:loanId/settle', ({ params }) => {
      const loan = find(String(params.loanId));
      if (!loan) return error(404, 'NOT_FOUND');
      if (loan.status !== 'ACTIVE') return error(409, 'CONFLICT', [{ field: 'status', code: 'NOT_ACTIVE' }]);
      const open = loan.installments.filter((item) => item.status === 'SCHEDULED' && !item.payroll_run_id);
      const held = loan.installments.filter((item) => item.status === 'SCHEDULED' && item.payroll_run_id);
      if (open.length === 0) return error(409, 'CONFLICT', [{ field: 'installments', code: 'NOTHING_TO_SETTLE' }]);
      for (const item of open) Object.assign(item, { status: 'SETTLED', closed_at: new Date().toISOString() });
      refresh(loan, 'EARLY_SETTLEMENT');
      const body: EarlySettlement = {
        settled_amount: open.reduce((sum, item) => sum + item.amount, 0),
        left_in_payroll: held.reduce((sum, item) => sum + item.amount, 0),
        loan,
      };
      return HttpResponse.json(body);
    }),
  ];
}
