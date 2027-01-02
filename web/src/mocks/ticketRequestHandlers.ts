import { http, HttpResponse, type RequestHandler } from 'msw';
import { asApiObject } from '@/modules/approvals/approvalsTypes';
import type { Employee } from '@/modules/people/peopleTypes';
import { fits } from '@/modules/tickets/ticketModel';
import { TICKET_TYPE_CODE, type Ticket, type TicketForm, type TicketInput, type TicketPage, type TicketProblem, type TicketTerms } from '@/modules/tickets/ticketTypes';
import { type ApprovalsDb, MOCK_COLLEAGUE, MOCK_ME, MOCK_TYPE_DEFAULTS, assignMock, mockPersonOf, submitMockRequest } from './approvalsHandlers';
import { employeeId } from './peopleData';
import type { TicketsMock } from './ticketPolicyHandlers';

/**
 * The flight ticket requests API as the server answers it (T-0297, `payroll::tickets`): policy and costs come from
 * `ticketPolicyHandlers`, a waiting request is checked against today's policy, and the last approval of one with a problem is refused.
 * Synthetic only.
 */
export interface TicketRequestsDb {
  rows: Ticket[];
  tickets: TicketsMock;
  employees: Employee[];
  approvals: ApprovalsDb;
  today: string;
  /** What the signed-in user may do; he is the first employee. */
  may: { readAll: boolean; request: boolean; forOthers: boolean; manage: boolean; amounts: boolean };
  /** Family members for travel tickets in the file, by employee. */
  family: Map<string, number>;
  /** The month of the last locked run with a ticket of his for this year, by employee. */
  paidIn: Map<string, string>;
  /** The item "flight ticket" is off for everybody here. */
  stopped?: boolean;
  /** Why the run that carries an amount does not let it go. */
  held?: 'IN_PAYROLL' | 'BANK_FILE_EXPORTED';
}

export const createTicketRequestsDb = (parts: Pick<TicketRequestsDb, 'tickets' | 'employees' | 'approvals' | 'today'>): TicketRequestsDb => {
  const db: TicketRequestsDb = { ...parts, rows: [], may: { readAll: true, request: true, forOthers: true, manage: true, amounts: true }, family: new Map(), paidIn: new Map() };
  addTicketRequestType(parts.approvals);
  const before = parts.approvals.lastApproval;
  parts.approvals.lastApproval = (request) => {
    if (request.request_type_code !== TICKET_TYPE_CODE) return before?.(request) ?? null;
    const row = db.rows.find(({ id }) => id === request.entity_ref);
    const problem = row && offer(db, row.employee.id, row.family_members).problem;
    return problem ? { field: 'ticket', code: problem } : null;
  };
  const seen = parts.approvals.amountOf;
  parts.approvals.amountOf = (request) => {
    if (request.request_type_code !== TICKET_TYPE_CODE) return seen?.(request);
    const row = db.rows.find(({ id }) => id === request.entity_ref);
    return row && offer(db, row.employee.id, row.family_members).amount;
  };
  return db;
};

const personOf = (db: TicketRequestsDb, id: string) => db.employees.find((one) => one.id === id)!;
const mostOf = (db: TicketRequestsDb, id: string) => (db.tickets.policy.includes_family ? Math.min(db.family.get(id) ?? 0, db.tickets.policy.max_family_members) : 0);
const yearOf = (db: TicketRequestsDb) => Number(db.today.slice(0, 4));
const monthsOf = (db: TicketRequestsDb, hired: string) => {
  const [year, month, day] = [hired, db.today].map((date) => date.split('-').map(Number)).reduce((from, to) => to.map((n, i) => n - from[i]!)) as [number, number, number];
  return Math.max(0, year * 12 + month - (day < 0 ? 1 : 0));
};

/** What the policy of today says of a request (`ticket_amount::offer`). */
function offer(db: TicketRequestsDb, employee: string, family: number): { terms: TicketTerms | null; amount: number | null; problem: TicketProblem | null } {
  const stop = (problem: TicketProblem) => ({ terms: null, amount: null, problem });
  const { policy, amounts } = db.tickets;
  if (!policy.pays) return stop('NO_TICKET_POLICY');
  if (policy.pays === 'BY_CONTRACT') return stop('TICKET_BY_CONTRACT_OPEN');
  if (family > mostOf(db, employee)) return stop('TOO_MANY_FAMILY_MEMBERS');
  const { nationality } = personOf(db, employee);
  const cost = amounts.get(nationality);
  if (cost === undefined) return stop('NO_TICKET_COST');
  return { terms: { nationality, cost, policy_version: policy.version, tickets: family + 1 }, amount: cost * (family + 1), problem: null };
}

/** The decision of the request reaches the record (the server's worker does it). */
function sync(db: TicketRequestsDb) {
  for (const row of db.rows) {
    const approval = db.approvals.requests.find(({ id }) => id === row.approval_request_id);
    const status = approval?.status;
    if (row.status !== 'PENDING' || (status !== 'APPROVED' && status !== 'REJECTED' && status !== 'CANCELLED')) continue;
    Object.assign(row, { status, decided_at: approval?.decided_at ?? new Date().toISOString() });
    if (status === 'APPROVED') Object.assign(row, offer(db, row.employee.id, row.family_members));
  }
}

/** `single`: read by its number, a step of its approval chain sees the amounts without a right on runs. */
function shown(db: TicketRequestsDb, row: Ticket, single = false): Ticket {
  const own = row.employee.id === employeeId(0);
  const decides = single && db.approvals.requests.some(({ id, assignee_membership_id }) => id === row.approval_request_id && assignee_membership_id === MOCK_ME);
  const amounts = own || db.may.amounts || decides;
  const now = row.status === 'PENDING' ? offer(db, row.employee.id, row.family_members) : row;
  return {
    ...row,
    problem: now.problem,
    amounts_shown: amounts,
    terms: amounts ? now.terms : null,
    amount: amounts ? now.amount : null,
    payment: amounts ? row.payment : null,
    paid_in_month: amounts ? (db.paidIn.get(row.employee.id) ?? null) : null,
    // Never said to himself: a settlement can be prepared before he knows.
    in_settlement: row.in_settlement && !own && db.may.amounts,
    may_withdraw: row.status === 'APPROVED' && (own ? db.may.request : db.may.manage),
  };
}

const refused = (status: 400 | 403 | 404 | 409, details: Array<{ field: string; code: string }> = []) =>
  HttpResponse.json({ error: { code: status === 403 ? 'FORBIDDEN' : status === 404 ? 'NOT_FOUND' : status === 409 ? 'CONFLICT' : 'VALIDATION_FAILED', message: 'mock', request_id: 'mock', details } }, { status });
const open = (db: TicketRequestsDb, employee: string) => db.rows.some((row) => row.employee.id === employee && row.year === yearOf(db) && (row.status === 'PENDING' || row.status === 'APPROVED'));

export function createTicketRequestHandlers(db: TicketRequestsDb): RequestHandler[] {
  const person = (id: string | null | undefined) => {
    const own = !id || id === employeeId(0);
    if (own ? !db.may.request : !db.may.forOthers) return null;
    return db.employees.find((one) => one.id === (id ?? employeeId(0))) ?? null;
  };
  return [
    http.get('*/v1/payroll/tickets/form', ({ request }) => {
      sync(db);
      const employee = person(new URL(request.url).searchParams.get('employee_id'));
      if (!employee) return refused(403);
      const sees = employee.id === employeeId(0) || db.may.amounts;
      return HttpResponse.json({
        employee: refOf(employee),
        year: yearOf(db),
        stopped: db.stopped ?? false,
        already_requested: open(db, employee.id),
        problem: offer(db, employee.id, 0).problem,
        max_family_members: mostOf(db, employee.id),
        hire_date: employee.hire_date,
        service_months: monthsOf(db, employee.hire_date),
        paid_in_month: sees ? (db.paidIn.get(employee.id) ?? null) : null,
        amounts_shown: sees,
        cost: sees ? (db.tickets.amounts.get(employee.nationality) ?? null) : null,
      } satisfies TicketForm);
    }),
    http.get('*/v1/payroll/tickets', ({ request }) => {
      sync(db);
      const query = new URL(request.url).searchParams;
      const who = query.get('employee_id') ?? (db.may.readAll ? null : employeeId(0));
      const q = query.get('q')?.trim().toLowerCase();
      const found = db.rows
        .filter((row) => (!who || row.employee.id === who) && (!query.get('status') || row.status === query.get('status')))
        .filter(({ employee }) => !q || [employee.full_name_ar, employee.full_name_en].some((name) => name.toLowerCase().includes(q)))
        .toReversed();
      const start = Number(query.get('cursor') ?? 0);
      const end = start + Number(query.get('limit') ?? 50);
      const more = end < found.length;
      return HttpResponse.json({
        items: found.slice(start, end).map((row) => shown(db, row)),
        total: found.length,
        page: { has_more: more, next_cursor: more ? String(end) : null },
        may_request: db.may.request,
        may_request_for_others: db.may.forOthers,
      } satisfies TicketPage);
    }),
    http.get('*/v1/payroll/tickets/:id', ({ params }) => {
      sync(db);
      const row = db.rows.find(({ id }) => id === params.id);
      return row ? HttpResponse.json(shown(db, row, true)) : refused(404);
    }),
    http.post('*/v1/payroll/tickets', async ({ request }) => {
      sync(db);
      const input = (await request.json()) as TicketInput;
      const wrong: Array<{ field: string; code: string }> = [];
      if (input.year !== yearOf(db)) wrong.push({ field: 'year', code: 'NOT_THIS_YEAR' });
      if (input.family_members < 0 || input.family_members > 10) wrong.push({ field: 'family_members', code: 'OUT_OF_RANGE' });
      if (wrong.length > 0) return refused(400, wrong);
      const employee = person(input.employee_id);
      if (!employee) return refused(403);
      if (db.stopped) return refused(409, [{ field: 'employee_id', code: 'TICKETS_STOPPED' }]);
      if (open(db, employee.id)) return refused(409, [{ field: 'year', code: 'ONE_A_YEAR' }]);
      const { problem } = offer(db, employee.id, input.family_members);
      if (problem && problem !== 'NO_TICKET_COST') return refused(409, [{ field: problem === 'TOO_MANY_FAMILY_MEMBERS' ? 'family_members' : 'employee_id', code: problem }]);
      return HttpResponse.json(shown(db, storeTicket(db, employee, input.family_members)), { status: 201 });
    }),
    http.post('*/v1/payroll/tickets/:id/withdrawal', async ({ request, params }) => {
      sync(db);
      const { reason } = (await request.json()) as { reason: string };
      if (!fits(reason)) return refused(400, [{ field: 'reason', code: 'INVALID_LENGTH' }]);
      const row = db.rows.find(({ id }) => id === params.id);
      if (!row) return refused(404);
      if (row.employee.id === employeeId(0) ? !db.may.request : !db.may.manage) return refused(403);
      if (row.status === 'WITHDRAWN') return HttpResponse.json(shown(db, row));
      if (row.status !== 'APPROVED') return refused(409, [{ field: 'status', code: 'NOT_APPROVED' }]);
      if (row.in_settlement) return row.employee.id === employeeId(0) ? refused(403, [{ field: 'ticket_id', code: 'OWN_RECORD' }]) : refused(409, [{ field: 'status', code: 'IN_SETTLEMENT' }]);
      if (row.payment && db.held) return refused(409, [{ field: 'status', code: db.held }]);
      Object.assign(row, { status: 'WITHDRAWN', payment: null, withdrawal: { at: new Date().toISOString(), by: mockPersonOf(MOCK_ME), by_membership_id: MOCK_ME, reason: reason.trim() } });
      return HttpResponse.json(shown(db, row));
    }),
  ];
}

const refOf = ({ id, employee_code, full_name_ar, full_name_en }: Employee): Ticket['employee'] => ({ id, employee_code, full_name_ar, full_name_en });

/** Writes the record and its approvals request, as one call of the server does. */
export function storeTicket(db: TicketRequestsDb, employee: Employee, family: number, requester = MOCK_ME): Ticket {
  const id = `a2970000-0000-4000-8000-${String(db.rows.length + 1).padStart(12, '0')}`;
  const year = yearOf(db);
  const facts = { ticket_year: year, ticket_count: family + 1, family_members: family, hire_date: employee.hire_date, ticket_paid_this_year: db.paidIn.has(employee.id) };
  const now = new Date().toISOString();
  const approval = submitMockRequest(db.approvals, requester, { request_type_code: TICKET_TYPE_CODE, subject_ref: employee.id, entity_ref: id, facts: asApiObject(facts) }, now);
  approval.subject = refOf(employee);
  const row: Ticket = {
    id,
    employee: refOf(employee),
    year,
    family_members: family,
    tickets: family + 1,
    hire_date: employee.hire_date,
    service_months: monthsOf(db, employee.hire_date),
    paid_in_month: null,
    status: 'PENDING',
    problem: null,
    amounts_shown: true,
    terms: null,
    amount: null,
    payment: null,
    in_settlement: false,
    may_withdraw: false,
    approval_request_id: approval.id,
    requested_by: mockPersonOf(requester),
    requested_by_membership_id: requester,
    decided_at: null,
    withdrawal: null,
    created_at: now,
  };
  db.rows.push(row);
  return row;
}

/** An approved one with what the approval froze. */
export function approveTicket(db: TicketRequestsDb, row: Ticket, payment: Ticket['payment'] = null) {
  const at = new Date().toISOString();
  Object.assign(row, { status: 'APPROVED', decided_at: at, payment, ...offer(db, row.employee.id, row.family_members) });
  const request = db.approvals.requests.find(({ id }) => id === row.approval_request_id);
  if (request) Object.assign(request, { status: 'APPROVED', decided_at: at, current_step: null, assignee: null, assignee_membership_id: null, step_due_at: null });
}

/** The built-in request type «تذاكر الطيران», with its default path. */
function addTicketRequestType(approvals: ApprovalsDb) {
  if (approvals.types.some(({ code }) => code === TICKET_TYPE_CODE)) return;
  const at = '2026-12-01T07:00:00Z';
  const id = '10000000-0000-4000-8000-000000002970';
  approvals.types.push({ id, code: TICKET_TYPE_CODE, name_ar: 'تذاكر الطيران', name_en: 'Flight tickets', module: 'payroll', enabled: true, submit_mode: 'BOTH', created_at: at, updated_at: at, ...MOCK_TYPE_DEFAULTS });
  approvals.chains.push({
    id: '20000000-0000-4000-8000-000000002970',
    request_type_id: id,
    people: [],
    name: 'المدير المباشر',
    priority: 100,
    condition: null,
    steps: [{ actor: 'DIRECT_MANAGER', manager_level: 1, sla_days: 2, on_timeout: 'ESCALATE' }],
    active: true,
    version: 1,
    created_at: at,
    updated_at: at,
  });
}

/** A yearly policy for the employee and two of his family, and a cost for every nationality here. */
export function seedTicketPolicy(db: TicketRequestsDb) {
  db.tickets.policy = { ...db.tickets.policy, version: 2, pays: 'YEARLY', includes_family: true, max_family_members: 2 };
  for (const { nationality } of db.employees) db.tickets.amounts.set(nationality, 1_500_00);
  for (const { id } of db.employees.slice(0, 4)) db.family.set(id, 3);
}

/** The demo company: one waits for my decision, one is approved and in a run, one was cancelled. */
export function seedTickets(db: TicketRequestsDb) {
  seedTicketPolicy(db);
  const [, colleague, third, fourth] = db.employees as [Employee, Employee, Employee, Employee];
  const waiting = storeTicket(db, colleague, 2, MOCK_COLLEAGUE);
  const request = db.approvals.requests.find(({ id }) => id === waiting.approval_request_id);
  if (request) assignMock(request, MOCK_ME);
  const month = db.today.slice(0, 7);
  db.paidIn.set(third.id, month);
  approveTicket(db, storeTicket(db, third, 1), { run_id: '90000000-0000-4000-8000-000000000001', month, way: 'IN_RUN' });
  const cancelled = storeTicket(db, fourth, 0);
  approveTicket(db, cancelled);
  Object.assign(cancelled, { status: 'WITHDRAWN', withdrawal: { at: new Date().toISOString(), by: mockPersonOf(MOCK_ME), by_membership_id: MOCK_ME, reason: 'يقضي إجازته داخل المملكة هذه السنة' } });
}
