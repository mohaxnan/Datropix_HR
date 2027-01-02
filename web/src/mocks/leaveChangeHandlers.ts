import { addDays, isCivilDate } from '@datropix/date-utils';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { asApiObject } from '@/modules/approvals/approvalsTypes';
import { LEAVE_CHANGE_TYPE_CODE } from '@/modules/leave/leaveChangeModel';
import type { LeaveChange, LeaveChangeInput, LeaveChangeKind, LeaveChangePreview, LeaveNotBack, LeaveRequest } from '@/modules/leave/leaveTypes';
import { type ApprovalsDb, MOCK_COLLEAGUE, MOCK_ME, MOCK_TYPE_DEFAULTS, submitMockRequest } from './approvalsHandlers';
import { type LeaveDb, MockError, balancesOf, conflict, countDays, findType, guard, holidayOn, invalid, nextServiceYearStart, seed, syncStatus, x100 } from './leaveHandlers';

/**
 * T-0153: changing an approved leave, as the contract says it: which changes the reader may send (`follow_ups`), the
 * preview, the request with its approval, and what the approval does to the leave. The reader sends for himself
 * (`db.me`) and, unless `forOthers` is false, for everybody else.
 */
export interface LeaveChangesDb {
  items: LeaveChange[];
  /** `leave.return_confirmation_required`; absent = true, the default of the server. */
  confirmReturn?: boolean;
  /** Codes of `leave.return_confirmation_types`; absent = the default. */
  confirmTypes?: readonly string[];
  /** `leave.follow_up_days`; absent = 2. */
  followUpDays?: number;
  /** The reader holds `leave.request.submit_on_behalf` with everybody in scope; absent = true. */
  forOthers?: boolean;
  /** The first punch after a leave, by leave id. */
  firstPunch?: Record<string, string>;
}

const T0 = '2026-12-01T07:00:00Z';
const uuid = (prefix: string, n: number) => `${prefix}-0000-4000-8000-${n.toString(16).padStart(12, '0')}`;
const store = (db: LeaveDb): LeaveChangesDb => (db.changes ??= { items: [] });
const isOff = (db: LeaveDb, date: string, employee: string) => [5, 6].includes(new Date(`${date}T00:00:00Z`).getUTCDay()) || holidayOn(db, date, employee);

/** The type `leave_change` with the chain of a leave: the manager, then HR. */
export function addLeaveChangeType(approvals: ApprovalsDb) {
  if (approvals.types.some((type) => type.code === LEAVE_CHANGE_TYPE_CODE)) return;
  const id = uuid('10000000', 98);
  approvals.types.push({
    id,
    code: LEAVE_CHANGE_TYPE_CODE,
    name_ar: 'تغيير إجازة معتمدة',
    name_en: 'Change of an approved leave',
    module: 'leave',
    enabled: true,
    submit_mode: 'BOTH',
    created_at: T0,
    updated_at: T0,
    ...MOCK_TYPE_DEFAULTS,
  });
  approvals.chains.push({
    id: uuid('20000000', 98),
    request_type_id: id,
    name: 'المدير ثم الموارد البشرية',
    priority: 100,
    condition: null,
    steps: [
      { actor: 'DIRECT_MANAGER', manager_level: 1, sla_days: 3, on_timeout: 'ESCALATE' },
      { actor: 'ROLE', role_code: 'hr_admin', sla_days: 0, on_timeout: 'ESCALATE' },
    ],
    active: true,
    version: 1,
    created_at: T0,
    updated_at: T0,
  });
}

/** The types of `leave.return_confirmation_types`. */
const isConfirmed = (db: LeaveDb, leave: LeaveRequest) => (store(db).confirmTypes ?? ['ANNUAL']).includes(leave.leave_type_code);
const daysOf = (db: LeaveDb, leave: LeaveRequest, end: string) => countDays(db, findType(db, leave.leave_type_code), leave.start_date, end, leave.employee_id).days;

/** The approval decided: the change follows it, and an approved one moves the leave once. */
function sync(db: LeaveDb) {
  for (const change of store(db).items) {
    if (change.status !== 'PENDING') continue;
    const leave = db.requests.find((request) => request.id === change.leave_request_id);
    // HR took the leave back: its open change is closed with it.
    if (leave && leave.status !== 'APPROVED') {
      Object.assign(change, { status: 'CANCELLED', decided_at: `${db.today}T09:30:00Z` });
      continue;
    }
    const approval = db.approvals?.requests.find((request) => request.id === change.approval_request_id);
    if (!leave || !approval || !(approval.status === 'APPROVED' || approval.status === 'REJECTED' || approval.status === 'CANCELLED')) continue;
    Object.assign(change, { status: approval.status, decided_at: approval.decided_at ?? T0 });
    if (approval.status !== 'APPROVED') continue;
    if (change.kind === 'CANCEL') leave.status = 'CANCELLED';
    else {
      if (change.end_date_after && change.end_date_after !== leave.end_date) {
        const days = daysOf(db, leave, change.end_date_after);
        Object.assign(leave, { end_date: change.end_date_after, days, days_x100: days * 100 });
      }
      if (change.return_date) leave.returned_on = change.return_date;
    }
  }
}

const openOf = (db: LeaveDb, leave: LeaveRequest) => store(db).items.find((change) => change.leave_request_id === leave.id && change.status === 'PENDING') ?? null;

function followUps(db: LeaveDb, leave: LeaveRequest): LeaveChangeKind[] {
  const own = leave.employee_id === db.me;
  const { confirmReturn = true, followUpDays = 2, forOthers = true } = store(db);
  if (leave.status !== 'APPROVED' || (!own && !forOthers) || openOf(db, leave) || db.uncounted.has(leave.id)) return [];
  const inTime = db.today <= addDays(leave.end_date, followUpDays);
  const unconfirmed = confirmReturn && isConfirmed(db, leave) && !leave.returned_on;
  const kinds: LeaveChangeKind[] = [];
  if (!own || db.today < leave.start_date) kinds.push('CANCEL');
  if (leave.half_day || leave.returned_on) return kinds;
  if (leave.start_date < leave.end_date && db.today >= leave.start_date && (!own || inTime)) kinds.push('EARLY_RETURN');
  if (!own || inTime || unconfirmed) kinds.push('EXTEND');
  if (db.today > leave.end_date && unconfirmed) kinds.push('CONFIRM_RETURN');
  return kinds;
}

/** A leave row with what is said of its changes. */
export function withChanges(db: LeaveDb, leave: LeaveRequest): LeaveRequest {
  sync(db);
  const now = db.requests.find((request) => request.id === leave.id) ?? leave;
  const open = openOf(db, now);
  return {
    ...leave,
    status: now.status,
    end_date: now.end_date,
    days: now.days,
    ...(now.days_x100 === undefined ? {} : { days_x100: now.days_x100 }),
    ...(now.returned_on ? { returned_on: now.returned_on } : {}),
    follow_ups: followUps(db, now),
    ...(open ? { open_change: { id: open.id, kind: open.kind } } : {}),
  };
}

/** What is asked, checked like the server: the last day of the leave with the change (null = cancelled) and the preview. */
function check(db: LeaveDb, leave: LeaveRequest, input: LeaveChangeInput): { end: string | null; preview: LeaveChangePreview } {
  if (leave.employee_id !== db.me && store(db).forOthers === false) throw new MockError(403, 'FORBIDDEN');
  if (leave.status !== 'APPROVED') throw conflict('status', 'NOT_APPROVED');
  if (openOf(db, leave)) throw conflict('kind', 'CHANGE_OPEN');
  if (!followUps(db, leave).includes(input.kind)) throw conflict('kind', 'NOT_OPEN');
  const field = input.kind === 'EXTEND' ? 'end_date' : 'return_date';
  for (const other of ['end_date', 'return_date'] as const) if (input[other] && (input.kind === 'CANCEL' || other !== field)) throw invalid(other, 'NOT_EXPECTED');
  let end: string | null = leave.end_date;
  if (input.kind === 'CANCEL') end = null;
  else {
    const date = input[field] ?? '';
    if (!date) throw invalid(field, 'REQUIRED');
    if (!isCivilDate(date)) throw invalid(field, 'INVALID_VALUE');
    if (input.kind === 'EARLY_RETURN' ? date <= leave.start_date || date > leave.end_date : date <= leave.end_date) throw invalid(field, 'OUT_OF_RANGE');
    if (input.kind === 'CONFIRM_RETURN' && date > db.today) throw invalid(field, 'IN_FUTURE');
    if (input.kind === 'EXTEND') end = date;
    if (input.kind === 'EARLY_RETURN') end = addDays(date, -1);
  }
  const before = x100(leave);
  const after = end === null ? 0 : end === leave.end_date ? before : daysOf(db, leave, end) * 100;
  if (end !== null && after === 0) throw invalid('end_date', 'NO_LEAVE_DAYS');
  const type = findType(db, leave.leave_type_code);
  const person = db.employees.find((employee) => employee.id === leave.employee_id)!;
  if (input.kind === 'EXTEND' && end) {
    const last = end;
    const others = db.requests.filter((r) => r.id !== leave.id && r.employee_id === leave.employee_id && (r.status === 'PENDING' || r.status === 'APPROVED'));
    if (others.some((r) => r.start_date <= last && r.end_date > leave.end_date)) throw conflict('end_date', 'OVERLAPS');
    if (type.max_days && after / 100 > type.max_days) throw invalid('end_date', 'ABOVE_MAX_DAYS');
    if (type.balance_rule === 'ACCRUAL') {
      const until = db.annualAvailability === 'FULL_YEAR' ? nextServiceYearStart(person.hire_date, last) : last;
      const left = balancesOf(db, person, until).find((balance) => balance.leave_type_code === type.code)?.available_x100 ?? 0;
      if (after - before > left) throw invalid('end_date', 'INSUFFICIENT_BALANCE');
    }
  }
  const available = balancesOf(db, person).find((balance) => balance.leave_type_code === type.code)?.available_x100;
  const ends = end === null ? null : [end, leave.end_date].sort();
  const [from, to] = ends ? [addDays(ends[0]!, 1), ends[1]!] : [leave.start_date, leave.end_date];
  const runs = from > to ? [] : db.payRuns.filter((run) => run.period_start <= to && run.period_end >= from);
  if (type.balance_rule === 'SICK_TIERS' && runs.some((run) => run.status === 'LOCKED')) throw conflict('pay_run', 'PAYROLL_LOCKED');
  return {
    end,
    preview: {
      kind: input.kind,
      start_date: leave.start_date,
      end_date_before: leave.end_date,
      end_date_after: end,
      days_before_x100: before,
      days_after_x100: after,
      balance: available === undefined ? null : { as_of: db.today, available_before_x100: available, available_after_x100: available - (after - before) },
      pay_runs: runs,
      pay_may_differ: runs.some((run) => run.status === 'LOCKED'),
    },
  };
}

const personOf = (db: LeaveDb, id: string) => {
  const person = db.employees.find((employee) => employee.id === id)!;
  return { id: person.id, employee_code: person.employee_code, full_name_ar: person.full_name_ar, full_name_en: person.full_name_en ?? '' };
};

/** Sends a change, as the handler does; the demo and the tests seed with it. */
export function sendLeaveChange(db: LeaveDb, leave: LeaveRequest, input: LeaveChangeInput, requester = MOCK_ME, byPunch = false): LeaveChange {
  const { end, preview } = check(db, leave, input);
  const reason = input.reason?.trim() || null;
  if (!reason && !byPunch && (input.kind === 'CANCEL' || leave.employee_id !== db.me)) throw invalid('reason', 'REQUIRED');
  if (reason && ([...reason].length < 10 || [...reason].length > 300)) throw invalid('reason', 'LENGTH');
  const changes = store(db).items;
  const id = uuid('7c000000', changes.length + 1);
  const moved = preview.days_after_x100 - preview.days_before_x100;
  const at = `${db.today}T08:00:00Z`;
  const facts = {
    leave_request_id: leave.id,
    kind: input.kind,
    leave_type_code: leave.leave_type_code,
    days: Math.ceil(Math.abs(moved) / 100),
    pay_may_differ: preview.pay_may_differ,
    start_date: leave.start_date,
    end_date_before: leave.end_date,
    ...(end === null ? {} : { end_date_after: end }),
    ...(input.return_date ? { return_date: input.return_date } : {}),
  };
  const approval = db.approvals
    ? submitMockRequest(db.approvals, requester, { request_type_code: LEAVE_CHANGE_TYPE_CODE, subject_ref: leave.employee_id, entity_ref: id, facts: asApiObject(facts) }, at)
    : null;
  const change: LeaveChange = {
    id,
    leave_request_id: leave.id,
    employee_id: leave.employee_id,
    employee: personOf(db, leave.employee_id),
    leave_type_code: leave.leave_type_code,
    kind: input.kind,
    start_date: leave.start_date,
    end_date_before: leave.end_date,
    end_date_after: end,
    return_date: input.return_date ?? null,
    days_change_x100: moved,
    reason,
    status: 'PENDING',
    not_applied: null,
    opened_by_punch: byPunch,
    approval_request_id: approval?.id ?? uuid('40000000', 9000 + changes.length),
    requested_by_membership_id: requester,
    decided_at: null,
    created_at: at,
  };
  changes.push(change);
  return change;
}

/** The demo: my leave that runs, mine to come with a waiting cancellation, and two colleagues who are not back (one opened by a punch). */
export function seedLeaveChanges(db: LeaveDb) {
  const day = (n: number) => addDays(db.today, n);
  const [mine, second, third] = db.employees;
  if (!mine || !second || !third) return;
  const add = (employee: string, from: number, to: number) => {
    seed(db, employee, 'ANNUAL', day(from), day(to), 'APPROVED');
    return db.requests.at(-1)!;
  };
  add(mine.id, -3, 4);
  const later = add(mine.id, 60, 64);
  add(second.id, -20, -9);
  const punched = add(third.id, -14, -3);
  store(db).firstPunch = { [punched.id]: day(-1) };
  sendLeaveChange(db, punched, { kind: 'CONFIRM_RETURN', return_date: day(-1) }, MOCK_COLLEAGUE, true);
  sendLeaveChange(db, later, { kind: 'CANCEL', reason: 'تأجل السفر إلى موعد آخر' });
}

/** The first work day after `date`. */
function nextWorkDay(db: LeaveDb, date: string, employee: string): string {
  let day = addDays(date, 1);
  while (isOff(db, day, employee)) day = addDays(day, 1);
  return day;
}

function paged<T>(url: URL, items: readonly T[]) {
  const limit = Number(url.searchParams.get('limit') ?? 50);
  if (!Number.isInteger(limit) || limit < 1 || limit > 200) throw invalid('limit', 'OUT_OF_RANGE');
  const offset = Number(url.searchParams.get('cursor') ?? 0) || 0;
  const has_more = offset + limit < items.length;
  return { items: items.slice(offset, offset + limit), page: { has_more, next_cursor: has_more ? String(offset + limit) : null } };
}

/** Leave of the chosen types that ended without a confirmed return, oldest end first; nobody who is on leave again today. */
function notBack(db: LeaveDb): LeaveNotBack[] {
  const { confirmReturn = true, firstPunch = {} } = store(db);
  if (!confirmReturn) return [];
  const away = (employee: string) => db.requests.some((r) => r.employee_id === employee && r.status === 'APPROVED' && r.start_date <= db.today && r.end_date >= db.today);
  return db.requests
    .filter((leave) => leave.status === 'APPROVED' && isConfirmed(db, leave) && !leave.half_day && leave.end_date < db.today && !leave.returned_on && !away(leave.employee_id))
    .sort((a, b) => a.end_date.localeCompare(b.end_date))
    .map((leave) => {
      const open = openOf(db, leave);
      return {
        leave_request_id: leave.id,
        employee_id: leave.employee_id,
        employee: personOf(db, leave.employee_id),
        leave_type_code: leave.leave_type_code,
        start_date: leave.start_date,
        end_date: leave.end_date,
        expected_return_date: nextWorkDay(db, leave.end_date, leave.employee_id),
        first_punch_on: firstPunch[leave.id] ?? null,
        open_change: open ? { id: open.id, kind: open.kind } : null,
      };
    });
}

export function createLeaveChangeHandlers(db: LeaveDb): RequestHandler[] {
  const leaveOf = (id: unknown) => {
    const leave = db.requests.find((request) => request.id === id);
    if (!leave) throw new MockError(404, 'NOT_FOUND');
    syncStatus(db, leave);
    sync(db);
    return leave;
  };
  const newest = (keep: (change: LeaveChange) => boolean) => store(db).items.filter(keep).reverse();
  return [
    http.get('*/v1/leave/changes', ({ request }) =>
      guard(() => {
        sync(db);
        const url = new URL(request.url);
        const wants = (field: 'employee_id' | 'status' | 'kind', value: string) => [null, '', value].includes(url.searchParams.get(field));
        return HttpResponse.json(paged(url, newest((change) => wants('employee_id', change.employee_id) && wants('status', change.status) && wants('kind', change.kind))));
      }),
    ),
    http.get('*/v1/leave/not-back', ({ request }) =>
      guard(() => {
        db.requests.forEach((leave) => syncStatus(db, leave));
        sync(db);
        return HttpResponse.json(paged(new URL(request.url), notBack(db)));
      }),
    ),
    http.get('*/v1/leave/requests/:id/changes', ({ params }) =>
      guard(() => {
        const leave = leaveOf(params.id);
        return HttpResponse.json({
          leave_request_id: leave.id,
          follow_ups: followUps(db, leave),
          expected_return_date: nextWorkDay(db, leave.end_date, leave.employee_id),
          returned_on: leave.returned_on ?? null,
          items: newest((change) => change.leave_request_id === leave.id),
        });
      }),
    ),
    // `reason` is not looked at: it is written after the effect was seen.
    http.post('*/v1/leave/requests/:id/changes/preview', ({ params, request }) =>
      guard(async () => HttpResponse.json(check(db, leaveOf(params.id), (await request.json()) as LeaveChangeInput).preview)),
    ),
    http.post('*/v1/leave/requests/:id/changes', ({ params, request }) =>
      guard(async () => HttpResponse.json(sendLeaveChange(db, leaveOf(params.id), (await request.json()) as LeaveChangeInput), { status: 201 })),
    ),
  ];
}
