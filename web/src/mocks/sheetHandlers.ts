import { addDays, daysBetween } from '@datropix/date-utils';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type { Employee } from '@/modules/people/peopleTypes';
import { isoWeekday, saudiTimeOf, toSaudiInstant } from '@/modules/time/timeModel';
import type {
  SheetDecisionCode,
  SheetDecisionInput,
  SheetEmployee,
  SheetItem,
  SheetItemType,
  SheetOpinionInput,
  SheetPolicy,
  SheetRefusalCode,
  SheetTotals,
  TimeSheet,
} from '@/modules/time/sheet/sheetTypes';
import { employeeId } from './peopleData';
import { type TimeDb, computeDay } from './timeHandlers';

/**
 * MSW handlers for the T-0149 monthly attendance sheet (same paths, shapes and refusals as
 * `contracts/openapi.yaml`). The days come from the time mock, so a punch typed in changes the sheet:
 * rows, totals and the facts a decision was made on are computed on read. Synthetic only.
 */

type Ref = SheetItem['employee'];
type DecidableType = Exclude<SheetItemType, 'CORRECTION_PENDING' | 'LEAVE_PENDING'>;

interface StoredDecision {
  id: string;
  sheet: string;
  employee: string;
  date: string;
  item: DecidableType;
  facts: string;
  decision: SheetDecisionCode;
  accepted: number | null;
  reason: string | null;
  at: string;
  ended: boolean;
}

export interface SheetDb {
  time: TimeDb;
  /** Who calls: the mock's signed-in user is employee 0. An account owner may decide his own record. */
  me: string;
  owner: boolean;
  policy: SheetPolicy;
  /** `employee|date` → leave type of a request that waits for approval. */
  pendingLeave: Map<string, string>;
  /** `employee|date` of days without a work pattern. */
  noPattern: Set<string>;
  decisions: StoredDecision[];
  exclusions: Map<string, NonNullable<SheetEmployee['exclusion']>>;
  opinions: Map<string, NonNullable<SheetItem['opinion']>>;
  reviewedAt: Map<string, string>;
  now: () => string;
  seq: number;
}

export const DEFAULT_SHEET_POLICY: SheetPolicy = {
  attendance_source: 'CONFIRMED_SHEET',
  late_deduction: 'MINUTE_RATE',
  late_allowance_minutes: 0,
  late_rounding_minutes: 0,
  early_leave_deduction: 'UNSET',
  short_hours_deduction: 'UNSET',
  missing_punch_deduction: 'UNSET',
  open_exceptions: 'WARN',
  close_day: null,
  difference_recovery: 'ONE_BY_ONE',
};

export function createSheetDb(time: TimeDb, { owner = false, seed = false }: { owner?: boolean; seed?: boolean } = {}): SheetDb {
  const db: SheetDb = {
    time,
    me: employeeId(0),
    owner,
    policy: { ...DEFAULT_SHEET_POLICY },
    pendingLeave: new Map(),
    noPattern: new Set(),
    decisions: [],
    exclusions: new Map(),
    opinions: new Map(),
    reviewedAt: new Map(),
    now: () => new Date().toISOString(),
    seq: 0,
  };
  if (seed) seedCases(db);
  return db;
}

/** The demo company also shows overtime, a leave that waits, a correction that waits and a day without a pattern. */
function seedCases(db: SheetDb) {
  const { time } = db;
  const firstOfMonth = `${time.today.slice(0, 7)}-01`;
  time.punches.forEach((punch, index) => {
    if (punch.direction !== 'OUT' || index % 41 !== 0) return;
    punch.punched_at = new Date(Date.parse(punch.punched_at) + 2 * 60 * 60 * 1000).toISOString();
  });
  time.employees.slice(1, 5).forEach((employee, index) => {
    const date = addDays(firstOfMonth, -5 - index);
    if (employee.status !== 'ACTIVE' || !isWorkday(date)) return;
    if (index === 0) {
      time.punches = time.punches.filter((punch) => punch.employee_id !== employee.id || !punch.punched_at.startsWith(date));
      db.pendingLeave.set(`${employee.id}|${date}`, 'ANNUAL');
    } else if (index === 1) {
      db.noPattern.add(`${employee.id}|${date}`);
    } else if (index === 2) {
      db.seq += 1;
      time.corrections.push({
        id: uuid('84000000', db.seq),
        employee_id: employee.id,
        work_date: date,
        check_in_at: new Date(toSaudiInstant(date, '08:00')).toISOString(),
        check_out_at: new Date(toSaudiInstant(date, '17:00')).toISOString(),
        reason: 'الجهاز لم يسجل البصمة',
        status: 'PENDING',
        approval_request_id: null,
        requested_by_membership_id: '44444444-4444-4444-8444-444444444444',
        decided_at: null,
        created_at: `${date}T15:00:00.000Z`,
      });
    }
  });
}

const isWorkday = (date: string) => [1, 2, 3, 4, 7].includes(isoWeekday(date));
const uuid = (prefix: string, n: number) => `${prefix}-0000-4000-8000-${n.toString(16).padStart(12, '0')}`;

const refOf = (employee: Employee): Ref => ({
  id: employee.id,
  employee_code: employee.employee_code,
  full_name_ar: employee.full_name_ar,
  full_name_en: employee.full_name_en,
});

// --- errors --------------------------------------------------------------------------------------

class Refused extends Error {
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

async function guard(run: () => Response | Promise<Response>): Promise<Response> {
  try {
    return await run();
  } catch (error) {
    if (!(error instanceof Refused)) throw error;
    const { status, code, details } = error;
    return HttpResponse.json({ error: { code, message: code, request_id: '0b8e6f5c-1d2a-4c3b-9e8f-7a6b5c4d3e2f', details } }, { status });
  }
}

/** One decision alone is refused as the call itself. */
function errorOf(code: SheetRefusalCode): Refused {
  const at = (field: string) => [{ field: `decisions[0].${field}`, code }];
  switch (code) {
    case 'NOT_FOUND':
      return new Refused(404, 'NOT_FOUND');
    case 'OUT_OF_REACH':
    case 'OWN_RECORD':
      return new Refused(403, 'FORBIDDEN', at('employee_id'));
    case 'DAY_CHANGED':
      return new Refused(409, 'CONFLICT', at('facts_key'));
    case 'ALREADY_DECIDED':
    case 'NOT_APPLICABLE':
      return new Refused(409, 'CONFLICT', at('decision'));
    case 'INVALID_MINUTES':
      return new Refused(400, 'VALIDATION_FAILED', at('accepted_minutes'));
    default:
      return new Refused(400, 'VALIDATION_FAILED', at('reason'));
  }
}

// --- the sheet -----------------------------------------------------------------------------------

interface Scope {
  key: string;
  entity: string;
  month: string;
  from: string;
  to: string;
  computedTo: string | null;
  people: Employee[];
}

function scopeOf(db: SheetDb, entity: string, month: string): Scope {
  if (!/^\d{4}-(0[1-9]|1[0-2])$/.test(month)) throw new Refused(400, 'VALIDATION_FAILED', [{ field: 'month', code: 'INVALID_FORMAT' }]);
  if (month > db.time.today.slice(0, 7)) throw new Refused(400, 'VALIDATION_FAILED', [{ field: 'month', code: 'IN_THE_FUTURE' }]);
  if (!db.time.employees.some((employee) => employee.legal_entity_id === entity)) throw new Refused(404, 'NOT_FOUND');
  const from = `${month}-01`;
  const [year, number] = month.split('-').map(Number) as [number, number];
  const to = addDays(number === 12 ? `${year + 1}-01-01` : `${year}-${String(number + 1).padStart(2, '0')}-01`, -1);
  const yesterday = addDays(db.time.today, -1);
  const last = to < yesterday ? to : yesterday;
  const people = db.time.employees.filter(
    (employee) =>
      employee.legal_entity_id === entity &&
      employee.hire_date <= to &&
      (!employee.end_date || employee.end_date >= from) &&
      (employee.status === 'ACTIVE' || Boolean(employee.end_date)),
  );
  return { key: `${entity}|${month}`, entity, month, from, to, computedTo: last < from ? null : last, people };
}

interface Day {
  date: string;
  status: SheetItem['day_status'];
  scheduled: boolean;
  shift: string | null;
  checkIn: string | null;
  checkOut: string | null;
  late: number;
  early: number;
  short: number;
  overtime: number;
  noPattern: boolean;
}

const DAY_END = 17 * 60;
/** Minutes after the end of the day that count as overtime in the mock. */
const OVERTIME_FROM = 30;

function dayOf(db: SheetDb, employee: Employee, date: string): Day {
  const noPattern = db.noPattern.has(`${employee.id}|${date}`);
  const day = computeDay(db.time, employee, date);
  const out = day.check_out ? saudiTimeOf(day.check_out).split(':').map(Number) : null;
  const beyond = out ? out[0]! * 60 + out[1]! - DAY_END : 0;
  const complete = Boolean(day.check_in && day.check_out);
  return {
    date,
    status: noPattern ? 'NOT_SCHEDULED' : day.status,
    scheduled: !noPattern && (day.status === 'PRESENT' || day.status === 'ABSENT'),
    shift: day.shift_id ?? null,
    checkIn: day.check_in ?? null,
    checkOut: day.check_out ?? null,
    late: noPattern ? 0 : day.late_minutes,
    early: noPattern || !complete ? 0 : day.early_leave_minutes,
    short: 0,
    overtime: !noPattern && day.status === 'PRESENT' && complete && beyond >= OVERTIME_FROM ? beyond : 0,
    noPattern,
  };
}

const factsOf = (day: Day, type: DecidableType) =>
  [type, day.status, day.checkIn, day.checkOut, day.late, day.early, day.short, day.overtime].join('/');

function daysOf(db: SheetDb, scope: Scope, employee: Employee): Day[] {
  if (!scope.computedTo) return [];
  return Array.from({ length: daysBetween(scope.from, scope.computedTo) + 1 }, (_, i) => dayOf(db, employee, addDays(scope.from, i)));
}

/** The kinds of rows a day has (a leave or correction that waits is not decided on its own). */
function typesOf(day: Day): DecidableType[] {
  const types: DecidableType[] = [];
  if (day.noPattern) types.push('NO_PATTERN');
  if (day.status === 'ABSENT') types.push('ABSENCE');
  if (day.status === 'PRESENT' && (day.checkIn === null) !== (day.checkOut === null)) types.push('MISSING_PUNCH');
  if (day.overtime > 0) types.push('OVERTIME');
  if (day.late + day.early + day.short > 0) types.push('POLICY');
  return types;
}

function decisionOf(db: SheetDb, scope: Scope, employee: string, date: string, item: DecidableType) {
  return db.decisions.find(
    (row) => row.sheet === scope.key && row.employee === employee && row.date === date && row.item === item && !row.ended,
  );
}

function itemsOf(db: SheetDb, scope: Scope, employee: Employee): SheetItem[] {
  if (db.exclusions.has(`${scope.key}|${employee.id}`)) return [];
  const own = employee.id === db.me;
  const me = db.time.employees.find((row) => row.id === db.me);
  const rows: SheetItem[] = [];
  for (const day of daysOf(db, scope, employee)) {
    const leaveType = day.status === 'ABSENT' ? db.pendingLeave.get(`${employee.id}|${day.date}`) : undefined;
    const base = {
      own_record: own,
      employee: refOf(employee),
      work_date: day.date,
      day_status: day.status,
      check_in: day.checkIn,
      check_out: day.checkOut,
      shift_id: day.shift,
      late_minutes: day.late,
      early_leave_minutes: day.early,
      short_minutes: day.short,
      deducted_minutes: 0,
      overtime: null,
      correction: null,
      leave: null,
      opinion: null,
      decision: null,
      day_changed: false,
    } satisfies Partial<SheetItem>;
    for (const type of typesOf(day)) {
      const facts = factsOf(day, type);
      const stored = decisionOf(db, scope, employee.id, day.date, type);
      const inForce = stored?.facts === facts ? stored : undefined;
      const policy = type === 'POLICY';
      const waived = policy && inForce !== undefined;
      rows.push({
        ...base,
        type: type === 'ABSENCE' && leaveType ? 'LEAVE_PENDING' : type,
        group: policy ? 'POLICY' : 'DECIDE',
        state: inForce ? 'DECIDED' : policy ? 'SETTLED' : 'OPEN',
        must_decide: type === 'ABSENCE' || type === 'OVERTIME',
        facts_key: facts,
        deducted_minutes: policy && !waived && db.policy.late_deduction === 'MINUTE_RATE' ? day.late : 0,
        overtime:
          type === 'OVERTIME'
            ? {
                minutes: day.overtime,
                accepted_by_pattern: false,
                over_cap_minutes: Math.max(0, day.overtime - 180),
                accepted_this_year_minutes: db.decisions
                  .filter((row) => row.employee === employee.id && !row.ended && row.date.slice(0, 4) === scope.month.slice(0, 4))
                  .reduce((sum, row) => sum + (row.accepted ?? 0), 0),
              }
            : null,
        leave: leaveType && type === 'ABSENCE' ? { leave_request_id: uuid('85000000', 1), approval_request_id: null, leave_type_code: leaveType } : null,
        opinion: own ? null : (db.opinions.get(`${scope.key}|${employee.id}|${day.date}|${type}`) ?? null),
        decision: inForce
          ? {
              id: inForce.id,
              decision: inForce.decision,
              accepted_minutes: inForce.accepted,
              reason: inForce.reason,
              decided_by: me ? refOf(me) : null,
              decided_at: inForce.at,
            }
          : null,
        day_changed: stored !== undefined && !inForce,
      });
    }
    const correction = db.time.corrections.find(
      (row) => row.employee_id === employee.id && row.work_date === day.date && row.status === 'PENDING',
    );
    if (correction) {
      rows.push({
        ...base,
        type: 'CORRECTION_PENDING',
        group: 'DECIDE',
        state: 'OPEN',
        must_decide: false,
        facts_key: `CORRECTION/${correction.id}`,
        correction: {
          id: correction.id,
          approval_request_id: correction.approval_request_id ?? null,
          check_in_at: correction.check_in_at ?? null,
          check_out_at: correction.check_out_at ?? null,
        },
      });
    }
  }
  return rows;
}

const ORDER: readonly SheetItemType[] = ['ABSENCE', 'LEAVE_PENDING', 'MISSING_PUNCH', 'OVERTIME', 'CORRECTION_PENDING', 'NO_PATTERN', 'POLICY'];

function personOf(db: SheetDb, scope: Scope, employee: Employee): SheetEmployee {
  const days = daysOf(db, scope, employee);
  const exclusion = db.exclusions.get(`${scope.key}|${employee.id}`) ?? null;
  const decided = (day: Day, type: DecidableType) => {
    const row = decisionOf(db, scope, employee.id, day.date, type);
    return row?.facts === factsOf(day, type) ? row : undefined;
  };
  const totals: SheetTotals = {
    scheduled_days: 0, present_days: 0, absent_days: 0, excused_days: 0, leave_days: 0, late_minutes: 0, early_leave_minutes: 0,
    short_minutes: 0, waived_minutes: 0, missing_punch_days: 0, overtime_accepted_minutes: 0, overtime_refused_minutes: 0,
    overtime_waiting_minutes: 0,
  };
  for (const day of days) {
    if (day.scheduled) totals.scheduled_days += 1;
    if (day.status === 'PRESENT') totals.present_days += 1;
    if (day.status === 'ON_LEAVE') totals.leave_days += 1;
    if (day.status === 'ABSENT') totals[decided(day, 'ABSENCE')?.decision === 'EXCUSED' ? 'excused_days' : 'absent_days'] += 1;
    if (typesOf(day).includes('MISSING_PUNCH')) totals.missing_punch_days += 1;
    if (decided(day, 'POLICY')) totals.waived_minutes += day.late + day.early + day.short;
    else {
      totals.late_minutes += day.late;
      totals.early_leave_minutes += day.early;
      totals.short_minutes += day.short;
    }
    if (day.overtime > 0) {
      const row = decided(day, 'OVERTIME');
      const accepted = row?.decision === 'ACCEPTED' ? (row.accepted ?? 0) : 0;
      totals.overtime_accepted_minutes += accepted;
      if (row) totals.overtime_refused_minutes += day.overtime - accepted;
      else totals.overtime_waiting_minutes += day.overtime;
    }
  }
  const open = itemsOf(db, scope, employee).filter((item) => item.group === 'DECIDE' && item.state === 'OPEN').length;
  return {
    employee: refOf(employee),
    org_unit_id: employee.org_unit_id ?? null,
    employed_from: employee.hire_date > scope.from ? employee.hire_date : null,
    employed_to: employee.end_date && employee.end_date < scope.to ? employee.end_date : null,
    state: exclusion ? 'EXCLUDED' : open > 0 ? 'NEEDS_DECISION' : 'CLEAR',
    open_items: open,
    own_record: employee.id === db.me,
    exclusion,
    totals,
  };
}

function sheetOf(db: SheetDb, scope: Scope): TimeSheet {
  const items = scope.people.flatMap((employee) => itemsOf(db, scope, employee));
  const open = items.filter((item) => item.group === 'DECIDE' && item.state === 'OPEN');
  const count = (type: SheetItemType) => open.filter((item) => item.type === type).length;
  const excluded = scope.people.filter((employee) => db.exclusions.has(`${scope.key}|${employee.id}`)).length;
  const waiting = new Set(open.map((item) => item.employee.id)).size;
  const perDay = new Map<string, { scheduled: number; without: number }>();
  let punches = 0;
  for (const employee of scope.people) {
    for (const day of daysOf(db, scope, employee)) {
      if (day.checkIn || day.checkOut) punches += 1;
      if (!day.scheduled) continue;
      const entry = perDay.get(day.date) ?? { scheduled: 0, without: 0 };
      entry.scheduled += 1;
      if (!day.checkIn && !day.checkOut) entry.without += 1;
      perDay.set(day.date, entry);
    }
  }
  const me = db.time.employees.find((employee) => employee.id === db.me);
  const yesterday = addDays(db.time.today, -1);
  return {
    legal_entity_id: scope.entity,
    month: scope.month,
    from: scope.from,
    to: scope.to,
    computed_to: scope.computedTo,
    closes_on: scope.to,
    status: 'OPEN',
    month_running: yesterday < scope.to,
    reopened: false,
    version_no: null,
    confirmed_at: null,
    confirmed_by: null,
    counts: {
      employees: scope.people.length,
      needs_decision: waiting,
      clear: scope.people.length - excluded - waiting,
      excluded,
      open_items: open.length,
      must_items: open.filter((item) => item.must_decide).length,
      day_changed_items: open.filter((item) => item.day_changed).length,
      absence: count('ABSENCE'),
      leave_pending: count('LEAVE_PENDING'),
      missing_punch: count('MISSING_PUNCH'),
      overtime: count('OVERTIME'),
      correction_pending: count('CORRECTION_PENDING'),
      no_pattern: count('NO_PATTERN'),
      policy: items.filter((item) => item.group === 'POLICY').length,
    },
    policy: db.policy,
    no_punches: punches === 0,
    suspicious_days: [...perDay]
      .filter(([, day]) => day.without * 2 > day.scheduled)
      .map(([date, day]) => ({ date, scheduled: day.scheduled, without_punch: day.without }))
      .sort((a, b) => (a.date < b.date ? -1 : 1)),
    team_reviews: me
      ? [
          {
            manager: refOf(me),
            employee_count: scope.people.filter((employee) => employee.id !== db.me).length,
            reviewed_at: db.reviewedAt.get(scope.key) ?? null,
          },
        ]
      : [],
    without_effect: false,
    facts_key: null,
    pay_run_state: 'NONE',
    differences: { earlier: 0, since_confirmed: 0, added: 0 },
  };
}

// --- decisions -----------------------------------------------------------------------------------

const ITEM_OF: Record<SheetDecisionCode, DecidableType> = {
  CONFIRMED: 'ABSENCE',
  EXCUSED: 'ABSENCE',
  KEPT: 'MISSING_PUNCH',
  ACCEPTED: 'OVERTIME',
  REFUSED: 'OVERTIME',
  NOT_A_WORK_DAY: 'NO_PATTERN',
  WAIVED: 'POLICY',
};

function check(db: SheetDb, scope: Scope, input: SheetDecisionInput, seen: Set<string>): SheetRefusalCode | null {
  const type = ITEM_OF[input.decision];
  const employee = scope.people.find((row) => row.id === input.employee_id);
  if (!employee) return 'NOT_FOUND';
  if (employee.id === db.me && !db.owner) return 'OWN_RECORD';
  const key = `${input.employee_id}|${input.work_date}|${type}`;
  if (seen.has(key)) return 'DUPLICATE';
  seen.add(key);
  if (db.exclusions.has(`${scope.key}|${employee.id}`)) return 'NOT_APPLICABLE';
  if (!scope.computedTo || input.work_date < scope.from || input.work_date > scope.computedTo) return 'NOT_APPLICABLE';
  const day = dayOf(db, employee, input.work_date);
  if (factsOf(day, type) !== input.facts_key) return 'DAY_CHANGED';
  if (!typesOf(day).includes(type)) return 'NOT_APPLICABLE';
  if (decisionOf(db, scope, employee.id, input.work_date, type)?.facts === input.facts_key) return 'ALREADY_DECIDED';
  const reason = input.reason?.trim() ?? '';
  const minutes = input.accepted_minutes ?? null;
  if (input.decision === 'ACCEPTED' ? minutes === null || minutes < 1 || minutes > day.overtime : minutes !== null) return 'INVALID_MINUTES';
  const needs =
    ['EXCUSED', 'REFUSED', 'NOT_A_WORK_DAY', 'WAIVED'].includes(input.decision) || (input.decision === 'ACCEPTED' && minutes! < day.overtime);
  if (needs && reason === '') return 'REASON_REQUIRED';
  return reason !== '' && (reason.length < 3 || reason.length > 300) ? 'INVALID_REASON' : null;
}

function store(db: SheetDb, scope: Scope, input: SheetDecisionInput): string {
  const item = ITEM_OF[input.decision];
  const earlier = decisionOf(db, scope, input.employee_id, input.work_date, item);
  if (earlier) earlier.ended = true;
  db.seq += 1;
  const id = uuid('86000000', db.seq);
  db.decisions.push({
    id,
    sheet: scope.key,
    employee: input.employee_id,
    date: input.work_date,
    item,
    facts: input.facts_key,
    decision: input.decision,
    accepted: input.accepted_minutes ?? null,
    reason: input.reason?.trim() || null,
    at: db.now(),
    ended: false,
  });
  return id;
}

// --- handlers ------------------------------------------------------------------------------------

function paged<T>(items: T[], url: URL) {
  const limit = Math.min(Number(url.searchParams.get('limit') ?? 50) || 50, 200);
  const offset = Number(url.searchParams.get('cursor') ?? 0) || 0;
  const has_more = offset + limit < items.length;
  return { items: items.slice(offset, offset + limit), page: { has_more, next_cursor: has_more ? String(offset + limit) : null } };
}

const BASE = '*/v1/time/sheets/:entity/:month';

export function createSheetHandlers(db: SheetDb): RequestHandler[] {
  type Params = Record<string, string | readonly string[] | undefined>;
  const scope = (params: Params) => scopeOf(db, String(params.entity), String(params.month));
  const matches = (employee: Ref & { unit?: string | null }, url: URL) => {
    const q = url.searchParams.get('q')?.toLowerCase();
    const unit = url.searchParams.get('org_unit_id');
    const words = `${employee.employee_code} ${employee.full_name_ar} ${employee.full_name_en}`.toLowerCase();
    return (!q || words.includes(q)) && (!unit || employee.unit === unit);
  };
  const unitOf = new Map(db.time.employees.map((employee) => [employee.id, employee.org_unit_id ?? null]));
  const person = (current: Scope, id: string) => {
    const employee = current.people.find((row) => row.id === id);
    if (!employee) throw new Refused(404, 'NOT_FOUND');
    if (employee.id === db.me && !db.owner) throw new Refused(403, 'FORBIDDEN', [{ field: 'employee_id', code: 'OWN_RECORD' }]);
    return employee;
  };
  const reasonOf = (text: string | undefined) => {
    const reason = text?.trim() ?? '';
    if (!reason) throw new Refused(400, 'VALIDATION_FAILED', [{ field: 'reason', code: 'REQUIRED' }]);
    if (reason.length < 3 || reason.length > 300) throw new Refused(400, 'VALIDATION_FAILED', [{ field: 'reason', code: 'INVALID_LENGTH' }]);
    return reason;
  };

  return [
    http.get(BASE, ({ params }) => guard(() => HttpResponse.json(sheetOf(db, scope(params))))),
    http.get(`${BASE}/employees`, ({ params, request }) =>
      guard(() => {
        const current = scope(params);
        const url = new URL(request.url);
        const state = url.searchParams.get('state');
        const people = current.people
          .filter((employee) => matches({ ...refOf(employee), unit: employee.org_unit_id }, url))
          .map((employee) => personOf(db, current, employee))
          .filter((row) => !state || row.state === state);
        return HttpResponse.json(paged(people, url));
      }),
    ),
    http.get(`${BASE}/items`, ({ params, request }) =>
      guard(() => {
        const current = scope(params);
        const url = new URL(request.url);
        const read = (name: string) => url.searchParams.get(name);
        const type = read('type');
        const group = type ? (type === 'POLICY' ? 'POLICY' : 'DECIDE') : (read('group') ?? 'DECIDE');
        const state = read('state') ?? (group === 'POLICY' ? null : 'OPEN');
        const only = read('employee_id');
        const byEmployee = read('sort') === 'EMPLOYEE';
        const rows = current.people
          .filter((employee) => !only || employee.id === only)
          .flatMap((employee) => itemsOf(db, current, employee))
          .filter(
            (item) =>
              item.group === group &&
              (!type || item.type === type) &&
              (!state || item.state === state) &&
              (!read('opinion') || item.opinion?.opinion === read('opinion')) &&
              matches({ ...item.employee, unit: unitOf.get(item.employee.id) }, url),
          )
          .sort((a, b) => {
            const person = a.employee.employee_code.localeCompare(b.employee.employee_code);
            const date = a.work_date.localeCompare(b.work_date);
            const kind = ORDER.indexOf(a.type) - ORDER.indexOf(b.type);
            return byEmployee ? person || date || kind : kind || date || person;
          });
        return HttpResponse.json({ ...paged(rows, url), total: rows.length });
      }),
    ),
    http.post(`${BASE}/decisions`, ({ params, request }) =>
      guard(async () => {
        const current = scope(params);
        const { decisions } = (await request.json()) as { decisions: SheetDecisionInput[] };
        if (decisions.length === 0) throw new Refused(400, 'VALIDATION_FAILED', [{ field: 'decisions', code: 'REQUIRED' }]);
        if (decisions.length > 200) throw new Refused(400, 'VALIDATION_FAILED', [{ field: 'decisions', code: 'TOO_MANY' }]);
        const seen = new Set<string>();
        const results = decisions.map((input) => {
          const code = check(db, current, input, seen);
          if (code && decisions.length === 1) throw errorOf(code);
          return {
            employee_id: input.employee_id,
            work_date: input.work_date,
            decision: input.decision,
            outcome: code ? 'REFUSED' : 'SAVED',
            decision_id: code ? null : store(db, current, input),
            code,
          };
        });
        const saved = results.filter((result) => !result.code).length;
        return HttpResponse.json({ saved, refused: results.length - saved, results });
      }),
    ),
    http.delete(`${BASE}/decisions/:decision`, ({ params }) =>
      guard(() => {
        const current = scope(params);
        const row = db.decisions.find((decision) => decision.id === params.decision && decision.sheet === current.key);
        if (!row) throw new Refused(404, 'NOT_FOUND');
        if (row.employee === db.me && !db.owner) throw new Refused(403, 'FORBIDDEN', [{ field: 'decision_id', code: 'OWN_RECORD' }]);
        if (row.ended) throw new Refused(409, 'CONFLICT', [{ field: 'decision_id', code: 'ALREADY_UNDONE' }]);
        row.ended = true;
        return new HttpResponse(null, { status: 204 });
      }),
    ),
    http.put(`${BASE}/exclusions/:employee`, ({ params, request }) =>
      guard(async () => {
        const current = scope(params);
        const reason = reasonOf(((await request.json()) as { reason?: string }).reason);
        const employee = person(current, String(params.employee));
        const me = db.time.employees.find((row) => row.id === db.me);
        const exclusion = { reason, excluded_by: me ? refOf(me) : null, excluded_at: db.now() };
        db.exclusions.set(`${current.key}|${employee.id}`, exclusion);
        return HttpResponse.json(exclusion);
      }),
    ),
    http.delete(`${BASE}/exclusions/:employee`, ({ params }) =>
      guard(() => {
        const current = scope(params);
        const employee = person(current, String(params.employee));
        if (!db.exclusions.delete(`${current.key}|${employee.id}`)) throw new Refused(404, 'NOT_FOUND');
        return new HttpResponse(null, { status: 204 });
      }),
    ),
    http.post(`${BASE}/opinions`, ({ params, request }) =>
      guard(async () => {
        const current = scope(params);
        const body = (await request.json()) as SheetOpinionInput;
        const employee = person(current, body.employee_id);
        const type: DecidableType = body.opinion === 'ASSIGNED' || body.opinion === 'NOT_ASSIGNED' ? 'OVERTIME' : 'ABSENCE';
        if (!typesOf(dayOf(db, employee, body.work_date)).includes(type) || db.exclusions.has(`${current.key}|${employee.id}`)) {
          throw new Refused(409, 'CONFLICT', [{ field: 'opinion', code: 'NOT_APPLICABLE' }]);
        }
        const me = db.time.employees.find((row) => row.id === db.me);
        const opinion = { opinion: body.opinion, note: body.note?.trim() || null, given_by: me ? refOf(me) : null, given_at: db.now() };
        db.opinions.set(`${current.key}|${employee.id}|${body.work_date}|${type}`, opinion);
        return HttpResponse.json(opinion);
      }),
    ),
    http.post(`${BASE}/team-review`, ({ params }) =>
      guard(() => {
        const current = scope(params);
        const at = db.now();
        db.reviewedAt.set(current.key, at);
        return HttpResponse.json({ employee_count: current.people.filter((employee) => employee.id !== db.me).length, reviewed_at: at });
      }),
    ),
  ];
}
