import type { Schemas } from '@datropix/api-client';
import { addDays, daysBetween } from '@datropix/date-utils';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type { Employee } from '@/modules/people/peopleTypes';
import { isoWeekday, saudiTimeOf, toSaudiInstant } from '@/modules/time/timeModel';
import type {
  MyAttendanceMonth,
  SheetConfirmInput,
  SheetDayValue,
  SheetDecisionCode,
  SheetDecisionInput,
  SheetDifference,
  SheetDifferenceInput,
  SheetDifferenceStatus,
  SheetEmployee,
  SheetEvent,
  SheetItem,
  SheetItemType,
  SheetOpinionInput,
  SheetPayRunState,
  SheetPolicy,
  SheetRefusalCode,
  SheetTotals,
  TimeSheet,
  TimeSheetListItem,
} from '@/modules/time/sheet/sheetTypes';
import { MOCK_LEGAL_ENTITIES, employeeId } from './peopleData';
import { approvedOvertime } from './overtimeRequestHandlers';
import { coveredMinutes } from './shortAbsenceHandlers';
import { type TimeDb, computeDay, notChecked } from './timeHandlers';

/**
 * MSW handlers for the T-0149 monthly attendance sheet (same paths, shapes and refusals as
 * `contracts/openapi.yaml`). The days come from the time mock, so a punch typed in changes the sheet:
 * rows, totals and the facts a decision was made on are computed on read. Synthetic only.
 */

type Ref = SheetItem['employee'];
export type DecidableType = Exclude<SheetItemType, 'CORRECTION_PENDING' | 'LEAVE_PENDING'>;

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

/** A confirmed version: what the sheet answers until it is reopened. */
interface Version {
  sheet: TimeSheet;
  people: SheetEmployee[];
  items: SheetItem[];
  /** `employee|date` → the day as it was confirmed; a person who was left out has none. */
  days: Map<string, SheetDayValue>;
}

interface SheetRecord {
  version: number;
  confirmed: Version | null;
  events: SheetEvent[];
}

interface StoredDifference extends Omit<SheetDifference, 'own_record' | 'target_month'> {
  person: string;
}

export interface GroupSheetMock {
  entity: string;
  month: string;
  group: Schemas['SheetPayGroup'];
  from: string;
  to: string;
  people: readonly string[];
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
  /** Sheets of pay groups with a cut-off day (T-0288): their own days and people, who are on no other sheet of the month. */
  groupSheets: GroupSheetMock[];
  /** Confirmed versions and the history, by `entity|month`, for the sheet of a pay group `entity|month|group`. */
  records: Map<string, SheetRecord>;
  /** The pay run of `entity|month`. */
  payRuns: Map<string, SheetPayRunState>;
  differences: StoredDifference[];
  /** Cases a test switches on: a narrow reach, a pay run at work, too long a file. */
  narrowReach: boolean;
  payrollBusy: boolean;
  /** Months whose salary takes no difference any more, although their sheet is open (a test closes one meanwhile, T-0231). */
  closedMonths?: Set<string>;
  /** An ADDED difference a payslip holds, by id: what a move answers (T-0231 slice 2). */
  heldDifferences?: Map<string, 'IN_RUN' | 'ALREADY_PAID'>;
  tooManyRows: boolean;
  /** Days marked ready for payroll (T-0256), by `entity|month`: date → when. */
  readyMarks: Map<string, Map<string, string>>;
  /** The caller has no `time.sheet.manage` over the people (T-0256 board): rows carry no actions, actions are OUT_OF_REACH. */
  boardViewOnly: boolean;
  /** The work location on an employee's record today (the board's `work_location_id` filter, T-0254 add-on); absent = none. */
  placeOf?: (employeeId: string) => string | null;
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
    groupSheets: [],
    records: new Map(),
    payRuns: new Map(),
    differences: [],
    narrowReach: false,
    payrollBusy: false,
    tooManyRows: false,
    readyMarks: new Map(),
    boardViewOnly: false,
    now: () => new Date().toISOString(),
    seq: 0,
  };
  if (seed) {
    seedCases(db);
    seedConfirmed(db);
  }
  return db;
}

/** The demo company confirmed the month before last; two days of it changed afterwards. */
function seedConfirmed(db: SheetDb) {
  const { time } = db;
  const month = time.today.slice(0, 7);
  const [year, number] = month.split('-').map(Number) as [number, number];
  const two = number > 2 ? `${year}-${String(number - 2).padStart(2, '0')}` : `${year - 1}-${String(number + 10).padStart(2, '0')}`;
  const current = scopeOf(db, MOCK_LEGAL_ENTITIES[0]!.id, two);
  for (const item of current.people.flatMap((employee) => itemsOf(db, current, employee))) {
    if (item.state !== 'OPEN' || !item.must_decide || item.type === 'LEAVE_PENDING') continue;
    const overtime = item.type === 'OVERTIME';
    store(db, current, {
      employee_id: item.employee.id,
      work_date: item.work_date,
      decision: overtime ? 'ACCEPTED' : 'CONFIRMED',
      facts_key: item.facts_key,
      ...(overtime ? { accepted_minutes: item.overtime?.offered_minutes ?? item.overtime?.minutes ?? 0 } : {}),
    });
  }
  confirmSheet(db, current, false, null);
  const days = current.people
    .filter((employee) => employee.id !== db.me)
    .flatMap((employee) => daysOf(db, current, employee).map((day) => ({ employee, day })));
  // A late punch for an absent day, and a check-in that proves to be later than it was.
  const absent = days.find(({ day }) => day.status === 'ABSENT');
  if (absent) {
    for (const [direction, at] of [['IN', '08:00'], ['OUT', '17:00']] as const) {
      db.seq += 1;
      time.punches.push({
        id: uuid('81100000', db.seq),
        employee_id: absent.employee.id,
        punched_at: new Date(toSaudiInstant(absent.day.date, at)).toISOString(),
        direction,
        source: 'IMPORT',
        recorded_by_membership_id: null,
        note: null,
        created_at: db.now(),
        ...notChecked(),
      });
    }
  }
  const onTime = days.find(({ day, employee }) => employee.id !== absent?.employee.id && day.checkIn && day.checkOut && day.late === 0);
  const punch = time.punches.find((row) => row.employee_id === onTime?.employee.id && new Date(row.punched_at).toISOString() === onTime.day.checkIn);
  if (onTime && punch) punch.punched_at = new Date(toSaudiInstant(onTime.day.date, '08:50')).toISOString();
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
      // A private type as a reader outside its circle sees it (T-0178 R8, T-0247).
      db.pendingLeave.set(`${employee.id}|${date}`, 'private');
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

export const refOf = (employee: Employee): Ref => ({
  id: employee.id,
  employee_code: employee.employee_code,
  full_name_ar: employee.full_name_ar,
  full_name_en: employee.full_name_en,
});

// --- errors --------------------------------------------------------------------------------------

export class Refused extends Error {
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

export async function guard(run: () => Response | Promise<Response>): Promise<Response> {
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

export interface Scope {
  key: string;
  entity: string;
  month: string;
  group: Schemas['SheetPayGroup'] | null;
  from: string;
  to: string;
  computedTo: string | null;
  people: Employee[];
}

export function scopeOf(db: SheetDb, entity: string, month: string, group: string | null = null): Scope {
  if (!/^\d{4}-(0[1-9]|1[0-2])$/.test(month)) throw new Refused(400, 'VALIDATION_FAILED', [{ field: 'month', code: 'INVALID_FORMAT' }]);
  const own = group ? db.groupSheets.find((one) => one.entity === entity && one.month === month && one.group.id === group) : undefined;
  if (own ? own.from > db.time.today : month > db.time.today.slice(0, 7)) throw new Refused(400, 'VALIDATION_FAILED', [{ field: 'month', code: 'IN_THE_FUTURE' }]);
  if (!db.time.employees.some((employee) => employee.legal_entity_id === entity) || (group && !own)) throw new Refused(404, 'NOT_FOUND');
  const from = own?.from ?? `${month}-01`;
  const [year, number] = month.split('-').map(Number) as [number, number];
  const to = own?.to ?? addDays(number === 12 ? `${year + 1}-01-01` : `${year}-${String(number + 1).padStart(2, '0')}-01`, -1);
  const yesterday = addDays(db.time.today, -1);
  const last = to < yesterday ? to : yesterday;
  const people = db.time.employees.filter(
    (employee) =>
      employee.legal_entity_id === entity &&
      (own ? own.people.includes(employee.id) : !db.groupSheets.some((one) => one.entity === entity && one.month === month && one.people.includes(employee.id))) &&
      employee.hire_date <= to &&
      (!employee.end_date || employee.end_date >= from) &&
      (employee.status === 'ACTIVE' || Boolean(employee.end_date)),
  );
  return { key: `${entity}|${month}${own ? `|${own.group.id}` : ''}`, entity, month, group: own?.group ?? null, from, to, computedTo: last < from ? null : last, people };
}

export interface Day {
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
  /** Taken out of the late and early minutes by an approved short absence (T-0207). */
  excused: number;
  /** What an approved overtime request asks for; null = none (T-0207 slice 2). */
  requested: number | null;
  noPattern: boolean;
  /** Exempt from attendance deductions (T-0284). */
  exempt: boolean;
}

/** The proposal: the smaller of the worked and the approved minutes, all of them without a request. */
const offerOfDay = (day: Pick<Day, 'overtime' | 'requested'>) => (day.requested === null ? day.overtime : Math.min(day.overtime, day.requested));

const DAY_END = 17 * 60;
/** Minutes after the end of the day that count as overtime in the mock. */
const OVERTIME_FROM = 30;

export function dayOf(db: SheetDb, employee: Employee, date: string): Day {
  const noPattern = db.noPattern.has(`${employee.id}|${date}`);
  const day = computeDay(db.time, employee, date);
  const out = day.check_out ? saudiTimeOf(day.check_out).split(':').map(Number) : null;
  const beyond = out ? out[0]! * 60 + out[1]! - DAY_END : 0;
  const complete = Boolean(day.check_in && day.check_out);
  const clock = (instant: string | null | undefined) => {
    if (!instant) return null;
    const [h, m] = saudiTimeOf(instant).split(':').map(Number) as [number, number];
    return h * 60 + m;
  };
  const shift = db.time.shifts.find((row) => row.id === day.shift_id);
  const [late, early] = noPattern ? [0, 0] : [day.late_minutes, complete ? day.early_leave_minutes : 0];
  const minutesOf = (time: string) => Number(time.slice(0, 2)) * 60 + Number(time.slice(3, 5));
  const covered =
    shift && !noPattern && day.status === 'PRESENT'
      ? coveredMinutes(db.time, employee.id, date, {
          start: minutesOf(shift.start_time),
          end: minutesOf(shift.end_time),
          grace: shift.grace_minutes,
          in: clock(day.check_in),
          out: complete ? clock(day.check_out) : null,
          late,
          early,
        })
      : { late: 0, early: 0 };
  return {
    date,
    status: noPattern ? 'NOT_SCHEDULED' : day.status,
    scheduled: !noPattern && (day.status === 'PRESENT' || day.status === 'ABSENT'),
    shift: day.shift_id ?? null,
    checkIn: day.check_in ?? null,
    checkOut: day.check_out ?? null,
    late: late - covered.late,
    early: early - covered.early,
    excused: covered.late + covered.early,
    short: 0,
    overtime: !noPattern && day.status === 'PRESENT' && complete && beyond >= OVERTIME_FROM ? beyond : 0,
    requested: approvedOvertime(db.time, employee.id, date),
    noPattern,
    exempt: Boolean(day.deduction_exempt),
  };
}

// An approved or withdrawn overtime request changes the facts: the earlier answer no longer counts (T-0207).
export const factsOf = (day: Day, type: DecidableType) =>
  [type, day.status, day.checkIn, day.checkOut, day.late, day.early, day.short, day.overtime, day.requested ?? '-'].join('/');

function daysOf(db: SheetDb, scope: Scope, employee: Employee): Day[] {
  if (!scope.computedTo) return [];
  return Array.from({ length: daysBetween(scope.from, scope.computedTo) + 1 }, (_, i) => dayOf(db, employee, addDays(scope.from, i)));
}

/** The kinds of rows a day has (a leave or correction that waits is not decided on its own). */
export function typesOf(day: Day): DecidableType[] {
  const types: DecidableType[] = [];
  if (day.noPattern) types.push('NO_PATTERN');
  if (day.status === 'ABSENT') types.push('ABSENCE');
  if (day.status === 'PRESENT' && (day.checkIn === null) !== (day.checkOut === null)) types.push('MISSING_PUNCH');
  if (day.overtime > 0) types.push('OVERTIME');
  // A day an approved short absence settled stays in the list, without minutes.
  if (day.late + day.early + day.short + day.excused > 0) types.push('POLICY');
  return types;
}

export function decisionOf(db: SheetDb, scope: Scope, employee: string, date: string, item: DecidableType) {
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
      excused_minutes: day.excused,
      short_absences: db.time.short.rows
        .filter((row) => row.employee_id === employee.id && row.work_date === day.date && (row.status === 'PENDING' || row.status === 'APPROVED'))
        .map(({ id, approval_request_id, starts_at, ends_at, status }) => ({ id, approval_request_id, starts_at, ends_at, status })),
      deduction_exempt: day.exempt,
      overtime_requests: db.time.overtime.rows
        .filter((row) => row.employee_id === employee.id && row.work_date === day.date && ['PENDING', 'APPROVED', 'REJECTED'].includes(row.status))
        .map(({ id, approval_request_id, minutes, status }) => ({ id, approval_request_id, minutes, status })),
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
      // What costs nothing waits for nobody; a leave that waits stays open.
      const free = day.exempt && ((type === 'ABSENCE' && !leaveType) || type === 'MISSING_PUNCH');
      const waived = policy && inForce !== undefined;
      rows.push({
        ...base,
        type: type === 'ABSENCE' && leaveType ? 'LEAVE_PENDING' : type,
        group: policy ? 'POLICY' : 'DECIDE',
        state: inForce ? 'DECIDED' : policy || free ? 'SETTLED' : 'OPEN',
        must_decide: (type === 'ABSENCE' && !day.exempt) || type === 'OVERTIME',
        facts_key: facts,
        deducted_minutes: policy && !waived && !day.exempt && db.policy.late_deduction === 'MINUTE_RATE' ? day.late : 0,
        overtime:
          type === 'OVERTIME'
            ? {
                minutes: day.overtime,
                offered_minutes: offerOfDay(day),
                requested_minutes: day.requested,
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
    short_minutes: 0, waived_minutes: 0, excused_minutes: 0, missing_punch_days: 0, overtime_accepted_minutes: 0, overtime_refused_minutes: 0,
    overtime_waiting_minutes: 0, deduction_exempt_days: 0,
  };
  for (const day of days) {
    if (day.exempt) totals.deduction_exempt_days! += 1;
    if (day.scheduled) totals.scheduled_days += 1;
    if (day.status === 'PRESENT') totals.present_days += 1;
    if (day.status === 'ON_LEAVE') totals.leave_days += 1;
    if (day.status === 'ABSENT') totals[decided(day, 'ABSENCE')?.decision === 'EXCUSED' ? 'excused_days' : 'absent_days'] += 1;
    if (typesOf(day).includes('MISSING_PUNCH')) totals.missing_punch_days += 1;
    totals.excused_minutes += day.excused;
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

/** The sheet computed from the days as they are now. */
function liveSheet(db: SheetDb, scope: Scope): TimeSheet {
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
  const record = db.records.get(scope.key);
  return {
    legal_entity_id: scope.entity,
    pay_group: scope.group,
    month: scope.month,
    from: scope.from,
    to: scope.to,
    computed_to: scope.computedTo,
    closes_on: scope.to,
    status: 'OPEN',
    month_running: yesterday < scope.to,
    reopened: Boolean(record && record.version > 0),
    version_no: record && record.version > 0 ? record.version : null,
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
    left_out: false,
    facts_key: db.narrowReach ? null : keyOf([items.map((item) => [item.employee.id, item.facts_key, item.decision?.id]), [...db.exclusions.keys()]]),
    pay_run_state: db.payRuns.get(scope.key) ?? 'NONE',
    differences: countsOf(db, scope),
  };
}

/** A short key of some facts; opaque to the page. */
function keyOf(facts: unknown): string {
  let hash = 5381;
  for (const char of JSON.stringify(facts)) hash = ((hash * 33) ^ char.charCodeAt(0)) >>> 0;
  return `facts-${hash.toString(16)}`;
}

export const versionOf = (db: SheetDb, scope: Scope) => db.records.get(scope.key)?.confirmed ?? null;

/** What the page reads: the stored version of a confirmed sheet, the live one otherwise. */
function sheetOf(db: SheetDb, scope: Scope): TimeSheet {
  reconcile(db, scope.entity);
  const version = versionOf(db, scope);
  if (!version) return liveSheet(db, scope);
  return { ...version.sheet, pay_run_state: db.payRuns.get(scope.key) ?? 'NONE', differences: countsOf(db, scope) };
}

const peopleOf = (db: SheetDb, scope: Scope) => versionOf(db, scope)?.people ?? scope.people.map((employee) => personOf(db, scope, employee));
export const rowsOf = (db: SheetDb, scope: Scope) => versionOf(db, scope)?.items ?? scope.people.flatMap((employee) => itemsOf(db, scope, employee));

function mustBeOpen(db: SheetDb, scope: Scope) {
  if (versionOf(db, scope)) throw new Refused(409, 'CONFLICT', [{ field: 'month', code: 'SHEET_CONFIRMED' }]);
}

const conflict = (field: string, code: string) => new Refused(409, 'CONFLICT', [{ field, code }]);

// --- confirming, reopening, differences ----------------------------------------------------------

/** One day as the sheet counts it, with the decisions in force. */
function valueOf(db: SheetDb, scope: Scope, employee: Employee, day: Day): SheetDayValue {
  const decided = (type: DecidableType) => {
    const row = decisionOf(db, scope, employee.id, day.date, type);
    return row?.facts === factsOf(day, type) ? row : undefined;
  };
  const overtime = decided('OVERTIME');
  const accepted = overtime?.decision === 'ACCEPTED' ? (overtime.accepted ?? 0) : 0;
  return {
    status: day.status,
    leave_type_code: day.status === 'ON_LEAVE' ? (db.time.leave.get(`${employee.id}|${day.date}`) ?? null) : null,
    check_in: day.checkIn,
    check_out: day.checkOut,
    missing_punch: typesOf(day).includes('MISSING_PUNCH'),
    absence_excused: day.status === 'ABSENT' && decided('ABSENCE')?.decision === 'EXCUSED',
    minutes_waived: decided('POLICY') !== undefined,
    late_minutes: day.late,
    early_leave_minutes: day.early,
    short_minutes: day.short,
    excused_minutes: day.excused,
    overtime_accepted_minutes: accepted,
    overtime_refused_minutes: overtime ? day.overtime - accepted : 0,
    overtime_waiting_minutes: overtime ? 0 : day.overtime,
    overtime_requested_minutes: day.overtime > 0 ? day.requested : null,
    deduction_exempt: day.exempt,
  };
}

function eventOf(db: SheetDb, event: Pick<SheetEvent, 'kind'> & Partial<SheetEvent>): SheetEvent {
  const actor = db.time.employees.find((row) => row.id === db.me);
  return { at: db.now(), actor: actor ? refOf(actor) : null, version_no: null, closed_through: null, without_effect: false, reason: null, ...event };
}

function recordOf(db: SheetDb, scope: Scope): SheetRecord {
  const record = db.records.get(scope.key) ?? { version: 0, confirmed: null, events: [] };
  db.records.set(scope.key, record);
  return record;
}

/** Stores the sheet as it is now as its next version (no checks: the handler and the demo data do those). */
export function confirmSheet(db: SheetDb, scope: Scope, withoutEffect: boolean, reason: string | null, leftOut = false) {
  const live = liveSheet(db, scope);
  const record = recordOf(db, scope);
  const event = eventOf(db, { kind: 'CONFIRMED', version_no: record.version + 1, closed_through: scope.computedTo, without_effect: withoutEffect, left_out: leftOut, reason });
  const days = new Map<string, SheetDayValue>();
  for (const employee of scope.people) {
    if (withoutEffect || db.exclusions.has(`${scope.key}|${employee.id}`)) continue;
    for (const day of daysOf(db, scope, employee)) days.set(`${employee.id}|${day.date}`, valueOf(db, scope, employee, day));
  }
  record.version += 1;
  record.confirmed = {
    sheet: {
      ...live,
      status: 'CONFIRMED',
      reopened: false,
      version_no: record.version,
      confirmed_at: event.at,
      confirmed_by: event.actor,
      without_effect: withoutEffect,
      left_out: leftOut,
      facts_key: null,
    },
    people: scope.people.map((employee) => personOf(db, scope, employee)),
    items: scope.people.flatMap((employee) => itemsOf(db, scope, employee)),
    days,
  };
  record.events.unshift(event);
  return event;
}

const deducted = (value: SheetDayValue | null) =>
  !value || value.minutes_waived || value.deduction_exempt ? 0 : value.late_minutes + value.early_leave_minutes + value.short_minutes;
const isAbsent = (value: SheetDayValue | null) => value?.status === 'ABSENT' && !value.absence_excused && !value.deduction_exempt;
const hasEffect = (value: SheetDayValue) =>
  isAbsent(value) || deducted(value) > 0 || value.overtime_accepted_minutes + value.overtime_waiting_minutes > 0;

/** Compares every confirmed sheet of the entity with its days as they are now: one waiting difference a person and day. */
function reconcile(db: SheetDb, entity: string) {
  for (const [key, record] of db.records) {
    const version = record.confirmed;
    if (!version || version.sheet.left_out || !key.startsWith(`${entity}|`)) continue;
    const [, month = '', group = null] = key.split('|');
    const scope = scopeOf(db, entity, month, group);
    for (const employee of scope.people) {
      for (const day of daysOf(db, scope, employee)) {
        const before = version.days.get(`${employee.id}|${day.date}`) ?? null;
        const after = valueOf(db, scope, employee, day);
        const rows = db.differences.filter((row) => row.month === scope.month && row.person === employee.id && row.work_date === day.date);
        const pending = rows.find((row) => row.status === 'PENDING');
        const settled = rows.filter((row) => row.status !== 'PENDING' && row.status !== 'VOID').at(-1);
        // A month without punches has nothing to compare until a punch arrives.
        const noPunch = version.sheet.without_effect && !after.check_in && !after.check_out;
        const base = settled ? { ...settled.after, ...ACCEPTED_LATER } : before && { ...before, ...ACCEPTED_LATER };
        const plain = (value: SheetDayValue) => JSON.stringify({ ...value, ...ACCEPTED_LATER, overtime_requested_minutes: null });
        const requestOnly = base !== null && plain(base) === plain(after);
        const accepted = (settled ?? { after: before }).after?.overtime_accepted_minutes ?? 0;
        // A request changes something only where the answer could change (T-0207): an approval that offers no more than
        // was accepted, and a withdrawal on a day where nothing was accepted, change nothing.
        const identical = base !== null && JSON.stringify(base) === JSON.stringify({ ...after, ...ACCEPTED_LATER });
        const same = base
          ? identical ||
            (requestOnly &&
              (after.overtime_requested_minutes == null
                ? accepted === 0
                : Math.min(after.overtime_waiting_minutes, after.overtime_requested_minutes) <= accepted))
          : noPunch || !hasEffect(after);
        if (same) {
          if (pending) Object.assign(pending, { status: 'VOID', decided_at: db.now() });
          continue;
        }
        const facts = {
          after,
          facts_key: keyOf(after),
          against_employee:
            (isAbsent(after) && !isAbsent(before)) ||
            deducted(after) > deducted(before) ||
            after.overtime_accepted_minutes + after.overtime_waiting_minutes < (before?.overtime_accepted_minutes ?? 0),
        };
        if (pending) {
          Object.assign(pending, facts);
          continue;
        }
        db.seq += 1;
        db.differences.push({
          id: uuid('87000000', db.seq),
          legal_entity_id: entity,
          month: scope.month,
          work_date: day.date,
          person: employee.id,
          employee: refOf(employee),
          cause:
            before === null
              ? 'EXCLUSION'
              : requestOnly
                ? 'OVERTIME_REQUEST'
                : (before.excused_minutes ?? 0) !== (after.excused_minutes ?? 0)
                  ? 'SHORT_ABSENCE'
                  : after.status === 'ON_LEAVE'
                    ? 'LEAVE'
                    : after.status === 'HOLIDAY'
                      ? 'HOLIDAY'
                      : 'PUNCH',
          status: 'PENDING',
          before,
          added_to_month: null,
          reason: null,
          decided_by: null,
          decided_at: null,
          created_at: db.now(),
          ...facts,
        });
      }
    }
  }
}

/** Splitting the overtime between accepted, refused and waiting is a decision, not a change of the day. */
const ACCEPTED_LATER = { overtime_accepted_minutes: 0, overtime_refused_minutes: 0, overtime_waiting_minutes: 0 };

function countsOf(db: SheetDb, scope: Scope): TimeSheet['differences'] {
  const rows = db.differences.filter((row) => row.legal_entity_id === scope.entity);
  const waiting = rows.filter((row) => row.status === 'PENDING');
  return {
    earlier: waiting.filter((row) => row.month < scope.month).length,
    since_confirmed: waiting.filter((row) => row.month === scope.month).length,
    added: rows.filter((row) => row.added_to_month === scope.month).length,
  };
}

const isSent = (state: SheetPayRunState | undefined) => state === 'SENT' || state === 'APPROVED' || state === 'LOCKED';
const nextMonth = (month: string) => addDays(`${month}-28`, 5).slice(0, 7);

/** The first later month whose sheet is open and whose pay run was not sent. */
function targetOf(db: SheetDb, row: Pick<StoredDifference, 'legal_entity_id' | 'month'>): string | null {
  return openMonthsOf(db, row)[0] ?? null;
}

/** Every later month whose salary may still take it, the earliest first (= `targetOf`); `db.closedMonths` are taken out. */
function openMonthsOf(db: SheetDb, row: Pick<StoredDifference, 'legal_entity_id' | 'month'>): string[] {
  const months: string[] = [];
  for (let month = nextMonth(row.month); month <= db.time.today.slice(0, 7); month = nextMonth(month)) {
    const key = `${row.legal_entity_id}|${month}`;
    if (!db.records.get(key)?.confirmed && !isSent(db.payRuns.get(key)) && !db.closedMonths?.has(month)) months.push(month);
  }
  return months;
}

function differenceOf(db: SheetDb, { person, ...row }: StoredDifference): SheetDifference {
  const pending = row.status === 'PENDING';
  // ADDED: the other months it may move to, without the one it has (slice 2).
  const open = pending ? openMonthsOf(db, row) : row.status === 'ADDED' ? openMonthsOf(db, row).filter((month) => month !== row.added_to_month) : [];
  return { ...row, own_record: person === db.me, target_month: pending ? targetOf(db, row) : null, open_months: open };
}

const DECIDED_AS = { ADD: 'ADDED', IGNORE: 'IGNORED', SETTLE_OUTSIDE: 'SETTLED_OUTSIDE' } as const satisfies Record<string, SheetDifferenceStatus>;

type SheetDifferenceMoveInput = Schemas['SheetDifferenceMoveInput'];

/** As `attendance::sheet::differences::move` (T-0231 slice 2): the decision stays, only its salary or "settled outside" changes. */
function moveDifference(db: SheetDb, row: StoredDifference, input: SheetDifferenceMoveInput): SheetDifference {
  const invalid = (field: string, code: string) => new Refused(400, 'VALIDATION_FAILED', [{ field, code }]);
  if (row.person === db.me && !db.owner) throw new Refused(403, 'FORBIDDEN', [{ field: 'difference_id', code: 'OWN_RECORD' }]);
  if (row.status !== 'ADDED') throw conflict('difference_id', 'NOT_ADDED');
  if (input.expected_month !== row.added_to_month) throw conflict('expected_month', 'STALE_VERSION');
  const held = db.heldDifferences?.get(row.id);
  if (held) throw conflict('difference_id', held);
  if (db.payrollBusy) throw conflict('difference_id', 'PAYROLL_BUSY');
  const reason = input.reason?.trim() ?? '';
  if (input.settled_outside) {
    if (input.salary_month) throw invalid('salary_month', 'NOT_ALLOWED');
    if (reason.length < 3 || reason.length > 300) throw invalid('reason', reason ? 'INVALID_LENGTH' : 'REQUIRED');
    Object.assign(row, { status: 'SETTLED_OUTSIDE', added_to_month: null, reason });
    return differenceOf(db, row);
  }
  if (reason) throw invalid('reason', 'NOT_ALLOWED');
  if (!input.salary_month) throw invalid('salary_month', 'REQUIRED');
  if (input.salary_month === row.added_to_month) throw invalid('salary_month', 'SAME_MONTH');
  if (!openMonthsOf(db, row).includes(input.salary_month)) throw conflict('salary_month', 'MONTH_NOT_OPEN');
  row.added_to_month = input.salary_month;
  return differenceOf(db, row);
}

function decideDifference(db: SheetDb, row: StoredDifference, input: SheetDifferenceInput): SheetDifference {
  if (row.person === db.me && !db.owner) throw new Refused(403, 'FORBIDDEN', [{ field: 'difference_id', code: 'OWN_RECORD' }]);
  if (!db.records.get(`${row.legal_entity_id}|${row.month}`)?.confirmed) throw conflict('difference_id', 'SHEET_REOPENED');
  if (row.status !== 'PENDING') throw conflict('difference_id', 'ALREADY_DECIDED');
  if (row.facts_key !== input.facts_key) throw conflict('facts_key', 'DAY_CHANGED');
  const invalid = (field: string, code: string) => new Refused(400, 'VALIDATION_FAILED', [{ field, code }]);
  const reason = input.reason?.trim() ?? '';
  const waiting = row.after.overtime_waiting_minutes;
  const minutes = input.accepted_minutes ?? null;
  const add = input.action === 'ADD';
  if (add && waiting > 0 && minutes === null) throw invalid('accepted_minutes', 'REQUIRED');
  if (minutes !== null && (!add || waiting === 0 || minutes < 0 || minutes > waiting)) throw invalid('accepted_minutes', 'INVALID_VALUE');
  // The proposal is the smaller of the two numbers, or the waiting one without a request (T-0207).
  const requested = row.after.overtime_requested_minutes ?? null;
  const proposal = requested === null ? waiting : Math.min(waiting, requested);
  if (!reason && (!add || (minutes !== null && minutes !== proposal))) throw invalid('reason', 'REQUIRED');
  if (reason && (reason.length < 3 || reason.length > 300)) throw invalid('reason', 'INVALID_LENGTH');
  // T-0231: HR may choose another open month; one that cannot take it any more is refused.
  const open = openMonthsOf(db, row);
  if (input.salary_month && !add) throw invalid('salary_month', 'NOT_ALLOWED');
  if (input.salary_month && !open.includes(input.salary_month)) throw conflict('salary_month', 'MONTH_NOT_OPEN');
  const target = input.salary_month ?? targetOf(db, row);
  if (add) {
    if (!target) throw conflict('action', 'NO_OPEN_SHEET');
    if (!scopeOf(db, row.legal_entity_id, target).people.some((employee) => employee.id === row.person)) throw conflict('action', 'NOT_ON_SHEET');
    if (row.against_employee && db.policy.difference_recovery === 'OFF') throw conflict('action', 'RECOVERY_OFF');
    if (db.payrollBusy) throw conflict('action', 'PAYROLL_BUSY');
  }
  const { actor, at } = eventOf(db, { kind: 'CONFIRMED' });
  if (minutes !== null) {
    row.after = {
      ...row.after,
      overtime_accepted_minutes: row.after.overtime_accepted_minutes + minutes,
      overtime_refused_minutes: row.after.overtime_refused_minutes + waiting - minutes,
      overtime_waiting_minutes: 0,
    };
  }
  Object.assign(row, { status: DECIDED_AS[input.action], added_to_month: add ? target : null, reason: reason || null, decided_by: actor, decided_at: at });
  return differenceOf(db, row);
}

function myMonth(db: SheetDb, month: string): MyAttendanceMonth {
  const employee = db.time.employees.find((row) => row.id === db.me);
  if (!employee?.legal_entity_id) throw new Refused(404, 'NOT_FOUND');
  const scope = scopeOf(db, employee.legal_entity_id, month);
  const sheet = sheetOf(db, scope);
  const person = peopleOf(db, scope).find((row) => row.employee.id === db.me);
  if (!person) throw new Refused(404, 'NOT_FOUND');
  return {
    month,
    from: scope.from,
    to: scope.to,
    computed_to: sheet.computed_to,
    status: sheet.status,
    confirmed_at: sheet.confirmed_at,
    without_effect: sheet.without_effect,
    left_out: person.exclusion !== null,
    left_out_reason: person.exclusion?.reason ?? null,
    totals: person.totals,
    days: rowsOf(db, scope)
      .filter((item) => item.employee.id === db.me)
      .sort((a, b) => a.work_date.localeCompare(b.work_date))
      .map((item) => ({
        type: item.type,
        state: item.state,
        work_date: item.work_date,
        day_status: item.day_status,
        check_in: item.check_in,
        check_out: item.check_out,
        late_minutes: item.late_minutes,
        early_leave_minutes: item.early_leave_minutes,
        short_minutes: item.short_minutes,
        excused_minutes: item.excused_minutes,
        deduction_exempt: item.deduction_exempt,
        overtime_minutes: item.overtime?.minutes ?? 0,
        decision: item.decision?.decision ?? null,
        accepted_minutes: item.decision?.accepted_minutes ?? null,
        reason: item.decision?.reason ?? null,
      })),
    differences: db.differences
      .filter((row) => row.person === db.me && row.month === month && row.added_to_month !== null)
      .map(({ work_date, before, after, added_to_month }) => ({ work_date, before, after, added_to_month: added_to_month! })),
  };
}

// --- decisions -----------------------------------------------------------------------------------

const ITEM_OF: Record<SheetDecisionCode, DecidableType> = {
  CONFIRMED: 'ABSENCE',
  EXCUSED: 'ABSENCE',
  KEPT: 'MISSING_PUNCH',
  NOT_WORKED: 'MISSING_PUNCH',
  ACCEPTED: 'OVERTIME',
  REFUSED: 'OVERTIME',
  NOT_A_WORK_DAY: 'NO_PATTERN',
  WAIVED: 'POLICY',
};

export function check(db: SheetDb, scope: Scope, input: SheetDecisionInput, seen: Set<string>): SheetRefusalCode | null {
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
  // Accepting other minutes than the offer needs a reason (T-0207): fewer, or more than an approved request.
  const needs =
    ['EXCUSED', 'NOT_WORKED', 'REFUSED', 'NOT_A_WORK_DAY', 'WAIVED'].includes(input.decision) || (input.decision === 'ACCEPTED' && minutes !== offerOfDay(day));
  if (needs && reason === '') return 'REASON_REQUIRED';
  return reason !== '' && (reason.length < 3 || reason.length > 300) ? 'INVALID_REASON' : null;
}

export function store(db: SheetDb, scope: Scope, input: SheetDecisionInput): string {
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

export function paged<T>(items: T[], url: URL) {
  const limit = Math.min(Number(url.searchParams.get('limit') ?? 50) || 50, 200);
  const offset = Number(url.searchParams.get('cursor') ?? 0) || 0;
  const has_more = offset + limit < items.length;
  return { items: items.slice(offset, offset + limit), page: { has_more, next_cursor: has_more ? String(offset + limit) : null } };
}

const BASE = '*/v1/time/sheets/:entity/:month';

export function createSheetHandlers(db: SheetDb): RequestHandler[] {
  type Params = Record<string, string | readonly string[] | undefined>;
  const scope = (params: Params, request: Request) => scopeOf(db, String(params.entity), String(params.month), new URL(request.url).searchParams.get('pay_group_id'));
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
  const reasonOf = (text: string | null | undefined, least = 3) => {
    const reason = text?.trim() ?? '';
    if (!reason) throw new Refused(400, 'VALIDATION_FAILED', [{ field: 'reason', code: 'REQUIRED' }]);
    if (reason.length < least || reason.length > 300) throw new Refused(400, 'VALIDATION_FAILED', [{ field: 'reason', code: 'INVALID_LENGTH' }]);
    return reason;
  };

  const file = (kind: string) =>
    http.get(`${BASE}/${kind}`, ({ params, request }) =>
      guard(() => {
        scope(params, request);
        if (db.tooManyRows) throw new Refused(400, 'VALIDATION_FAILED', [{ field: 'org_unit_id', code: 'TOO_MANY_ROWS' }]);
        return new HttpResponse('mock file', { headers: { 'content-type': 'application/octet-stream' } });
      }),
    );

  return [
    http.get('*/v1/time/sheets', ({ request }) =>
      guard(() => {
        const month = new URL(request.url).searchParams.get('month') ?? '';
        const items: TimeSheetListItem[] = MOCK_LEGAL_ENTITIES.filter((entity) => db.time.employees.some((row) => row.legal_entity_id === entity.id))
          .flatMap((entity) => [null, ...db.groupSheets.filter((one) => one.entity === entity.id && one.month === month && one.from <= db.time.today)].map((one) => ({ entity, group: one?.group.id ?? null })))
          .filter(({ group }) => group !== null || month <= db.time.today.slice(0, 7))
          .map(({ entity, group }) => {
            const current = scopeOf(db, entity.id, month, group);
            return {
              legal_entity_id: entity.id,
              name_ar: entity.name_ar,
              name_en: entity.name_en,
              pay_group: current.group,
              month,
              from: current.from,
              to: current.to,
              status: versionOf(db, current) ? ('CONFIRMED' as const) : ('OPEN' as const),
              employees: current.people.length,
            };
          })
          .filter((item) => item.employees > 0);
        return HttpResponse.json({ items });
      }),
    ),
    http.post(`${BASE}/confirm`, ({ params, request }) =>
      guard(async () => {
        const current = scope(params, request);
        const input = (await request.json()) as SheetConfirmInput;
        const without = Boolean(input.without_effect || input.left_out);
        const reason = without ? reasonOf(input.reason) : null;
        const sheet = sheetOf(db, current);
        if (db.narrowReach) throw new Refused(403, 'FORBIDDEN', [{ field: 'employees', code: 'OUT_OF_REACH' }]);
        if (sheet.status === 'CONFIRMED') throw conflict('month', 'ALREADY_CONFIRMED');
        if (db.time.today <= sheet.closes_on) throw conflict('month', 'NOT_OVER');
        if (db.payrollBusy) throw conflict('month', 'PAYROLL_BUSY');
        if (input.without_effect && !input.left_out && !sheet.no_punches) throw conflict('without_effect', 'HAS_PUNCHES');
        if (input.facts_key !== sheet.facts_key) throw conflict('facts_key', 'SHEET_CHANGED');
        if (sheet.differences.earlier > 0) throw conflict('differences', 'ITEMS_OPEN');
        const open = db.policy.open_exceptions === 'STOP' ? sheet.counts.open_items : sheet.counts.must_items;
        if (!without && open > 0) throw conflict('items', 'ITEMS_OPEN');
        const event = confirmSheet(db, current, without, reason, Boolean(input.left_out));
        return HttpResponse.json({ status: 'CONFIRMED', version_no: event.version_no, at: event.at });
      }),
    ),
    http.post(`${BASE}/reopen`, ({ params, request }) =>
      guard(async () => {
        const current = scope(params, request);
        const reason = reasonOf(((await request.json()) as { reason?: string }).reason, 10);
        const record = recordOf(db, current);
        if (db.narrowReach) throw new Refused(403, 'FORBIDDEN', [{ field: 'employees', code: 'OUT_OF_REACH' }]);
        if (!record.confirmed) throw conflict('month', 'NOT_CONFIRMED');
        if (isSent(db.payRuns.get(current.key))) throw conflict('month', 'PAYROLL_SENT');
        if (db.payrollBusy) throw conflict('month', 'PAYROLL_BUSY');
        const rows = db.differences.filter((row) => row.legal_entity_id === current.entity && row.month === current.month);
        if (rows.some((row) => row.status === 'ADDED' || row.status === 'SETTLED_OUTSIDE')) throw conflict('differences', 'DIFFERENCE_SETTLED');
        const event = eventOf(db, { kind: 'REOPENED', version_no: record.version, reason });
        rows.filter((row) => row.status === 'PENDING').forEach((row) => Object.assign(row, { status: 'VOID', decided_at: event.at }));
        record.confirmed = null;
        record.events.unshift(event);
        return HttpResponse.json({ status: 'OPEN', version_no: record.version, at: event.at });
      }),
    ),
    http.get(`${BASE}/history`, ({ params, request }) => guard(() => HttpResponse.json({ items: db.records.get(scope(params, request).key)?.events ?? [] }))),
    file('pdf'),
    file('xlsx'),
    http.get('*/v1/time/sheet-differences', ({ request }) =>
      guard(() => {
        const url = new URL(request.url);
        const entity = url.searchParams.get('legal_entity_id') ?? '';
        const status = url.searchParams.get('status') ?? 'PENDING';
        const month = url.searchParams.get('month');
        const addedTo = url.searchParams.get('added_to_month');
        reconcile(db, entity);
        const rows = db.differences
          .filter((row) => row.legal_entity_id === entity && row.status === status && (!month || row.month === month) && (!addedTo || row.added_to_month === addedTo))
          .sort((a, b) => a.work_date.localeCompare(b.work_date))
          .map((row) => differenceOf(db, row));
        return HttpResponse.json({ ...paged(rows, url), total: rows.length });
      }),
    ),
    http.get('*/v1/time/sheet-differences/:difference', ({ params }) =>
      guard(() => {
        const row = db.differences.find((item) => item.id === params.difference);
        if (!row) throw new Refused(404, 'NOT_FOUND');
        reconcile(db, row.legal_entity_id);
        return HttpResponse.json(differenceOf(db, row));
      }),
    ),
    http.post('*/v1/time/sheet-differences/:difference/decide', ({ params, request }) =>
      guard(async () => {
        const input = (await request.json()) as SheetDifferenceInput;
        const row = db.differences.find((item) => item.id === params.difference);
        if (!row) throw new Refused(404, 'NOT_FOUND');
        reconcile(db, row.legal_entity_id);
        return HttpResponse.json(decideDifference(db, row, input));
      }),
    ),
    http.post('*/v1/time/sheet-differences/:difference/move', ({ params, request }) =>
      guard(async () => {
        const input = (await request.json()) as SheetDifferenceMoveInput;
        const row = db.differences.find((item) => item.id === params.difference);
        if (!row) throw new Refused(404, 'NOT_FOUND');
        return HttpResponse.json(moveDifference(db, row, input));
      }),
    ),
    http.get('*/v1/me/attendance-months/:month', ({ params }) => guard(() => HttpResponse.json(myMonth(db, String(params.month))))),
    http.get(BASE, ({ params, request }) => guard(() => HttpResponse.json(sheetOf(db, scope(params, request))))),
    http.get(`${BASE}/employees`, ({ params, request }) =>
      guard(() => {
        const current = scope(params, request);
        const url = new URL(request.url);
        const state = url.searchParams.get('state');
        const people = peopleOf(db, current)
          .filter((row) => matches({ ...row.employee, unit: row.org_unit_id }, url))
          .filter((row) => !state || row.state === state);
        return HttpResponse.json(paged(people, url));
      }),
    ),
    http.get(`${BASE}/items`, ({ params, request }) =>
      guard(() => {
        const current = scope(params, request);
        const url = new URL(request.url);
        const read = (name: string) => url.searchParams.get(name);
        const type = read('type');
        const group = type ? (type === 'POLICY' ? 'POLICY' : 'DECIDE') : (read('group') ?? 'DECIDE');
        const state = read('state') ?? (group === 'POLICY' ? null : 'OPEN');
        const only = read('employee_id');
        const byEmployee = read('sort') === 'EMPLOYEE';
        const rows = rowsOf(db, current)
          .filter(
            (item) =>
              (!only || item.employee.id === only) &&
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
        const current = scope(params, request);
        mustBeOpen(db, current);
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
    http.delete(`${BASE}/decisions/:decision`, ({ params, request }) =>
      guard(() => {
        const current = scope(params, request);
        mustBeOpen(db, current);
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
        const current = scope(params, request);
        mustBeOpen(db, current);
        const reason = reasonOf(((await request.json()) as { reason?: string }).reason);
        const employee = person(current, String(params.employee));
        const me = db.time.employees.find((row) => row.id === db.me);
        const exclusion = { reason, excluded_by: me ? refOf(me) : null, excluded_at: db.now() };
        db.exclusions.set(`${current.key}|${employee.id}`, exclusion);
        return HttpResponse.json(exclusion);
      }),
    ),
    http.delete(`${BASE}/exclusions/:employee`, ({ params, request }) =>
      guard(() => {
        const current = scope(params, request);
        mustBeOpen(db, current);
        const employee = person(current, String(params.employee));
        if (!db.exclusions.delete(`${current.key}|${employee.id}`)) throw new Refused(404, 'NOT_FOUND');
        return new HttpResponse(null, { status: 204 });
      }),
    ),
    http.post(`${BASE}/opinions`, ({ params, request }) =>
      guard(async () => {
        const current = scope(params, request);
        mustBeOpen(db, current);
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
    http.post(`${BASE}/team-review`, ({ params, request }) =>
      guard(() => {
        const current = scope(params, request);
        mustBeOpen(db, current);
        const at = db.now();
        recordOf(db, current).events.unshift(eventOf(db, { kind: 'TEAM_REVIEWED', at }));
        db.reviewedAt.set(current.key, at);
        return HttpResponse.json({ employee_count: current.people.filter((employee) => employee.id !== db.me).length, reviewed_at: at });
      }),
    ),
  ];
}
