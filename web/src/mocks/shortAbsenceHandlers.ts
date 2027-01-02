import { addDays } from '@datropix/date-utils';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { asApiObject } from '@/modules/approvals/approvalsTypes';
import type { Employee } from '@/modules/people/peopleTypes';
import { isoWeekday, saudiDateOf, saudiTimeOf, toSaudiInstant } from '@/modules/time/timeModel';
import {
  type ExcusePolicyProblem,
  type ExcuseReasonKind,
  type Shift,
  SHORT_ABSENCE_TYPE_CODE,
  type ShortAbsence,
  type ShortAbsenceInput,
  type ShortAbsencePeriod,
  type ShortAbsencePreview,
  type ShortAbsenceProblem,
} from '@/modules/time/timeTypes';
import { MOCK_COLLEAGUE, MOCK_ME, MOCK_TYPE_DEFAULTS, assignMock, submitMockRequest } from './approvalsHandlers';
import { employeeId } from './peopleData';
import type { TimeDb } from './timeHandlers';
import { winner } from './timePoliciesHandlers';

/**
 * The T-0207 short absence API as the server answers it (same paths, shapes and refusals as the contract):
 * the work periods of the day, the month's limit, what an approval does, and the withdrawal. Synthetic only.
 */

export interface ShortAbsenceDb {
  rows: ShortAbsence[];
  /** Company settings: 0 = no limit. */
  limit: number;
  stop: boolean;
  /** What an approval does on a day (the sheet of its month may be confirmed). */
  effect: (date: string) => ShortAbsencePreview['effect'];
  /** Employees whose pattern has no fixed times. */
  openHours: Set<string>;
  /** His late minutes in a month so far (the server reads the days that are over); unset = none. */
  monthLate?: (employeeId: string, month: string) => number;
}

export const createShortAbsenceDb = (): ShortAbsenceDb => ({ rows: [], limit: 0, stop: false, effect: () => 'SHEET', openHours: new Set() });

const MIN = 60_000;
const uuid = (n: number) => `88000000-0000-4000-8000-${n.toString(16).padStart(12, '0')}`;

/** The decision of the approvals request reaches the record (the server's worker does it). */
export function syncShortAbsences(db: TimeDb) {
  for (const row of db.short.rows) {
    if (row.status !== 'PENDING') continue;
    const approval = db.approvals?.requests.find((request) => request.id === row.approval_request_id);
    if (approval?.status === 'APPROVED' || approval?.status === 'REJECTED' || approval?.status === 'CANCELLED') {
      row.status = approval.status;
      row.decided_at = approval.decided_at ?? new Date().toISOString();
    }
  }
}

/** The late and early minutes of a day with and without its approved hours; `grace` is the pattern's. */
export function coveredMinutes(
  db: TimeDb,
  employee: string,
  date: string,
  day: { start: number; end: number; grace: number; in: number | null; out: number | null; late: number; early: number },
): { late: number; early: number } {
  syncShortAbsences(db);
  const clock = (instant: string) => {
    const [h, m] = saudiTimeOf(instant).split(':').map(Number) as [number, number];
    return h * 60 + m;
  };
  let { start, end } = day;
  for (const row of db.short.rows) {
    if (row.employee_id !== employee || row.work_date !== date || row.status !== 'APPROVED') continue;
    const [from, to] = [clock(row.starts_at), clock(row.ends_at)];
    if (from <= start && to > start) start = to;
    if (to >= end && from < end) end = from;
  }
  const late = day.in !== null && day.in - start > day.grace ? day.in - start : 0;
  const early = day.out !== null && end - day.out > day.grace ? end - day.out : 0;
  return { late: Math.max(0, day.late - late), early: Math.max(0, day.early - early) };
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

/** The excuse policy's refusals as the server sends them: a limit is a 409 on `minutes` / `reason_kind`. */
const POLICY_REFUSED: Record<ExcusePolicyProblem, () => Refusal> = {
  NO_POLICY: () => invalid('employee_id', 'NO_POLICY'),
  KIND_NOT_ALLOWED: () => invalid('starts_at', 'KIND_NOT_ALLOWED'),
  REASON_NOT_ALLOWED: () => invalid('reason_kind', 'REASON_NOT_ALLOWED'),
  TOO_FAR_BACK: () => invalid('work_date', 'TOO_FAR_BACK'),
  OVER_DAILY_MINUTES: () => new Refusal(409, 'CONFLICT', [{ field: 'minutes', code: 'OVER_DAILY_MINUTES' }]),
  OVER_MONTHLY_REQUESTS: () => new Refusal(409, 'CONFLICT', [{ field: 'reason_kind', code: 'OVER_MONTHLY_REQUESTS' }]),
  OVER_MONTHLY_MINUTES: () => new Refusal(409, 'CONFLICT', [{ field: 'minutes', code: 'OVER_MONTHLY_MINUTES' }]),
};

const REFUSED: Record<ShortAbsenceProblem, () => Refusal> = {
  NOT_A_WORK_DAY: () => invalid('work_date', 'NOT_A_WORK_DAY'),
  OUTSIDE_WORK_HOURS: () => invalid('starts_at', 'OUTSIDE_WORK_HOURS'),
  WHOLE_DAY: () => invalid('ends_at', 'WHOLE_DAY'),
  OVERLAPS: () => new Refusal(409, 'CONFLICT', [{ field: 'starts_at', code: 'OVERLAPS' }]),
  MONTHLY_LIMIT: () => new Refusal(409, 'CONFLICT', [{ field: 'minutes', code: 'MONTHLY_LIMIT' }]),
};

export function createShortAbsenceHandlers(db: TimeDb, shiftFor: (employee: Employee, date: string) => Shift | null): RequestHandler[] {
  const person = (id: string | null | undefined) => {
    const found = db.employees.find((employee) => employee.id === (id ?? employeeId(0)));
    if (!found) throw new Refusal(404, 'NOT_FOUND');
    return found;
  };
  const periodsOf = (employee: Employee, date: string): ShortAbsencePeriod[] => {
    const shift = shiftFor(employee, date);
    const away = db.holidays.has(date) || db.leave.has(`${employee.id}|${date}`) || date < employee.hire_date;
    if (away || !shift || !shift.work_days.includes(isoWeekday(date))) return [];
    const open = db.short.openHours.has(employee.id);
    const from = toSaudiInstant(date, open ? '00:00' : shift.start_time);
    const to = toSaudiInstant(open || shift.overnight ? addDays(date, 1) : date, open ? '00:00' : shift.end_time);
    return [{ starts_at: new Date(from).toISOString(), ends_at: new Date(to).toISOString() }];
  };

  /**
   * The employee's excuse policy on these hours (T-0237 slice 2): kind, reason, days back, then the limits of the
   * reason kind alone (waiting and approved requests of that kind count). No policy rows = nothing is limited.
   */
  function excuse(
    employee: Employee,
    date: string,
    reason: ExcuseReasonKind,
    kind: NonNullable<ShortAbsencePreview['kind']> | null,
    minutes: number,
    counted: readonly ShortAbsence[],
  ): Pick<ShortAbsencePreview, 'policy' | 'policy_problem'> {
    const won = winner(db.policies, 'EXCUSE', employee);
    if (won === null) return { policy: null, policy_problem: 'NO_POLICY' };
    const rules = won?.excuse ?? null;
    const limits = (reason === 'PERSONAL' ? rules?.personal : rules?.work) ?? null;
    const same = counted.filter((row) => (row.reason_kind ?? 'PERSONAL') === reason);
    const ofMonth = same.filter((row) => row.work_date.slice(0, 7) === date.slice(0, 7));
    const sum = (rows: readonly ShortAbsence[]) => rows.reduce((total, row) => total + row.minutes, 0);
    const left = (limit: number | null | undefined, used: number) => (limit === null || limit === undefined ? null : Math.max(0, limit - used));
    const remaining = {
      monthly_requests: left(limits?.monthly_requests, ofMonth.length),
      monthly_minutes: left(limits?.monthly_minutes, sum(ofMonth)),
      daily_minutes: left(limits?.daily_minutes, sum(same.filter((row) => row.work_date === date))),
    };
    const daysBack = Math.round((Date.parse(`${db.today}T00:00:00Z`) - Date.parse(`${date}T00:00:00Z`)) / 86_400_000);
    let policy_problem: ExcusePolicyProblem | null = null;
    if (!kind) policy_problem = null;
    else if (rules && !rules.kinds.includes(kind)) policy_problem = 'KIND_NOT_ALLOWED';
    else if (rules && rules.reasons === (reason === 'PERSONAL' ? 'WORK_ONLY' : 'PERSONAL_ONLY')) policy_problem = 'REASON_NOT_ALLOWED';
    else if (limits?.past_days != null && daysBack > limits.past_days) policy_problem = 'TOO_FAR_BACK';
    else if (remaining.daily_minutes !== null && minutes > remaining.daily_minutes) policy_problem = 'OVER_DAILY_MINUTES';
    else if (remaining.monthly_requests !== null && remaining.monthly_requests < 1) policy_problem = 'OVER_MONTHLY_REQUESTS';
    else if (remaining.monthly_minutes !== null && minutes > remaining.monthly_minutes) policy_problem = 'OVER_MONTHLY_MINUTES';
    return { policy: { policy_id: won?.id ?? null, name: won?.name ?? null, remaining }, policy_problem };
  }

  function preview(employee: Employee, date: string, ask: { from: number; to: number } | 'WHOLE_DAY' | null, reason: ExcuseReasonKind = 'PERSONAL'): ShortAbsencePreview {
    const wholeDay = ask === 'WHOLE_DAY';
    syncShortAbsences(db);
    if (date > addDays(db.today, 62)) throw invalid('work_date', 'TOO_FAR_AHEAD');
    if (ask && ask !== 'WHOLE_DAY' && ask.to <= ask.from) throw invalid('ends_at', 'BEFORE_START');
    const counted = db.short.rows.filter((row) => row.employee_id === employee.id && (row.status === 'PENDING' || row.status === 'APPROVED'));
    const used = counted.filter((row) => row.work_date.slice(0, 7) === date.slice(0, 7)).reduce((sum, row) => sum + row.minutes, 0);
    const periods = periodsOf(employee, date);
    const spans = periods.map((period) => [Date.parse(period.starts_at), Date.parse(period.ends_at)] as const);
    const edges = { start: Math.min(...spans.map(([from]) => from)), end: Math.max(...spans.map(([, to]) => to)) };
    const hours = ask === 'WHOLE_DAY' ? (periods.length > 0 ? { from: edges.start, to: edges.end } : null) : ask;
    const whole = db.short.openHours.has(employee.id) ? 480 : spans.reduce((sum, [from, to]) => sum + (to - from), 0) / MIN;
    const covered = wholeDay && hours ? whole : hours ? spans.reduce((sum, [from, to]) => sum + Math.max(0, Math.min(to, hours.to) - Math.max(from, hours.from)), 0) / MIN : 0;
    const sameDay = counted.filter((row) => row.work_date === date).reduce((sum, row) => sum + row.minutes, 0);
    const limit = db.short.limit > 0 ? db.short.limit : null;
    const over = limit !== null && used + covered > limit;
    let problem: ShortAbsenceProblem | null = null;
    if (periods.length === 0) problem = 'NOT_A_WORK_DAY';
    else if (!hours) problem = null;
    else if (covered === 0) problem = 'OUTSIDE_WORK_HOURS';
    else if (wholeDay && sameDay > 0) problem = 'OVERLAPS';
    else if (counted.some((row) => Date.parse(row.starts_at) < hours.to && Date.parse(row.ends_at) > hours.from)) problem = 'OVERLAPS';
    else if (!wholeDay && sameDay + covered >= whole) problem = 'WHOLE_DAY';
    else if (over && db.short.stop) problem = 'MONTHLY_LIMIT';
    const kind = !hours || covered === 0 ? null : wholeDay ? 'FULL_DAY' : hours.from <= edges.start ? 'LATE_ARRIVAL' : hours.to >= edges.end ? 'EARLY_LEAVE' : 'MID_DAY';
    // His policy and what it leaves are answered for any work day, also before the hours are typed (as the server does).
    const judged = periods.length > 0 ? excuse(employee, date, reason, kind, covered, counted) : { policy: null, policy_problem: null };
    // The day's minutes are counted once it is over: here the hours asked for are what he was away, nothing else.
    const figures = (late: number, early: number, short: number, allowed: number) => ({
      absent: false,
      late_minutes: late,
      early_leave_minutes: early,
      short_minutes: short,
      allowed_minutes: allowed,
      deducted_minutes: late + early + short,
    });
    // A whole day asked for on a day that is over: nobody punched, which is an absence until it is approved.
    const dayOver = date < db.today;
    const day_effect = kind
      ? {
          before: dayOver
            ? wholeDay
              ? { ...figures(0, 0, 0, sameDay), absent: true }
              : figures(kind === 'LATE_ARRIVAL' ? covered : 0, kind === 'EARLY_LEAVE' ? covered : 0, kind === 'MID_DAY' ? covered : 0, sameDay)
            : null,
          after: dayOver ? figures(0, 0, 0, sameDay + covered) : null,
          month_excuse_minutes: used,
          month_late_minutes: db.short.monthLate?.(employee.id, date.slice(0, 7)) ?? 0,
          as_of: new Date().toISOString(),
        }
      : null;
    return {
      employee_id: employee.id,
      work_date: date,
      periods,
      minutes: covered > 0 ? covered : null,
      month_minutes: used,
      limit_minutes: limit,
      limit_stops: limit !== null && db.short.stop,
      over_limit: over,
      problem,
      effect: db.short.effect(date),
      kind,
      reason_kind: reason,
      ...judged,
      day_effect,
    };
  }

  /** Checks and stores a request; a whole day keeps the hours its work had (as the server does). */
  function sent(employee: Employee, body: ShortAbsenceInput, ask: { from: number; to: number } | 'WHOLE_DAY'): Response {
    const checked = preview(employee, body.work_date, ask, body.reason_kind ?? 'PERSONAL');
    if (checked.problem) throw REFUSED[checked.problem]();
    if (checked.policy_problem) throw POLICY_REFUSED[checked.policy_problem]();
    const kept = { kind: checked.kind ?? null, policy_id: checked.policy?.policy_id ?? null, effect: checked.day_effect ?? null };
    const hours =
      ask === 'WHOLE_DAY'
        ? { starts_at: checked.periods[0]!.starts_at, ends_at: checked.periods.at(-1)!.ends_at }
        : { starts_at: body.starts_at!, ends_at: body.ends_at! };
    return HttpResponse.json(storeShortAbsence(db, employee, { ...body, ...hours }, { ...checked, minutes: checked.minutes ?? 0, ...kept }), { status: 201 });
  }

  return [
    http.get('*/v1/time/short-absences/preview', ({ request }) =>
      guard(() => {
        const query = new URL(request.url).searchParams;
        const [from, to] = [query.get('starts_at'), query.get('ends_at')];
        if (Boolean(from) !== Boolean(to)) throw invalid(from ? 'ends_at' : 'starts_at', 'REQUIRED');
        const wholeDay = query.get('whole_day') === 'true';
        if (wholeDay && from) throw invalid('starts_at', 'NOT_WITH_WHOLE_DAY');
        const hours = wholeDay ? 'WHOLE_DAY' : from && to ? { from: Date.parse(from), to: Date.parse(to) } : null;
        const reason = query.get('reason_kind') === 'WORK' ? 'WORK' : 'PERSONAL';
        return HttpResponse.json(preview(person(query.get('employee_id')), query.get('work_date') ?? '', hours, reason));
      }),
    ),
    http.get('*/v1/time/short-absences', ({ request }) => {
      syncShortAbsences(db);
      const query = new URL(request.url).searchParams;
      const limit = Number(query.get('limit') ?? 50);
      const offset = Number(query.get('cursor') ?? 0) || 0;
      const rows = db.short.rows
        .filter((row) => (!query.get('employee_id') || row.employee_id === query.get('employee_id')) && (!query.get('status') || row.status === query.get('status')))
        .sort((a, b) => b.work_date.localeCompare(a.work_date) || b.id.localeCompare(a.id));
      const has_more = offset + limit < rows.length;
      return HttpResponse.json({ items: rows.slice(offset, offset + limit), page: { has_more, next_cursor: has_more ? String(offset + limit) : null } });
    }),
    http.get('*/v1/time/short-absences/:id', ({ params }) =>
      guard(() => {
        syncShortAbsences(db);
        const row = db.short.rows.find((candidate) => candidate.id === params.id);
        if (!row) throw new Refusal(404, 'NOT_FOUND');
        return HttpResponse.json(row);
      }),
    ),
    http.post('*/v1/time/short-absences', ({ request }) =>
      guard(async () => {
        const body = (await request.json()) as ShortAbsenceInput;
        const employee = person(body.employee_id);
        if (!body.reason.trim() || body.reason.trim().length > 500) throw invalid('reason', 'INVALID_VALUE');
        const { starts_at, ends_at } = body;
        if (body.whole_day) {
          if (starts_at) throw invalid('starts_at', 'NOT_WITH_WHOLE_DAY');
          if (ends_at) throw invalid('ends_at', 'NOT_WITH_WHOLE_DAY');
          return sent(employee, body, 'WHOLE_DAY');
        }
        if (!starts_at) throw invalid('starts_at', 'REQUIRED');
        if (!ends_at) throw invalid('ends_at', 'REQUIRED');
        const hours = { starts_at, ends_at };
        for (const field of ['starts_at', 'ends_at'] as const) {
          if (![body.work_date, addDays(body.work_date, 1)].includes(saudiDateOf(hours[field]))) throw invalid(field, 'OUTSIDE_WORK_DATE');
        }
        return sent(employee, body, { from: Date.parse(starts_at), to: Date.parse(ends_at) });
      }),
    ),
    http.post('*/v1/time/short-absences/:id/withdrawal', ({ request, params }) =>
      guard(async () => {
        syncShortAbsences(db);
        const { reason } = (await request.json()) as { reason: string };
        if (reason.trim().length < 3 || reason.trim().length > 300) throw invalid('reason', 'INVALID_LENGTH');
        const row = db.short.rows.find((candidate) => candidate.id === params.id);
        if (!row) throw new Refusal(404, 'NOT_FOUND');
        if (row.status === 'WITHDRAWN') return HttpResponse.json(row);
        if (row.status !== 'APPROVED') throw new Refusal(409, 'CONFLICT', [{ field: 'status', code: 'NOT_APPROVED' }]);
        if (row.employee_id === employeeId(0) && Date.parse(row.starts_at) <= Date.now()) {
          throw new Refusal(403, 'FORBIDDEN', [{ field: 'short_absence_id', code: 'OWN_RECORD' }]);
        }
        row.status = 'WITHDRAWN';
        row.withdrawal = { withdrawn_at: new Date().toISOString(), withdrawn_by_membership_id: MOCK_ME, reason: reason.trim() };
        return HttpResponse.json(row);
      }),
    ),
  ];
}

/** Writes the record and its approvals request, as one call of the server does. */
export function storeShortAbsence(
  db: TimeDb,
  employee: Employee,
  input: Pick<ShortAbsenceInput, 'work_date' | 'reason' | 'reason_kind'> & Record<'starts_at' | 'ends_at', string>,
  counted: { minutes: number; month_minutes: number; limit_minutes: number | null } & Partial<Pick<ShortAbsence, 'kind' | 'policy_id' | 'effect'>>,
  requester = MOCK_ME,
): ShortAbsence {
  db.seq += 1;
  const id = uuid(db.seq);
  const month_minutes = counted.month_minutes + counted.minutes;
  const { limit_minutes, minutes } = counted;
  const facts = {
    work_date: input.work_date,
    from_time: saudiTimeOf(input.starts_at),
    to_time: saudiTimeOf(input.ends_at),
    minutes,
    month_minutes,
    ...(limit_minutes === null ? {} : { limit_minutes }),
  };
  let approval_request_id: string | null = null;
  if (db.approvals) {
    const at = new Date().toISOString();
    const approval = submitMockRequest(
      db.approvals,
      requester,
      { request_type_code: SHORT_ABSENCE_TYPE_CODE, subject_ref: employee.id, entity_ref: id, facts: asApiObject(facts) },
      at,
    );
    const { employee_code, full_name_ar, full_name_en } = employee;
    approval.subject = employee.id === employeeId(0) ? approval.requester : { id: employee.id, employee_code, full_name_ar, full_name_en };
    approval_request_id = approval.id;
  }
  const row: ShortAbsence = {
    id,
    employee_id: employee.id,
    work_date: input.work_date,
    starts_at: new Date(input.starts_at).toISOString(),
    ends_at: new Date(input.ends_at).toISOString(),
    minutes,
    month_minutes,
    limit_minutes,
    over_limit: limit_minutes !== null && month_minutes > limit_minutes,
    reason: input.reason.trim(),
    status: 'PENDING',
    approval_request_id,
    requested_by_membership_id: requester,
    decided_at: null,
    withdrawal: null,
    created_at: new Date().toISOString(),
    kind: counted.kind ?? null,
    reason_kind: input.reason_kind ?? 'PERSONAL',
    policy_id: counted.policy_id ?? null,
    effect: counted.effect ?? null,
  };
  db.short.rows.push(row);
  return row;
}

/** The built-in request type «استئذان», with its default path. */
export function addShortAbsenceType(db: TimeDb) {
  const { approvals } = db;
  if (!approvals || approvals.types.some((type) => type.code === SHORT_ABSENCE_TYPE_CODE)) return;
  const at = '2026-12-01T07:00:00Z';
  const id = '10000000-0000-4000-8000-000000000207';
  approvals.types.push({
    id,
    code: SHORT_ABSENCE_TYPE_CODE,
    name_ar: 'استئذان',
    name_en: 'Short absence',
    module: 'time',
    enabled: true,
    submit_mode: 'BOTH',
    created_at: at,
    updated_at: at,
    ...MOCK_TYPE_DEFAULTS,
  });
  approvals.chains.push({
    id: '20000000-0000-4000-8000-000000000207',
    request_type_id: id,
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
 * The demo company: a limit of four hours that warns, one request of mine on a coming day that is approved, and
 * two of a colleague: an early leave of last month that settled his day, and one that waits for my decision.
 */
export function seedShortAbsences(db: TimeDb) {
  db.short.limit = 240;
  const [me, colleague] = db.employees.filter((employee) => employee.status === 'ACTIVE') as [Employee, Employee];
  const workday = (date: string, step: 1 | -1): string => ([1, 2, 3, 4, 7].includes(isoWeekday(date)) ? date : workday(addDays(date, step), step));
  const send = (employee: Employee, date: string, from: string, to: string, reason: string, requester: string) => {
    const minutes = (Date.parse(toSaudiInstant(date, to)) - Date.parse(toSaudiInstant(date, from))) / MIN;
    const month = date.slice(0, 7);
    const month_minutes = db.short.rows
      .filter((row) => row.employee_id === employee.id && row.work_date.startsWith(month))
      .reduce((sum, row) => sum + row.minutes, 0);
    return storeShortAbsence(
      db,
      employee,
      { work_date: date, starts_at: toSaudiInstant(date, from), ends_at: toSaudiInstant(date, to), reason },
      { minutes, month_minutes, limit_minutes: db.short.limit },
      requester,
    );
  };
  const approve = (row: ShortAbsence) => {
    const request = db.approvals?.requests.find((candidate) => candidate.id === row.approval_request_id);
    if (request) Object.assign(request, { status: 'APPROVED', decided_at: new Date().toISOString(), current_step: null, assignee_membership_id: null, assignee: null });
  };
  approve(send(me, workday(addDays(db.today, 3), 1), '08:00', '10:00', 'موعد في المستشفى', MOCK_ME));
  const past = workday(addDays(`${db.today.slice(0, 7)}-01`, -8), -1);
  const out = db.punches.find((punch) => punch.employee_id === colleague.id && punch.direction === 'OUT' && saudiDateOf(punch.punched_at) === past);
  if (out) out.punched_at = new Date(toSaudiInstant(past, '15:20')).toISOString();
  approve(send(colleague, past, '15:00', '17:00', 'مراجعة دائرة حكومية', MOCK_COLLEAGUE));
  const coming = workday(addDays(db.today, 2), 1);
  send(colleague, coming, '08:00', '11:00', 'استلام ابني من المدرسة', MOCK_COLLEAGUE);
  const last = send(colleague, coming, '15:00', '17:00', 'موعد في البنك', MOCK_COLLEAGUE);
  const waiting = db.approvals?.requests.find((request) => request.id === last.approval_request_id);
  if (waiting) assignMock(waiting, MOCK_ME);
}
