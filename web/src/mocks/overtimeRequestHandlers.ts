import { addDays } from '@datropix/date-utils';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { asApiObject } from '@/modules/approvals/approvalsTypes';
import type { Employee } from '@/modules/people/peopleTypes';
import { isoWeekday, saudiDateOf, saudiTimeOf, toSaudiInstant } from '@/modules/time/timeModel';
import {
  type AttendanceDay,
  OVERTIME_REQUEST_TYPE_CODE,
  type OvertimeRequest,
  type OvertimeRequestInput,
  type OvertimeRequestPreview,
  type OvertimeRequestProblem,
  type Shift,
} from '@/modules/time/timeTypes';
import { MOCK_COLLEAGUE, MOCK_ME, MOCK_TYPE_DEFAULTS, assignMock, submitMockRequest } from './approvalsHandlers';
import type { OvertimePolicyProblem } from '@/modules/time/policies/policyModel';
import { employeeId } from './peopleData';
import type { TimeDb } from './timeHandlers';
import { overtimePolicyCheck } from './timePoliciesHandlers';

/**
 * The T-0207 slice 2 overtime request API as the server answers it (same paths, shapes and refusals as the
 * contract): what attendance counted on the day, whether it counts overtime at all, what an approval does, and the
 * withdrawal. The sheet mock reads the approved minutes to offer the smaller number. Synthetic only.
 */

export interface OvertimeRequestDb {
  rows: OvertimeRequest[];
  /** What an approval does on a day (the sheet of its month may be confirmed, or salaries may not read it). */
  effect: (date: string) => OvertimeRequestPreview['effect'];
  /** Employees whose pattern counts no overtime, and those whose pattern accepts it by itself. */
  notCounted: Set<string>;
  byPattern: Set<string>;
}

export const createOvertimeRequestDb = (): OvertimeRequestDb => ({
  rows: [],
  effect: () => 'SHEET',
  notCounted: new Set(),
  byPattern: new Set(),
});

/** In the mock a day counts overtime from 30 minutes after 17:00 (the sheet mock uses the same rule). */
export const OVERTIME_MIN_MINUTES = 30;
const DAY_END = 17 * 60;

/** The overtime attendance counts on a computed day. */
export function workedOvertime(day: Pick<AttendanceDay, 'status' | 'check_in' | 'check_out'>): number {
  if (day.status !== 'PRESENT' || !day.check_in || !day.check_out) return 0;
  const [h, m] = saudiTimeOf(day.check_out).split(':').map(Number) as [number, number];
  const beyond = h * 60 + m - DAY_END;
  return beyond >= OVERTIME_MIN_MINUTES ? beyond : 0;
}

const uuid = (n: number) => `89000000-0000-4000-8000-${n.toString(16).padStart(12, '0')}`;

/** The decision of the approvals request reaches the record (the server's worker does it). */
export function syncOvertimeRequests(db: TimeDb) {
  for (const row of db.overtime.rows) {
    if (row.status !== 'PENDING') continue;
    const approval = db.approvals?.requests.find((request) => request.id === row.approval_request_id);
    if (approval?.status === 'APPROVED' || approval?.status === 'REJECTED' || approval?.status === 'CANCELLED') {
      row.status = approval.status;
      row.decided_at = approval.decided_at ?? new Date().toISOString();
    }
  }
}

/** The minutes an approved request asks for on the day; null = none (what the sheet offers is the smaller one). */
export function approvedOvertime(db: TimeDb, employee: string, date: string): number | null {
  syncOvertimeRequests(db);
  return db.overtime.rows.find((row) => row.employee_id === employee && row.work_date === date && row.status === 'APPROVED')?.minutes ?? null;
}

class Refusal extends Error {
  readonly status: number;
  readonly code: string;
  readonly details: Array<{ field: string; code: string }>;
  constructor(status: number, code: string, details: Array<{ field: string; code: string }> = []) {
    super(code);
    this.status = status;
    this.code = code;
    this.details = details;
  }
}
const invalid = (field: string, code: string) => new Refusal(400, 'VALIDATION_FAILED', [{ field, code }]);

async function guard(run: () => Response | Promise<Response>): Promise<Response> {
  try {
    return await run();
  } catch (error) {
    if (!(error instanceof Refusal)) throw error;
    const { status, code, details } = error;
    return HttpResponse.json({ error: { code, message: code, request_id: '0b8e6f5c-1d2a-4c3b-9e8f-7a6b5c4d3e2f', details } }, { status });
  }
}

const REFUSED: Record<OvertimeRequestProblem, () => Refusal> = {
  NOT_COUNTED: () => invalid('work_date', 'NOT_COUNTED'),
  ON_LEAVE: () => invalid('work_date', 'ON_LEAVE'),
  BELOW_MINIMUM: () => invalid('minutes', 'BELOW_MINIMUM'),
  ALREADY_ASKED: () => new Refusal(409, 'CONFLICT', [{ field: 'work_date', code: 'ALREADY_ASKED' }]),
};

/** The field of each policy refusal (backend `OvertimePolicyProblem::refusal`). */
const POLICY_PROBLEM_SERVER_FIELD: Record<OvertimePolicyProblem, string> = {
  NO_POLICY: 'employee_id',
  DAY_NOT_OVER: 'work_date',
  TWO_PUNCHES_MISSING: 'work_date',
  SHIFT_NOT_COMPLETE: 'work_date',
  OVER_DAILY_LIMIT: 'minutes',
  OVER_WEEKLY_LIMIT: 'minutes',
  OVER_MONTHLY_LIMIT: 'minutes',
};

export function createOvertimeRequestHandlers(
  db: TimeDb,
  shiftFor: (employee: Employee, date: string) => Shift | null,
  dayOf: (employee: Employee, date: string) => AttendanceDay,
): RequestHandler[] {
  const person = (id: string | null | undefined) => {
    const found = db.employees.find((employee) => employee.id === (id ?? employeeId(0)));
    if (!found) throw new Refusal(404, 'NOT_FOUND');
    return found;
  };

  function preview(employee: Employee, date: string, minutes: number | null): OvertimeRequestPreview {
    syncOvertimeRequests(db);
    if (date > addDays(db.today, 62)) throw invalid('work_date', 'TOO_FAR_AHEAD');
    if (minutes !== null && (!Number.isInteger(minutes) || minutes < 1 || minutes > 1440)) throw invalid('minutes', 'INVALID_VALUE');
    const counted = date >= employee.hire_date && shiftFor(employee, date) !== null && !db.overtime.notCounted.has(employee.id);
    const asked = db.overtime.rows.some(
      (row) => row.employee_id === employee.id && row.work_date === date && (row.status === 'PENDING' || row.status === 'APPROVED'),
    );
    let problem: OvertimeRequestProblem | null = null;
    if (!counted) problem = 'NOT_COUNTED';
    else if (db.leave.has(`${employee.id}|${date}`)) problem = 'ON_LEAVE';
    else if (asked) problem = 'ALREADY_ASKED';
    else if (minutes !== null && minutes < OVERTIME_MIN_MINUTES) problem = 'BELOW_MINIMUM';
    const askedBetween = (from: string, to: string) =>
      db.overtime.rows
        .filter((row) => row.employee_id === employee.id && row.work_date >= from && row.work_date <= to && (row.status === 'PENDING' || row.status === 'APPROVED'))
        .reduce((sum, row) => sum + row.minutes, 0);
    const policyAnswer = problem
      ? { problem: null, policy: null }
      : overtimePolicyCheck(db.policies, employee, { date, minutes, today: db.today, day: date < db.today ? dayOf(employee, date) : null, asked: askedBetween });
    return {
      employee_id: employee.id,
      work_date: date,
      worked_minutes: counted && date < db.today ? workedOvertime(dayOf(employee, date)) : null,
      min_minutes: counted ? OVERTIME_MIN_MINUTES : null,
      counted_without_request: db.overtime.byPattern.has(employee.id),
      problem,
      effect: db.overtime.effect(date),
      policy_problem: policyAnswer.problem,
      policy: policyAnswer.policy,
    };
  }

  return [
    http.get('*/v1/time/overtime-requests/preview', ({ request }) =>
      guard(() => {
        const query = new URL(request.url).searchParams;
        const minutes = query.get('minutes');
        return HttpResponse.json(preview(person(query.get('employee_id')), query.get('work_date') ?? '', minutes === null ? null : Number(minutes)));
      }),
    ),
    http.get('*/v1/time/overtime-requests', ({ request }) => {
      syncOvertimeRequests(db);
      const query = new URL(request.url).searchParams;
      const limit = Number(query.get('limit') ?? 50);
      const offset = Number(query.get('cursor') ?? 0) || 0;
      const rows = db.overtime.rows
        .filter(
          (row) => (!query.get('employee_id') || row.employee_id === query.get('employee_id')) && (!query.get('status') || row.status === query.get('status')),
        )
        .sort((a, b) => b.work_date.localeCompare(a.work_date) || b.id.localeCompare(a.id));
      const has_more = offset + limit < rows.length;
      return HttpResponse.json({ items: rows.slice(offset, offset + limit), page: { has_more, next_cursor: has_more ? String(offset + limit) : null } });
    }),
    http.get('*/v1/time/overtime-requests/:id', ({ params }) =>
      guard(() => {
        syncOvertimeRequests(db);
        const row = db.overtime.rows.find((candidate) => candidate.id === params.id);
        if (!row) throw new Refusal(404, 'NOT_FOUND');
        return HttpResponse.json(row);
      }),
    ),
    http.post('*/v1/time/overtime-requests', ({ request }) =>
      guard(async () => {
        const body = (await request.json()) as OvertimeRequestInput;
        const employee = person(body.employee_id);
        if (!body.reason.trim() || body.reason.trim().length > 500) throw invalid('reason', 'INVALID_VALUE');
        const checked = preview(employee, body.work_date, body.minutes);
        if (checked.problem) throw REFUSED[checked.problem]();
        if (checked.policy_problem) throw invalid(POLICY_PROBLEM_SERVER_FIELD[checked.policy_problem], checked.policy_problem);
        return HttpResponse.json(storeOvertimeRequest(db, employee, body, checked.worked_minutes), { status: 201 });
      }),
    ),
    http.post('*/v1/time/overtime-requests/:id/withdrawal', ({ request, params }) =>
      guard(async () => {
        syncOvertimeRequests(db);
        const { reason } = (await request.json()) as { reason: string };
        if (reason.trim().length < 3 || reason.trim().length > 300) throw invalid('reason', 'INVALID_LENGTH');
        const row = db.overtime.rows.find((candidate) => candidate.id === params.id);
        if (!row) throw new Refusal(404, 'NOT_FOUND');
        if (row.status === 'WITHDRAWN') return HttpResponse.json(row);
        if (row.status !== 'APPROVED') throw new Refusal(409, 'CONFLICT', [{ field: 'status', code: 'NOT_APPROVED' }]);
        if (row.employee_id === employeeId(0) && row.work_date <= db.today) {
          throw new Refusal(403, 'FORBIDDEN', [{ field: 'overtime_request_id', code: 'OWN_RECORD' }]);
        }
        row.status = 'WITHDRAWN';
        row.withdrawal = { withdrawn_at: new Date().toISOString(), withdrawn_by_membership_id: MOCK_ME, reason: reason.trim() };
        return HttpResponse.json(row);
      }),
    ),
  ];
}

/** Writes the record and its approvals request, as one call of the server does. */
export function storeOvertimeRequest(
  db: TimeDb,
  employee: Employee,
  input: Pick<OvertimeRequestInput, 'work_date' | 'minutes' | 'reason'>,
  worked: number | null,
  requester = MOCK_ME,
): OvertimeRequest {
  db.seq += 1;
  const id = uuid(db.seq);
  const facts = { work_date: input.work_date, minutes: input.minutes, ...(worked === null ? {} : { worked_minutes: worked }) };
  let approval_request_id: string | null = null;
  if (db.approvals) {
    const approval = submitMockRequest(
      db.approvals,
      requester,
      { request_type_code: OVERTIME_REQUEST_TYPE_CODE, subject_ref: employee.id, entity_ref: id, facts: asApiObject(facts) },
      new Date().toISOString(),
    );
    const { employee_code, full_name_ar, full_name_en } = employee;
    approval.subject = employee.id === employeeId(0) ? approval.requester : { id: employee.id, employee_code, full_name_ar, full_name_en };
    approval_request_id = approval.id;
  }
  const row: OvertimeRequest = {
    id,
    employee_id: employee.id,
    work_date: input.work_date,
    minutes: input.minutes,
    worked_minutes: worked,
    reason: input.reason.trim(),
    status: 'PENDING',
    approval_request_id,
    requested_by_membership_id: requester,
    decided_at: null,
    withdrawal: null,
    created_at: new Date().toISOString(),
  };
  db.overtime.rows.push(row);
  return row;
}

/** The built-in request type «طلب عمل إضافي», with its default path (the company changes it in the designer). */
export function addOvertimeRequestType(db: TimeDb) {
  const { approvals } = db;
  if (!approvals || approvals.types.some((type) => type.code === OVERTIME_REQUEST_TYPE_CODE)) return;
  const at = '2026-12-01T07:00:00Z';
  const id = '10000000-0000-4000-8000-000000002072';
  approvals.types.push({
    id,
    code: OVERTIME_REQUEST_TYPE_CODE,
    name_ar: 'طلب عمل إضافي',
    name_en: 'Overtime request',
    module: 'time',
    enabled: true,
    submit_mode: 'BOTH',
    created_at: at,
    updated_at: at,
    ...MOCK_TYPE_DEFAULTS,
  });
  approvals.chains.push({
    id: '20000000-0000-4000-8000-000000002072',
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

/**
 * The demo company: a colleague worked two hours after a past day of this month and had one hour approved (the
 * sheet offers one), and asks for a coming day, waiting for my decision; I ask for a coming day too.
 */
export function seedOvertimeRequests(db: TimeDb) {
  const [me, colleague] = db.employees.filter((employee) => employee.status === 'ACTIVE') as [Employee, Employee];
  const workday = (date: string, step: 1 | -1): string => ([1, 2, 3, 4, 7].includes(isoWeekday(date)) ? date : workday(addDays(date, step), step));
  const approve = (row: OvertimeRequest) => {
    const request = db.approvals?.requests.find((candidate) => candidate.id === row.approval_request_id);
    if (request) Object.assign(request, { status: 'APPROVED', decided_at: new Date().toISOString(), current_step: null, assignee_membership_id: null, assignee: null });
  };
  const past = workday(addDays(db.today, -2), -1);
  const out = db.punches.find((punch) => punch.employee_id === colleague.id && punch.direction === 'OUT' && saudiDateOf(punch.punched_at) === past);
  if (out && past.slice(0, 7) === db.today.slice(0, 7)) {
    out.punched_at = new Date(toSaudiInstant(past, '19:00')).toISOString();
    approve(storeOvertimeRequest(db, colleague, { work_date: past, minutes: 60, reason: 'إقفال المخزون الشهري' }, 120, MOCK_COLLEAGUE));
  }
  storeOvertimeRequest(db, me, { work_date: workday(addDays(db.today, 4), 1), minutes: 120, reason: 'تسليم تقرير نهاية الربع' }, null, MOCK_ME);
  const waiting = storeOvertimeRequest(db, colleague, { work_date: workday(addDays(db.today, 5), 1), minutes: 180, reason: 'جرد المستودع' }, null, MOCK_COLLEAGUE);
  const approval = db.approvals?.requests.find((request) => request.id === waiting.approval_request_id);
  if (approval) assignMock(approval, MOCK_ME);
}
