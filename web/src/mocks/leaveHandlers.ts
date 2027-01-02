import { addDays, daysBetween, isCivilDate, todayCivilDate } from '@datropix/date-utils';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { asApiObject } from '@/modules/approvals/approvalsTypes';
import type {
  BalanceAdjustmentInput,
  DayPart,
  HalfDay,
  Holiday,
  HolidayEdit,
  HolidayInput,
  HolidayStatus,
  HolidayTouchedLeave,
  LeaveBalance,
  LeaveCalendarEntry,
  LeaveCancellationPreview,
  LeavePayRun,
  LeaveRequest,
  LeaveRequestInput,
  LeaveType,
  LeaveTypeCreateInput,
  LeaveTypeFloor,
  LeaveTypeVersionInput,
} from '@/modules/leave/leaveTypes';
import { LEAVE_APPROVAL_TYPE_CODE } from '@/modules/leave/leaveTypes';
import { type FilesDb, takeFiles } from './filesHandlers';
import type { Employee } from '@/modules/people/peopleTypes';
import { type ApprovalsDb, MOCK_COLLEAGUE, MOCK_ME, MOCK_TYPE_DEFAULTS, assignMock, submitMockRequest } from './approvalsHandlers';
import { type LeaveChangesDb, addLeaveChangeType, createLeaveChangeHandlers, withChanges } from './leaveChangeHandlers';
import { createPeopleDb, employeeId } from './peopleData';

/**
 * MSW handlers for the T-0118 leave API (same paths and shapes as `contracts/openapi.yaml`): types as
 * labour-law data, accrual from the hire date, working-day count (Fri + Sat weekend, holidays), the
 * main request rules, and — when an approvals mock is passed — the approvals request behind each leave
 * request (its status follows the approvals decision, like the backend's outbox job). Synthetic data only.
 */

const T0 = '2026-12-01T07:00:00Z';
const WEEKEND = [5, 6];
const pad = (n: number) => n.toString(16).padStart(12, '0');
const uuid = (prefix: string, n: number) => `${prefix}-0000-4000-8000-${pad(n)}`;

export interface LeaveDb {
  employees: Employee[];
  /** The employee the signed-in user is linked to (null = not linked). */
  me: string | null;
  types: LeaveType[];
  holidays: Holiday[];
  /** T-0254 S4: every PUT body, as sent (a PUT replaces the whole holiday). */
  holidayPuts?: HolidayInput[];
  requests: LeaveRequest[];
  adjustments: Array<{ employee_id: string; leave_type_code: string; days_x100: number }>;
  approvals?: ApprovalsDb;
  /** The file store, for the papers of requests (T-0208). */
  files?: FilesDb;
  /** The signed-in user holds `leave.paper.open`. */
  opensPapers: boolean;
  /** T-0221: the pay runs of the company (a leave names those with a day of it). */
  payRuns: LeavePayRun[];
  /** Payroll processes a run right now: the cancelling answers 409 PAYROLL_BUSY. */
  payrollBusy: boolean;
  /** The company has not said yet whether a sick leave needs a paper (T-0229). */
  asksPaper?: boolean;
  /** Imported requests whose days are not in the used days. */
  uncounted: Set<string>;
  /** `leave.annual_availability` (T-0252 S2); absent = ACCRUED. The submit check reads it like the server. */
  annualAvailability?: 'ACCRUED' | 'FULL_YEAR';
  /** T-0254 S1: `leave.request_max_past_days` / `_future_days` (-1 = no limit); absent = no limit on both sides. */
  requestWindow?: { past: number; future: number };
  /** The caller holds `leave.request.outside_window` with the employees in scope. */
  outsideWindow?: boolean;
  /** The reasons given to pass the window, by request id (the server writes them in the audit entry). */
  windowReasons?: Map<string, string>;
  /** T-0253: the company switch `leave.half_day_enabled`; absent = off (whole days only). */
  halfDay?: boolean;
  /**
   * T-0253: the work periods (`HH:MM` start and end) of an employee's shift on a date, or `OPEN` for a pattern without
   * fixed times. Absent = one period 08:00-16:00 on every work day. An empty list = no shift that day.
   */
  shiftOf?: (employee: string, date: string) => ReadonlyArray<readonly [string, string]> | 'OPEN';
  /**
   * T-0254 S5: whose leave the signed-in user's `leave.request.read` covers on the calendar. Absent or COMPANY = everyone;
   * TEAM = the employees whose manager is `me` (the only team this mock knows); SELF = nobody else; NONE = the
   * permission is not held (403). The caller's own leave is in the answer of every reach but NONE, like the server.
   */
  calendarReach?: 'COMPANY' | 'TEAM' | 'SELF' | 'NONE';
  /** T-0254 S2: requests sent before the counted dates were kept; the calendar leaves `counted_dates` out for them. */
  withoutCountedDates?: Set<string>;
  /** T-0153: the requests to change an approved leave, and the company's two settings of them. */
  changes?: LeaveChangesDb;
  today: string;
  seq: number;
}

/** The law's minimum of a statutory type (T-0178 R9): in this mock, the seeded version is the law. */
function floorOf(leaveType: LeaveType): LeaveTypeFloor {
  return {
    balance_rule: leaveType.balance_rule,
    day_count: leaveType.day_count,
    annual_days: leaveType.annual_days,
    annual_days_after: leaveType.annual_days_after,
    threshold_years: leaveType.threshold_years,
    pay_tiers: leaveType.pay_tiers,
    pay_bp: leaveType.pay_bp,
    min_days: leaveType.min_days,
    max_days: leaveType.max_days,
    min_service_days: leaveType.min_service_days,
    gender: leaveType.gender,
    // Art. 117: a sick leave may ask for a paper from the first day.
    paper_after_days: leaveType.code === 'SICK' ? 0 : null,
    event_window_days: leaveType.event_window_days ?? null,
    min_notice_days: leaveType.min_notice_days ?? 0,
    private: leaveType.private ?? false,
    event_rule: leaveType.event_rule ?? 'NONE',
    self_service: leaveType.self_service ?? true,
    max_days_per_year_allowed: leaveType.code === 'UNPAID',
  };
}

function type(code: string, name_ar: string, name_en: string, extra: Partial<LeaveType>): LeaveType {
  const made: LeaveType = {
    id: uuid('50000000', code.length * 7 + code.charCodeAt(0)),
    code,
    effective_from: '2020-01-01',
    name_ar,
    name_en,
    enabled: true,
    balance_rule: 'NONE',
    day_count: 'WORKING',
    annual_days: null,
    annual_days_after: null,
    threshold_years: null,
    pay_tiers: null,
    pay_bp: 10000,
    min_days: null,
    max_days: null,
    once_per_employment: false,
    min_service_days: 0,
    gender: null,
    origin: 'STATUTORY',
    event_rule: 'NONE',
    event_window_days: null,
    self_service: true,
    private: false,
    min_notice_days: 0,
    law_ref: null,
    max_days_per_year: null,
    audience: null,
    request_max_past_days: null,
    request_max_future_days: null,
    half_day_allowed: false,
    ...extra,
  };
  return made.origin === 'COMPANY' ? { ...made, floor: null } : { ...made, floor: extra.floor ?? floorOf(made) };
}

export function defaultLeaveTypes(): LeaveType[] {
  return [
    type('ANNUAL', 'إجازة سنوية', 'Annual leave', { balance_rule: 'ACCRUAL', annual_days: 21, annual_days_after: 30, threshold_years: 5, law_ref: 'Art. 109' }),
    type('SICK', 'إجازة مرضية', 'Sick leave', {
      law_ref: 'Art. 117',
      balance_rule: 'SICK_TIERS',
      day_count: 'CALENDAR',
      pay_tiers: [
        { days: 30, pay_bp: 10000 },
        { days: 60, pay_bp: 7500 },
        { days: 30, pay_bp: 0 },
      ],
      max_days: 120,
    }),
    type('MARRIAGE', 'إجازة زواج', 'Marriage leave', { max_days: 5, once_per_employment: true, event_rule: 'OPTIONAL', law_ref: 'Art. 113' }),
    type('BEREAVEMENT', 'إجازة وفاة', 'Bereavement leave', { max_days: 5, event_rule: 'REQUIRED', law_ref: 'Art. 113' }),
    // Its own id: the one made from the code is the same as BEREAVEMENT's (q889-1).
    type('PATERNITY', 'إجازة مولود', 'Paternity leave', { id: uuid('50000000', 903), max_days: 3, gender: 'MALE', event_rule: 'REQUIRED', law_ref: 'Art. 113' }),
    type('HAJJ', 'إجازة حج', 'Hajj leave', { day_count: 'CALENDAR', min_days: 10, max_days: 15, once_per_employment: true, min_service_days: 730, law_ref: 'Art. 114' }),
    type('EXAM', 'إجازة امتحان', 'Exam leave', { event_rule: 'OPTIONAL', law_ref: 'Art. 115' }),
    type('UNPAID', 'إجازة بدون أجر', 'Unpaid leave', { day_count: 'CALENDAR', pay_bp: 0, law_ref: 'Art. 116' }),
    // T-0248 S4: an event counted from the expected birth, and a private type only HR records (Art. 160).
    type('MATERNITY', 'إجازة وضع', 'Maternity leave', {
      id: uuid('50000000', 901),
      day_count: 'CALENDAR',
      max_days: 84,
      gender: 'FEMALE',
      event_rule: 'REQUIRED',
      law_ref: 'Art. 151(1)',
    }),
    type('IDDAH', 'إجازة عدة', 'Iddah leave (4 months and 10 days)', {
      id: uuid('50000000', 902),
      day_count: 'CALENDAR',
      max_days: 130,
      gender: 'FEMALE',
      event_rule: 'REQUIRED',
      self_service: false,
      private: true,
      law_ref: 'Art. 160',
    }),
  ];
}

/** A company's own type (T-0248): asked for by employees with 6 months of service, at most 10 days a request, 15 a year. */
export function companyLeaveType(): LeaveType {
  return type('co_training', 'إجازة تدريب', 'Training leave', {
    origin: 'COMPANY',
    effective_from: '2026-01-01',
    max_days: 10,
    max_days_per_year: 15,
    audience: { min_service_months: 6 },
  });
}

/** Where a statutory version gives less than its law (backend `law::below_floor`), by contract field. */
function belowFloor(floor: LeaveTypeFloor, version: LeaveType): string[] {
  const atLeast = (own: number | null | undefined, law: number | null) => own === null || own === undefined || (law !== null && own >= law);
  const fields: string[] = [];
  if (!version.enabled) fields.push('enabled');
  if (version.balance_rule !== floor.balance_rule) fields.push('balance_rule');
  if (floor.day_count === 'WORKING' && version.day_count === 'CALENDAR') fields.push('day_count');
  if (floor.annual_days !== null && version.annual_days !== null && version.annual_days < floor.annual_days) fields.push('annual_days');
  if (floor.annual_days_after !== null && version.annual_days_after !== null && version.annual_days_after < floor.annual_days_after) fields.push('annual_days_after');
  if (floor.threshold_years !== null && version.threshold_years !== null && version.threshold_years > floor.threshold_years) fields.push('threshold_years');
  if (version.pay_bp < floor.pay_bp) fields.push('pay_bp');
  if ((version.min_days ?? 1) > (floor.min_days ?? 1)) fields.push('min_days');
  if (!atLeast(version.max_days, floor.max_days)) fields.push('max_days');
  if (version.min_service_days > floor.min_service_days) fields.push('min_service_days');
  if (version.gender && version.gender !== floor.gender) fields.push('gender');
  if (!atLeast(version.paper_after_days, floor.paper_after_days)) fields.push('paper_after_days');
  if (floor.private && !version.private) fields.push('private');
  if (floor.event_rule === 'REQUIRED' && version.event_rule !== 'REQUIRED') fields.push('event_rule');
  if (!floor.self_service && version.self_service) fields.push('self_service');
  if (version.max_days_per_year !== null && version.max_days_per_year !== undefined && !floor.max_days_per_year_allowed) fields.push('max_days_per_year');
  return fields;
}

/** An audience that names nobody and no rule is "every active employee": stored as null, like the server. */
function narrowAudience(audience: LeaveType['audience']): LeaveType['audience'] {
  if (!audience) return null;
  const lists = [audience.legal_entity_ids, audience.org_unit_ids, audience.role_codes, audience.group_ids, audience.include, audience.exclude];
  return lists.some((list) => (list?.length ?? 0) > 0) || audience.min_service_months ? audience : null;
}

function holiday(n: number, date: string, code: string, ar: string, en: string, extra: Partial<Holiday> = {}): Holiday {
  return {
    id: uuid('60000000', n),
    holiday_date: date,
    end_date: date,
    code,
    name_ar: ar,
    name_en: en,
    description: null,
    status: 'CONFIRMED',
    applies_to: 'COMPANY',
    work_location_ids: [],
    area_ids: [],
    org_unit_ids: [],
    extends_probation: false,
    ...extra,
  };
}

export function createLeaveDb({
  employees = createPeopleDb().employees,
  me = employeeId(0),
  approvals,
  files,
  opensPapers = false,
  today = todayCivilDate(),
  withRequests = true,
  withCompanyType = false,
  halfDays = false,
}: {
  employees?: Employee[];
  me?: string | null;
  approvals?: ApprovalsDb;
  files?: FilesDb;
  opensPapers?: boolean;
  today?: string;
  withRequests?: boolean;
  /** Seeds the company's own type `co_training` (T-0248). */
  withCompanyType?: boolean;
  /** T-0253: the company switch on, and the annual leave may be taken as a half day. */
  halfDays?: boolean;
} = {}): LeaveDb {
  const seeded = withCompanyType ? [...defaultLeaveTypes(), companyLeaveType()] : defaultLeaveTypes();
  const db: LeaveDb = {
    employees,
    me,
    types: halfDays ? seeded.map((one) => (one.code === 'ANNUAL' ? { ...one, half_day_allowed: true } : one)) : seeded,
    halfDay: halfDays,
    holidays: [
      holiday(1, '2026-02-22', 'FOUNDING_DAY', 'يوم التأسيس', 'Founding Day'),
      holiday(2, '2026-03-20', 'EID_AL_FITR', 'عيد الفطر', 'Eid al-Fitr'),
      holiday(3, '2026-05-27', 'EID_AL_ADHA', 'عيد الأضحى', 'Eid al-Adha'),
      holiday(4, '2026-09-23', 'NATIONAL_DAY', 'اليوم الوطني', 'National Day'),
      holiday(5, '2027-02-22', 'FOUNDING_DAY', 'يوم التأسيس', 'Founding Day'),
      holiday(6, '2027-09-23', 'NATIONAL_DAY', 'اليوم الوطني', 'National Day'),
      // T-0254 S4: a seeded range HR has not confirmed yet (shown, never applied).
      holiday(7, '2027-03-09', 'EID_AL_FITR', 'عيد الفطر', 'Eid al-Fitr', { end_date: '2027-03-12', status: 'PROPOSED' }),
    ],
    requests: [],
    adjustments: [],
    approvals,
    files,
    opensPapers,
    payRuns: [],
    payrollBusy: false,
    uncounted: new Set(),
    today,
    seq: 0,
  };
  if (files) linkPapers(db, files);
  if (approvals && !approvals.types.some((t) => t.code === LEAVE_APPROVAL_TYPE_CODE)) {
    const typeId = uuid('10000000', 99);
    approvals.types.push({
      id: typeId,
      code: LEAVE_APPROVAL_TYPE_CODE,
      name_ar: 'طلب إجازة',
      name_en: 'Leave request',
      module: 'leave',
      enabled: true,
      submit_mode: 'BOTH',
      created_at: T0,
      updated_at: T0,
      ...MOCK_TYPE_DEFAULTS,
    });
    approvals.chains.push({
      id: uuid('20000000', 99),
      request_type_id: typeId,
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
  if (approvals) addLeaveChangeType(approvals);
  if (withRequests && employees.length > 3) {
    const month = today.slice(0, 7);
    const day = (n: number) => `${month}-${String(n).padStart(2, '0')}`;
    seed(db, employees[0]!.id, 'ANNUAL', day(8), day(10), 'APPROVED');
    seed(db, employees[1]!.id, 'SICK', day(3), day(5), 'APPROVED');
    seed(db, employees[2]!.id, 'ANNUAL', day(14), day(18), 'PENDING', MOCK_COLLEAGUE);
    seed(db, employees[3]!.id, 'EXAM', day(21), day(21), 'APPROVED');
  }
  return db;
}

/** A request already decided (or waiting), as the demo and tests seed them; `part` = a half day of the one date (T-0253). */
export function seed(
  db: LeaveDb,
  employee: string,
  code: string,
  start: string,
  end: string,
  status: LeaveRequest['status'],
  requester?: string,
  part?: DayPart,
) {
  const request = create(db, employee, { leave_type_code: code, start_date: start, end_date: end, ...(part ? { day_part: part } : {}) }, requester ?? MOCK_ME, false);
  request.status = status;
  if (status !== 'PENDING') request.decided_at = T0;
  if (db.approvals && request.approval_request_id) {
    const approval = db.approvals.requests.find((r) => r.id === request.approval_request_id);
    if (approval && status === 'PENDING') {
      // Waiting for me (I am the direct manager in the demo).
      assignMock(approval, MOCK_ME);
    } else if (approval) {
      approval.status = status === 'APPROVED' ? 'APPROVED' : 'REJECTED';
      approval.current_step = null;
      assignMock(approval, null);
      approval.decided_at = T0;
    }
  }
}

// --- rules ---------------------------------------------------------------------------------------

export class MockError extends Error {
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
export const invalid = (field: string, code: string) => new MockError(400, 'VALIDATION_FAILED', [{ field, code }]);

function dayOfWeek(date: string): number {
  return new Date(`${date}T00:00:00Z`).getUTCDay();
}

/**
 * T-0254 S4: a CONFIRMED holiday covers its range for whom it applies. In this mock an employee has a department only
 * (no work location or area), so a CHOSEN holiday applies through `org_unit_ids` (sub-units not followed); with no
 * employee named, only whole-company holidays count.
 */
export function holidayOn(db: LeaveDb, date: string, employee?: string): boolean {
  const person = employee ? db.employees.find((e) => e.id === employee) : undefined;
  return db.holidays.some(
    (h) =>
      (h.status ?? 'CONFIRMED') === 'CONFIRMED' &&
      h.holiday_date <= date &&
      (h.end_date ?? h.holiday_date) >= date &&
      ((h.applies_to ?? 'COMPANY') === 'COMPANY' || (!!person?.org_unit_id && (h.org_unit_ids ?? []).includes(person.org_unit_id))),
  );
}

export function countDays(db: LeaveDb, leaveType: LeaveType, start: string, end: string, employee?: string) {
  const calendar = daysBetween(start, end) + 1;
  let working = 0;
  for (let i = 0; i < calendar; i += 1) {
    const date = addDays(start, i);
    if (!WEEKEND.includes(dayOfWeek(date)) && !holidayOn(db, date, employee)) working += 1;
  }
  return { calendar_days: calendar, working_days: working, days: leaveType.day_count === 'WORKING' ? working : calendar };
}

/** Hundredths of a day a request takes from a balance: 50 for a half day (T-0253), else its days. */
export const x100 = (request: LeaveRequest) => request.days_x100 ?? request.days * 100;

const DEFAULT_SHIFT: ReadonlyArray<readonly [string, string]> = [['08:00', '16:00']];
const MINUTES_PER_DAY = 1440;

/** A work period as minutes from the midnight of its day; one that ends at or before its start ends on the next day. */
function span([start, end]: readonly [string, string]): [number, number] {
  const minutes = (clock: string) => Number(clock.slice(0, 2)) * 60 + Number(clock.slice(3, 5));
  const from = minutes(start);
  const to = minutes(end);
  return [from, to <= from ? to + MINUTES_PER_DAY : to];
}

/**
 * T-0253, like the backend's `half_day::window_of`: one work period is cut at its midpoint, two periods are the two
 * halves; no shift, an open pattern and three periods have no half (the refusal code is returned).
 */
export function halfWindow(db: LeaveDb, employee: string, date: string, part: DayPart): HalfDay | string {
  const periods = db.shiftOf?.(employee, date) ?? DEFAULT_SHIFT;
  if (periods === 'OPEN') return 'SHIFT_WITHOUT_FIXED_TIMES';
  if (periods.length === 0) return 'NO_SHIFT_THAT_DAY';
  if (periods.length > 2) return 'MORE_THAN_TWO_PERIODS';
  let window: [number, number];
  if (periods.length === 1) {
    const [start, end] = span(periods[0]!);
    const middle = start + Math.floor((end - start) / 2);
    window = part === 'FIRST_HALF' ? [start, middle] : [middle, end];
  } else {
    window = span(periods[part === 'FIRST_HALF' ? 0 : 1]!);
  }
  const [start, end] = window;
  if (start >= end) return 'SHIFT_WITHOUT_FIXED_TIMES';
  const clock = (minute: number) => {
    const inDay = minute % MINUTES_PER_DAY;
    return `${String(Math.floor(inDay / 60)).padStart(2, '0')}:${String(inDay % 60).padStart(2, '0')}`;
  };
  return { day_part: part, start_time: clock(start), end_time: clock(end), starts_next_day: start >= MINUTES_PER_DAY, ends_next_day: end >= MINUTES_PER_DAY };
}

/**
 * The half of a half-day request, or the 400 on `day_part` (backend `requests::half_of`, in its order): the company
 * switch, the type's own switch and the rules behind it, a work day of his, a shift that can be cut.
 */
function halfDayOf(db: LeaveDb, leaveType: LeaveType, employee: string | undefined, date: string, part: DayPart, workingDays: number): HalfDay {
  const refuse = (code: string) => invalid('day_part', code);
  if (!db.halfDay) throw refuse('HALF_DAY_DISABLED');
  if (!leaveType.half_day_allowed || leaveType.balance_rule === 'SICK_TIERS' || leaveType.pay_tiers || (leaveType.event_rule ?? 'NONE') !== 'NONE') {
    throw refuse('NOT_ALLOWED_FOR_TYPE');
  }
  if (leaveType.pay_bp !== 10000) throw refuse('NEEDS_FULL_PAY');
  if (workingDays === 0 || !employee) throw refuse('NO_SHIFT_THAT_DAY');
  const window = halfWindow(db, employee, date, part);
  if (typeof window === 'string') throw refuse(window);
  return window;
}

/** What the server refuses on a type's `half_day_allowed` (backend `types::validate`); null = it may be saved. */
function halfDayTypeProblem(version: LeaveType): string | null {
  if (!version.half_day_allowed) return null;
  const halfDayType = version.origin === 'COMPANY' || version.code === 'ANNUAL';
  if (!halfDayType || version.balance_rule === 'SICK_TIERS' || version.pay_tiers || (version.event_rule ?? 'NONE') !== 'NONE') return 'NOT_ALLOWED';
  return version.pay_bp === 10000 ? null : 'NEEDS_FULL_PAY';
}

export function findType(db: LeaveDb, code: string): LeaveType {
  const found = db.types.filter((t) => t.code === code).sort((a, b) => (a.effective_from < b.effective_from ? 1 : -1));
  const current = found.find((t) => t.effective_from <= db.today) ?? found[0];
  if (!current) throw invalid('leave_type_code', 'NOT_FOUND');
  return current;
}

export function syncStatus(db: LeaveDb, request: LeaveRequest) {
  if (!db.approvals || !request.approval_request_id || request.status !== 'PENDING') return;
  const approval = db.approvals.requests.find((r) => r.id === request.approval_request_id);
  if (!approval) return;
  const next = { APPROVED: 'APPROVED', REJECTED: 'REJECTED', CANCELLED: 'CANCELLED' } as const;
  const status = next[approval.status as keyof typeof next];
  if (status) {
    request.status = status;
    request.decided_at = approval.decided_at ?? T0;
  }
}

function accruedX100(hire: string, asOf: string, leaveType: LeaveType): number {
  if (asOf < hire) return 0;
  const days = daysBetween(hire, asOf);
  const before = Math.min(days, 5 * 365);
  const after = Math.max(0, days - 5 * 365);
  const base = leaveType.annual_days ?? 0;
  const later = leaveType.annual_days_after ?? base;
  return Math.floor(((before * base + after * later) * 100) / 365);
}

/** The first anniversary of `hire` later than `day` (the hire date for a day before it); 29 Feb → 28 Feb. */
export function nextServiceYearStart(hire: string, day: string): string {
  if (day < hire) return hire;
  const [year, month, date] = hire.split('-') as [string, string, string];
  for (let y = Math.max(Number(year), Number(day.slice(0, 4)) - 1); ; y += 1) {
    const leap = (y % 4 === 0 && y % 100 !== 0) || y % 400 === 0;
    const next = `${String(y).padStart(4, '0')}-${month}-${month === '02' && date === '29' && !leap ? '28' : date}`;
    if (next > day) return next;
  }
}

export function balancesOf(db: LeaveDb, employee: Employee, asOf = db.today): LeaveBalance[] {
  db.requests.forEach((r) => syncStatus(db, r));
  const sum = (code: string, status: LeaveRequest['status']) =>
    db.requests.filter((r) => r.employee_id === employee.id && r.leave_type_code === code && r.status === status).reduce((n, r) => n + x100(r), 0);
  const items: LeaveBalance[] = [];
  for (const code of ['ANNUAL', 'SICK']) {
    const leaveType = findType(db, code);
    const adjustment = db.adjustments
      .filter((a) => a.employee_id === employee.id && a.leave_type_code === code)
      .reduce((n, a) => n + a.days_x100, 0);
    const entitled =
      leaveType.balance_rule === 'ACCRUAL'
        ? accruedX100(employee.hire_date, asOf, leaveType)
        : (leaveType.pay_tiers ?? []).reduce((n, t) => n + t.days * 100, 0);
    const used = sum(code, 'APPROVED');
    const pending = sum(code, 'PENDING');
    const sick = db.requests
      .filter((r) => r.employee_id === employee.id && r.leave_type_code === code && r.status === 'APPROVED')
      .map((r) => r.start_date)
      .sort()[0];
    // The mock knows one sick year: 12 months from the first sick day (T-0228).
    const lastSickDay = sick ? addDays(`${Number(sick.slice(0, 4)) + 1}${sick.slice(4)}`, -1) : '';
    items.push({
      ...(leaveType.balance_rule === 'SICK_TIERS' && sick && sick <= asOf && asOf <= lastSickDay ? { sick_year: { first_day: sick, last_day: lastSickDay } } : {}),
      leave_type_code: code,
      balance_rule: leaveType.balance_rule,
      // T-0118b carry-over: the mock never forfeits (no carry-over cap configured in the demo data).
      forfeited_x100: 0,
      not_counted: null,
      entitled_x100: entitled,
      adjustment_x100: adjustment,
      used_x100: used,
      pending_x100: pending,
      available_x100: entitled + adjustment - used - pending,
    });
  }
  return items;
}

/** The carry cap the mock's year-end rule keeps (the default `leave.annual_carry_over_max_days`, CARRY_UP_TO). */
export const MOCK_CARRY_CAP_DAYS = 30;

/**
 * T-0252 S4, as the server adds it to the balance list only: each ACCRUAL balance gets the breakdown of its leave year
 * (the mock cuts service years, JOINING_DATE) and each SICK_TIERS balance what is left of each pay tier. The figures add
 * up the way the server's do: available = opening + earned − taken − booked − pending.
 */
export function withBalanceDetail(db: LeaveDb, employee: Employee, items: LeaveBalance[], asOf = db.today): LeaveBalance[] {
  return items.map((balance) => {
    const leaveType = findType(db, balance.leave_type_code);
    const requests = db.requests.filter((r) => r.employee_id === employee.id && r.leave_type_code === balance.leave_type_code);
    if (balance.balance_rule === 'SICK_TIERS') {
      let spent = requests.filter((r) => r.status === 'APPROVED' || r.status === 'PENDING').reduce((n, r) => n + x100(r), 0);
      const tiers_left = (leaveType.pay_tiers ?? []).map((tier) => {
        const fromThis = Math.min(spent, tier.days * 100);
        spent -= fromThis;
        return { days: tier.days, pay_bp: tier.pay_bp, left_x100: tier.days * 100 - fromThis };
      });
      return { ...balance, tiers_left };
    }
    if (balance.balance_rule !== 'ACCRUAL' || asOf < employee.hire_date) return balance;
    const next = nextServiceYearStart(employee.hire_date, asOf);
    const lastYearStart = `${String(Number(next.slice(0, 4)) - 1).padStart(4, '0')}${next.slice(4)}`;
    const yearStart = lastYearStart < employee.hire_date ? employee.hire_date : lastYearStart;
    const yearLastDay = addDays(next, -1);
    const approved = requests.filter((r) => r.status === 'APPROVED');
    const days = (list: LeaveRequest[]) => list.reduce((n, r) => n + x100(r), 0);
    const taken = days(approved.filter((r) => r.start_date >= yearStart && r.start_date <= asOf));
    const booked = days(approved.filter((r) => r.start_date > asOf));
    const bookedNextYear = days(approved.filter((r) => r.start_date >= next));
    const pendingThisYear = days(requests.filter((r) => r.status === 'PENDING' && r.start_date < next));
    const earned = accruedX100(employee.hire_date, asOf, leaveType) - accruedX100(employee.hire_date, yearStart, leaveType);
    const opening = balance.available_x100 - earned + taken + booked + balance.pending_x100;
    const projected =
      opening +
      accruedX100(employee.hire_date, yearLastDay, leaveType) -
      accruedX100(employee.hire_date, yearStart, leaveType) -
      taken -
      (booked - bookedNextYear) -
      pendingThisYear;
    return {
      ...balance,
      breakdown: {
        year_start: yearStart,
        year_last_day: yearLastDay,
        opening_x100: opening,
        earned_x100: earned,
        taken_x100: taken,
        booked_x100: booked,
        booked_next_year_x100: bookedNextYear,
        projected_year_end_x100: projected,
        projected_lapse_x100: Math.max(0, projected - MOCK_CARRY_CAP_DAYS * 100),
      },
    };
  });
}

/** T-0221: an approved leave the caller may take back, or the server's refusal. */
function toTakeBack(db: LeaveDb, id: unknown): LeaveRequest {
  const found = db.requests.find((r) => r.id === id);
  if (!found) throw new MockError(404, 'NOT_FOUND');
  syncStatus(db, found);
  if (found.employee_id === db.me) throw invalid('leave_request_id', 'OWN_LEAVE');
  return found;
}

export const conflict = (field: string, code: string) => new MockError(409, 'CONFLICT', [{ field, code }]);

const runsWith = (db: LeaveDb, request: LeaveRequest) =>
  db.payRuns.filter((run) => run.period_start <= request.end_date && run.period_end >= request.start_date);

function mustBeCounted(db: LeaveDb, request: LeaveRequest) {
  // A masked request (`private`, T-0247) names no type of the list.
  const rule = db.types.find((t) => t.code === request.leave_type_code)?.balance_rule;
  if (rule === 'ACCRUAL' && db.uncounted.has(request.id)) throw conflict('balance', 'DAYS_NOT_COUNTED');
}

const PAPER_OWNER = 'leave_request_paper';

/** What everyone who sees the request is told of its paper; left out without one. */
function withPaper(db: LeaveDb, request: LeaveRequest): LeaveRequest {
  const states = (db.files?.files ?? [])
    .filter(({ record }) => record.owner_type === PAPER_OWNER && record.owner_id === request.id)
    .map(({ record }) => record.status);
  const has = (...some: string[]) => states.some((state) => some.includes(state));
  const paper = has('QUARANTINED') ? 'BEING_CHECKED' : has('CLEAN') ? 'ATTACHED' : has('INFECTED', 'SCAN_FAILED') ? 'UNUSABLE' : null;
  return paper ? { ...request, paper } : request;
}

/** Who opens, adds and removes papers: the employee only adds, HR also removes, a manager gets 403. */
function linkPapers(db: LeaveDb, files: FilesDb) {
  files.modules[PAPER_OWNER] = (ownerId, action) => {
    const request = db.requests.find((one) => one.id === ownerId);
    if (!request) return { status: 404 };
    if (request.employee_id !== db.me && !db.opensPapers) return { status: 403 };
    if (action === 'open' || action === 'check') return null;
    if (action === 'remove' && !db.opensPapers) return { status: 403 };
    syncStatus(db, request);
    return request.status === 'PENDING' || request.status === 'APPROVED' ? null : { status: 409, field: 'leave_request_id', code: 'REQUEST_CLOSED' };
  };
}

/** Months of service on `day` (whole months from the hire date). */
function serviceMonths(hire: string, day: string): number {
  const [hy, hm, hd] = hire.split('-').map(Number) as [number, number, number];
  const [y, m, d] = day.split('-').map(Number) as [number, number, number];
  return (y - hy) * 12 + (m - hm) - (d < hd ? 1 : 0);
}

/** Who may ask for a company type (R11). The mock reads `include`, `exclude` and `min_service_months` only. */
function admits(db: LeaveDb, leaveType: LeaveType, person: Employee): boolean {
  const audience = leaveType.audience;
  if (!audience) return true;
  if (audience.exclude?.includes(person.id)) return false;
  if (audience.include?.includes(person.id)) return true;
  return !audience.min_service_months || serviceMonths(person.hire_date, db.today) >= audience.min_service_months;
}

/** T-0254 S1: the start dates a request of the type may take today (backend `window::of`); null = no limit. */
export function startWindow(db: LeaveDb, leaveType: LeaveType): { earliest: string | null; latest: string | null } {
  const days = (own: number | null | undefined, company: number | undefined) => {
    const value = own ?? company ?? -1;
    return value < 0 ? null : value;
  };
  const past = days(leaveType.request_max_past_days, db.requestWindow?.past);
  const future = days(leaveType.request_max_future_days, db.requestWindow?.future);
  return { earliest: past === null ? null : addDays(db.today, -past), latest: future === null ? null : addDays(db.today, future) };
}

/** The window check of a submit: 400 with the range, or the reason of a holder of `leave.request.outside_window`. */
function checkWindow(db: LeaveDb, leaveType: LeaveType, start: string, reason: string | null | undefined): string | null {
  const { earliest, latest } = startWindow(db, leaveType);
  const miss = earliest && start < earliest ? 'BEFORE_REQUEST_WINDOW' : latest && start > latest ? 'AFTER_REQUEST_WINDOW' : null;
  if (!miss) return null;
  if (!db.outsideWindow) throw invalid('start_date', miss);
  const given = reason?.trim();
  if (!given) throw invalid('outside_window_reason', 'REQUIRED');
  return given;
}

/** The types the signed-in employee may ask for himself (`GET /v1/leave/me` `requestable_types`). */
function requestableOf(db: LeaveDb) {
  const person = db.employees.find((e) => e.id === db.me);
  if (!person) return [];
  return [...new Set(db.types.map((t) => t.code))]
    .map((code) => findType(db, code))
    .filter(
      (t) =>
        t.effective_from <= db.today &&
        t.enabled &&
        t.self_service !== false &&
        (!t.gender || t.gender === person.gender) &&
        daysBetween(person.hire_date, db.today) >= t.min_service_days &&
        admits(db, t, person),
    )
    .map((t) => {
      const { earliest, latest } = startWindow(db, t);
      return {
        code: t.code,
        name_ar: t.name_ar,
        name_en: t.name_en,
        event_rule: t.event_rule ?? 'NONE',
        day_count: t.day_count,
        law_ref: t.law_ref ?? null,
        earliest_start_date: earliest,
        latest_start_date: latest,
        // T-0253: the company switch and the type's own, together.
        half_day: !!db.halfDay && t.half_day_allowed === true,
      };
    });
}

/** The event date rules (backend `events::check_dates`). */
function checkEvent(leaveType: LeaveType, event: string | null | undefined, start: string, end: string) {
  const rule = leaveType.event_rule ?? 'NONE';
  if (!event) {
    if (rule === 'REQUIRED') throw invalid('event_date', 'REQUIRED');
    return;
  }
  if (daysBetween(start, event) > 366) throw invalid('event_date', 'OUT_OF_RANGE');
  const code = leaveType.code.toLowerCase();
  if (rule === 'REQUIRED') {
    if (code === 'maternity') {
      if (daysBetween(start, event) > 28) throw invalid('start_date', 'TOO_EARLY');
    } else if (code === 'iddah' || code === 'iddah_short') {
      if (start !== event) throw invalid('start_date', 'NOT_EVENT_DATE');
    } else if (start < event) throw invalid('start_date', 'BEFORE_EVENT');
  }
  const window = leaveType.event_window_days;
  if (typeof window === 'number' && daysBetween(event, end) >= window) throw invalid('end_date', 'OUTSIDE_EVENT_WINDOW');
}

/** R10: at most `max_days_per_year` counted days of the code per calendar year, PENDING and APPROVED together. */
function checkYearlyLimit(db: LeaveDb, employee: string, leaveType: LeaveType, start: string, end: string) {
  const limit = leaveType.max_days_per_year;
  if (typeof limit !== 'number') return;
  const held = db.requests.filter(
    (r) => r.employee_id === employee && r.leave_type_code === leaveType.code && (r.status === 'PENDING' || r.status === 'APPROVED'),
  );
  for (let year = Number(start.slice(0, 4)); year <= Number(end.slice(0, 4)); year += 1) {
    const first = `${year}-01-01`;
    const last = `${year}-12-31`;
    const inYear = (from: string, to: string) =>
      from > last || to < first ? 0 : countDays(db, leaveType, from < first ? first : from, to > last ? last : to, employee).days;
    const taken = held.reduce((n, r) => n + inYear(r.start_date, r.end_date), 0);
    if (taken + inYear(start, end) > limit) throw invalid('end_date', 'ABOVE_YEARLY_LIMIT');
  }
}

function create(db: LeaveDb, employee: string, input: LeaveRequestInput, requester: string, check = true): LeaveRequest {
  const person = db.employees.find((e) => e.id === employee);
  if (!person) throw new MockError(404, 'NOT_FOUND');
  const leaveType = findType(db, input.leave_type_code);
  if (input.end_date < input.start_date) throw invalid('end_date', 'BEFORE_START_DATE');
  const part = input.day_part ?? null;
  if (part && input.start_date !== input.end_date) throw invalid('day_part', 'NOT_ONE_DAY');
  const count = countDays(db, leaveType, input.start_date, input.end_date, employee);
  // T-0253: a half day takes 50 hundredths; `days` stays the counted date (1).
  const amount = part ? 50 : count.days * 100;
  let half: HalfDay | null = null;
  const reason = input.outside_window_reason?.trim();
  if (reason && [...reason].length > 500) throw invalid('outside_window_reason', 'TOO_LONG');
  let windowReason: string | null = null;
  if (check) {
    const onBehalf = !!input.employee_id && input.employee_id !== db.me;
    // s592-6: a private type on behalf of an employee outside the caller's paper circle: one 403, before every rule.
    if (onBehalf && leaveType.private && !db.opensPapers) throw new MockError(403, 'FORBIDDEN');
    if (!admits(db, leaveType, person)) throw invalid('leave_type_code', 'NOT_ELIGIBLE');
    if (person.status !== 'ACTIVE') throw invalid('employee_id', 'INACTIVE');
    if (input.start_date < person.hire_date) throw invalid('start_date', 'BEFORE_HIRE_DATE');
    if (leaveType.gender && leaveType.gender !== person.gender) throw invalid('leave_type_code', 'NOT_ELIGIBLE');
    if (!onBehalf && leaveType.self_service === false) throw invalid('leave_type_code', 'HR_ONLY');
    if (!onBehalf && leaveType.min_notice_days && input.start_date < addDays(db.today, leaveType.min_notice_days)) {
      throw invalid('start_date', 'NOTICE_TOO_SHORT');
    }
    windowReason = checkWindow(db, leaveType, input.start_date, reason);
    checkEvent(leaveType, input.event_date, input.start_date, input.end_date);
    if (count.days === 0) throw invalid('end_date', 'NO_LEAVE_DAYS');
    if (leaveType.min_days && count.days < leaveType.min_days) throw invalid('end_date', 'BELOW_MIN_DAYS');
    if (leaveType.max_days && count.days > leaveType.max_days) throw invalid('end_date', 'ABOVE_MAX_DAYS');
    checkYearlyLimit(db, employee, leaveType, input.start_date, input.end_date);
    if (part) half = halfDayOf(db, leaveType, employee, input.start_date, part, count.working_days);
    const mine = db.requests.filter((r) => r.employee_id === employee && (r.status === 'PENDING' || r.status === 'APPROVED'));
    // The other half of the same day is a second request (two halves = one day); the same half, or a whole-day leave, overlaps.
    const otherHalf = (r: LeaveRequest) => !!part && !!r.half_day && r.half_day.day_part !== part;
    if (mine.some((r) => r.start_date <= input.end_date && r.end_date >= input.start_date && !otherHalf(r))) throw invalid('start_date', 'OVERLAPS');
    if (leaveType.once_per_employment && mine.some((r) => r.leave_type_code === leaveType.code)) {
      throw invalid('leave_type_code', 'ALREADY_TAKEN');
    }
    if (leaveType.balance_rule === 'ACCRUAL') {
      // T-0252 S2: earned up to the last day, or the whole service year of the last day with FULL_YEAR.
      const accrueTo = db.annualAvailability === 'FULL_YEAR' ? nextServiceYearStart(person.hire_date, input.end_date) : input.end_date;
      const balance = balancesOf(db, person, accrueTo).find((b) => b.leave_type_code === leaveType.code);
      if (balance && amount > balance.available_x100) throw invalid('leave_type_code', 'INSUFFICIENT_BALANCE');
    }
  } else if (part) {
    // Seeded: the half as the shift cuts it, without the switches.
    const window = halfWindow(db, employee, input.start_date, part);
    half = typeof window === 'string' ? null : window;
  }
  const papers = input.paper_file_ids ?? [];
  const after = leaveType.paper_after_days;
  if (check && typeof after === 'number' && count.days > after && papers.length === 0) throw invalid('paper_file_ids', 'REQUIRED');
  db.seq += 1;
  const id = uuid('70000000', db.seq);
  if (db.files && papers.length > 0) {
    const refused = takeFiles(db.files, PAPER_OWNER, id, papers);
    if (refused.length > 0) throw invalid(`paper_file_ids[${papers.indexOf(refused[0]!.id)}]`, refused[0]!.code);
  }
  let approvalId: string | null = null;
  if (db.approvals) {
    const approval = submitMockRequest(
      db.approvals,
      requester,
      {
        request_type_code: LEAVE_APPROVAL_TYPE_CODE,
        subject_ref: employee,
        entity_ref: id,
        facts: asApiObject({ leave_type_code: leaveType.code, days: count.days, ...(part ? { day_part: part } : {}) }),
      },
      `${db.today}T08:00:00Z`,
    );
    approvalId = approval.id;
  }
  const request: LeaveRequest = {
    id,
    employee_id: employee,
    leave_type_id: leaveType.id,
    leave_type_code: leaveType.code,
    start_date: input.start_date,
    end_date: input.end_date,
    days: count.days,
    days_x100: amount,
    // Left out for a request of whole days, like the server.
    ...(half ? { half_day: half } : {}),
    pay_breakdown:
      leaveType.balance_rule === 'SICK_TIERS'
        ? [{ days: count.days, pay_bp: 10000 }]
        : [{ days: count.days, pay_bp: leaveType.pay_bp }],
    status: 'PENDING',
    approval_request_id: approvalId,
    requested_by_membership_id: requester,
    note: input.note ?? null,
    event_date: input.event_date ?? null,
    decided_at: null,
    created_at: `${db.today}T08:00:00.000Z`,
  };
  db.requests.push(request);
  if (windowReason) (db.windowReasons ??= new Map()).set(id, windowReason);
  return request;
}

/**
 * T-0247: request `id` as a reader outside its circle sees a private type (Iddah, dialysis…): code `private`, the nil
 * type id, no note, no event date; its approval facts say `private` as the server writes them at submit.
 */
export function maskLeave(db: LeaveDb, id: string): LeaveRequest {
  const request = db.requests.find((r) => r.id === id);
  if (!request) throw new Error(`no leave request ${id}`);
  Object.assign(request, { leave_type_code: 'private', leave_type_id: '00000000-0000-0000-0000-000000000000', note: null, event_date: null });
  const approval = db.approvals?.requests.find((r) => r.id === request.approval_request_id);
  if (approval) approval.facts = asApiObject({ leave_type_code: 'private', days: request.days });
  return request;
}

// --- team calendar (T-0254 S5) -------------------------------------------------------------------

/** Longest range of one calendar read, first and last day included (`leave::team_calendar::MAX_RANGE_DAYS`). */
const CALENDAR_MAX_RANGE_DAYS = 62;
const NIL_ID = '00000000-0000-0000-0000-000000000000';

/** The employees whose leave the caller reads on the calendar; null = the whole company. */
function calendarReach(db: LeaveDb): Set<string> | null {
  const reach = db.calendarReach ?? 'COMPANY';
  if (reach === 'COMPANY') return null;
  const team = reach === 'TEAM' && db.me ? db.employees.filter((e) => e.manager_id === db.me).map((e) => e.id) : [];
  return new Set(db.me ? [db.me, ...team] : team);
}

/** The dates a request counts, as the server keeps them at submit: the days this mock's `countDays` counts. */
function countedDates(db: LeaveDb, request: LeaveRequest): string[] {
  const version = db.types.find((one) => one.id === request.leave_type_id) ?? db.types.find((one) => one.code === request.leave_type_code);
  const span = Array.from({ length: daysBetween(request.start_date, request.end_date) + 1 }, (_, i) => addDays(request.start_date, i));
  if (version?.day_count !== 'WORKING') return span;
  return span.filter((date) => !WEEKEND.includes(dayOfWeek(date)) && !holidayOn(db, date, request.employee_id));
}

/**
 * One request as the calendar sends it. A private type outside its circle (anyone but the employee herself and the
 * holders of `leave.paper.open`), or a request already masked (`maskLeave`), reads `private` / "إجازة" / "Leave":
 * nothing of the type follows it. No note, event date, paper, pay or balance.
 */
function calendarEntry(db: LeaveDb, request: LeaveRequest): LeaveCalendarEntry {
  const person = db.employees.find((e) => e.id === request.employee_id);
  if (!person) throw new MockError(500, 'INTERNAL');
  const isPrivate = db.types.some((one) => one.code === request.leave_type_code && one.private);
  const masked = request.leave_type_id === NIL_ID || (isPrivate && !db.opensPapers && request.employee_id !== db.me);
  const version = db.types.find((one) => one.id === request.leave_type_id) ?? db.types.find((one) => one.code === request.leave_type_code);
  if (!masked && !version) throw new MockError(500, 'INTERNAL');
  return {
    request_id: request.id,
    employee: { id: person.id, employee_code: person.employee_code, full_name_ar: person.full_name_ar, full_name_en: person.full_name_en ?? '' },
    leave_type_code: masked ? 'private' : request.leave_type_code,
    leave_type_name_ar: masked || !version ? 'إجازة' : version.name_ar,
    leave_type_name_en: masked || !version ? 'Leave' : version.name_en,
    start_date: request.start_date,
    end_date: request.end_date,
    ...(db.withoutCountedDates?.has(request.id) ? {} : { counted_dates: countedDates(db, request) }),
    ...(request.half_day ? { half_day: request.half_day } : {}),
    days_x100: x100(request),
    status: request.status,
  };
}

/**
 * `GET /v1/leave/calendar` like `leave::team_calendar::list`: page values, then the range (400 `to` BEFORE_FROM /
 * RANGE_TOO_LONG), then the cursor, then the permission; the pending and approved requests that touch the range, of
 * the caller's reach and his own, earliest start first, the cursor = the last start date and request id.
 */
function calendarPage(db: LeaveDb, url: URL) {
  const rawLimit = url.searchParams.get('limit');
  const limit = rawLimit === null ? 50 : Number(rawLimit);
  if (!Number.isInteger(limit) || limit < 1 || limit > 200) throw invalid('limit', 'OUT_OF_RANGE');
  const cursor = url.searchParams.get('cursor') || null;
  if (cursor && !/^[A-Za-z0-9_-]{1,512}$/.test(cursor)) throw invalid('cursor', 'INVALID_VALUE');
  const from = url.searchParams.get('from') ?? '';
  const to = url.searchParams.get('to') ?? '';
  if (!isCivilDate(from)) throw invalid('from', 'INVALID_VALUE');
  if (!isCivilDate(to)) throw invalid('to', 'INVALID_VALUE');
  if (to < from) throw invalid('to', 'BEFORE_FROM');
  if (daysBetween(from, to) >= CALENDAR_MAX_RANGE_DAYS) throw invalid('to', 'RANGE_TOO_LONG');
  let after: [string, string] | null = null;
  if (cursor) {
    const [date = '', id = ''] = cursor.split('_');
    if (!isCivilDate(date) || !/^[0-9a-f]{32}$/i.test(id) || cursor.split('_').length !== 2) throw invalid('cursor', 'INVALID_VALUE');
    after = [date, id.toLowerCase()];
  }
  if (db.calendarReach === 'NONE') throw new MockError(403, 'FORBIDDEN');
  const reach = calendarReach(db);
  const plain = (id: string) => id.replaceAll('-', '').toLowerCase();
  db.requests.forEach((r) => syncStatus(db, r));
  const found = db.requests
    .filter((r) => (r.status === 'PENDING' || r.status === 'APPROVED') && r.start_date <= to && r.end_date >= from && (!reach || reach.has(r.employee_id)))
    .sort((a, b) => a.start_date.localeCompare(b.start_date) || plain(a.id).localeCompare(plain(b.id)))
    .filter((r) => !after || r.start_date > after[0] || (r.start_date === after[0] && plain(r.id) > after[1]));
  const items = found.slice(0, limit);
  const last = items[items.length - 1];
  const has_more = found.length > limit && !!last;
  return {
    items: items.map((r) => calendarEntry(db, r)),
    page: { has_more, next_cursor: has_more ? `${last.start_date}_${plain(last.id)}` : null },
  };
}

/** -1 to 3650 for the type's own request window (T-0254 S1); omitted / null pass. */
function windowProblems(body: { request_max_past_days?: number | null; request_max_future_days?: number | null }) {
  return (['request_max_past_days', 'request_max_future_days'] as const)
    .filter((field) => typeof body[field] === 'number' && (body[field]! < -1 || body[field]! > 3650))
    .map((field) => ({ field, code: 'OUT_OF_RANGE' }));
}

// --- handlers ------------------------------------------------------------------------------------

/** A holiday input checked like the server's `Clean::of` (places are not looked up in this mock). */
function holidayFrom(id: string, body: HolidayInput, status: HolidayStatus): Holiday {
  const problems: Array<{ field: string; code: string }> = [];
  if (!/^[A-Z][A-Z0-9_]{0,40}$/.test(body.code)) problems.push({ field: 'code', code: 'INVALID_FORMAT' });
  for (const field of ['name_ar', 'name_en'] as const) {
    const length = [...body[field].trim()].length;
    if (length < 1 || length > 100) problems.push({ field, code: 'INVALID_VALUE' });
  }
  const end = body.end_date ?? body.holiday_date;
  if (end < body.holiday_date) problems.push({ field: 'end_date', code: 'BEFORE_START_DATE' });
  else if (daysBetween(body.holiday_date, end) >= 60) problems.push({ field: 'end_date', code: 'SPAN_TOO_LONG' });
  const description = body.description?.trim() || null;
  if (description && [...description].length > 500) problems.push({ field: 'description', code: 'TOO_LONG' });
  const lists = { work_location_ids: body.work_location_ids ?? [], area_ids: body.area_ids ?? [], org_unit_ids: body.org_unit_ids ?? [] };
  for (const [field, ids] of Object.entries(lists)) if (ids.length > 200) problems.push({ field, code: 'TOO_MANY' });
  const named = Object.values(lists).some((ids) => ids.length > 0);
  if (body.applies_to === 'COMPANY' && named) problems.push({ field: 'applies_to', code: 'PLACES_WITH_COMPANY' });
  if (body.applies_to === 'CHOSEN' && !named) problems.push({ field: 'applies_to', code: 'NOTHING_CHOSEN' });
  if (problems.length > 0) throw new MockError(400, 'VALIDATION_FAILED', problems);
  return {
    id,
    holiday_date: body.holiday_date,
    end_date: end,
    code: body.code,
    name_ar: body.name_ar.trim(),
    name_en: body.name_en.trim(),
    description,
    status,
    applies_to: body.applies_to ?? (named ? 'CHOSEN' : 'COMPANY'),
    ...lists,
    extends_probation: body.extends_probation ?? false,
  };
}

/** The days every PENDING / APPROVED request counts now, before a holiday write. */
function snapshotDays(db: LeaveDb): Map<string, number> {
  const days = new Map<string, number>();
  for (const r of db.requests) {
    if (r.status !== 'PENDING' && r.status !== 'APPROVED') continue;
    const leaveType = db.types.find((t) => t.code === r.leave_type_code);
    if (leaveType?.day_count === 'WORKING') days.set(r.id, r.days);
  }
  return days;
}

/** Like the server's `recount`: PENDING working-day requests follow the holidays after the change (0 days = left and told); APPROVED ones are only listed. */
function recount(db: LeaveDb, before: Map<string, number>): Omit<HolidayEdit, 'holiday'> {
  const effects: Omit<HolidayEdit, 'holiday'> = { recounted: [], approved: [], pending_without_days: [] };
  for (const r of db.requests) {
    const was = before.get(r.id);
    if (was === undefined) continue;
    const now = countDays(db, findType(db, r.leave_type_code), r.start_date, r.end_date, r.employee_id).days;
    if (now === was) continue;
    const touched: HolidayTouchedLeave = {
      request_id: r.id,
      employee_id: r.employee_id,
      leave_type_code: r.leave_type_code,
      status: r.status,
      start_date: r.start_date,
      end_date: r.end_date,
      days_before: was,
      days_after: now,
    };
    if (r.status === 'APPROVED') effects.approved.push(touched);
    else if (now === 0) effects.pending_without_days.push(touched);
    else {
      r.days = now;
      if (!r.half_day) r.days_x100 = now * 100;
      effects.recounted.push(touched);
    }
  }
  return effects;
}

function errorBody(status: number, code: string, details: Array<{ field: string; code: string }> = []) {
  return HttpResponse.json({ error: { code, message: code, request_id: '0b8e6f5c-1d2a-4c3b-9e8f-7a6b5c4d3e2f', details } }, { status });
}

export async function guard(run: () => Response | Promise<Response>): Promise<Response> {
  try {
    return await run();
  } catch (error) {
    if (error instanceof MockError) return errorBody(error.status, error.code, error.details);
    throw error;
  }
}

export function createLeaveHandlers(db: LeaveDb = createLeaveDb()): RequestHandler[] {
  const employee = (id: string | readonly string[] | undefined) => {
    const found = db.employees.find((e) => e.id === id);
    if (!found) throw new MockError(404, 'NOT_FOUND');
    return found;
  };
  return [
    ...createLeaveChangeHandlers(db),
    http.get('*/v1/leave/me', () => HttpResponse.json({ employee_id: db.me, requestable_types: requestableOf(db) })),
    http.get('*/v1/leave/types', () => {
      const codes = [...new Set(db.types.map((t) => t.code))];
      return HttpResponse.json({ items: codes.map((code) => ({ ...findType(db, code), paper_choice_open: !!db.asksPaper && code === 'SICK' && typeof findType(db, code).paper_after_days !== 'number' })) });
    }),
    http.post('*/v1/leave/types', ({ request }) =>
      guard(async () => {
        const body = (await request.json()) as LeaveTypeCreateInput;
        const problems = [
          ...(/^co_[a-z0-9_]{1,27}$/.test(body.code) ? [] : [{ field: 'code', code: 'INVALID_VALUE' }]),
          ...(body.pay_bp === 0 || body.pay_bp === 10000 ? [] : [{ field: 'pay_bp', code: 'INVALID_VALUE' }]),
        ];
        problems.push(...windowProblems(body));
        // T-0253: a company type may allow half days without an event date and paid in full.
        if (body.half_day_allowed) {
          if (body.event_rule !== 'NONE') problems.push({ field: 'half_day_allowed', code: 'NOT_ALLOWED' });
          else if (body.pay_bp !== 10000) problems.push({ field: 'half_day_allowed', code: 'NEEDS_FULL_PAY' });
        }
        if (problems.length > 0) throw new MockError(400, 'VALIDATION_FAILED', problems);
        if (db.types.some((t) => t.code === body.code)) throw conflict('code', 'DUPLICATE');
        db.seq += 1;
        const created = type(body.code, body.name_ar, body.name_en, {
          id: uuid('50000000', 2000 + db.seq),
          origin: 'COMPANY',
          effective_from: body.effective_from,
          day_count: body.day_count,
          pay_bp: body.pay_bp,
          max_days: body.max_days ?? null,
          max_days_per_year: body.max_days_per_year ?? null,
          once_per_employment: body.once_per_employment,
          min_service_days: body.min_service_days,
          event_rule: body.event_rule,
          paper_after_days: body.paper_after_days ?? null,
          private: body.private,
          self_service: body.self_service,
          audience: narrowAudience(body.audience),
          request_max_past_days: body.request_max_past_days ?? null,
          request_max_future_days: body.request_max_future_days ?? null,
          half_day_allowed: body.half_day_allowed ?? false,
        });
        db.types.push(created);
        return HttpResponse.json(created, { status: 201 });
      }),
    ),
    http.post('*/v1/leave/types/:code/versions', ({ request, params }) =>
      guard(async () => {
        const current = findType(db, String(params.code));
        const body = (await request.json()) as LeaveTypeVersionInput;
        if (body.effective_from <= current.effective_from) throw invalid('effective_from', 'OUT_OF_RANGE');
        if (current.origin !== 'COMPANY' && body.audience) throw invalid('audience', 'NOT_ALLOWED');
        const windowRefused = windowProblems(body);
        if (windowRefused.length > 0) throw new MockError(400, 'VALIDATION_FAILED', windowRefused);
        db.seq += 1;
        const created: LeaveType = {
          ...current,
          ...body,
          id: uuid('50000000', 1000 + db.seq),
          code: current.code,
          annual_days: body.annual_days ?? null,
          annual_days_after: body.annual_days_after ?? null,
          threshold_years: body.threshold_years ?? null,
          pay_tiers: body.pay_tiers ?? null,
          min_days: body.min_days ?? null,
          max_days: body.max_days ?? null,
          gender: body.gender ?? null,
          paper_after_days: body.paper_after_days ?? null,
          audience: body.audience === undefined ? (current.audience ?? null) : narrowAudience(body.audience),
          // Omitted = as the version before.
          half_day_allowed: body.half_day_allowed ?? current.half_day_allowed ?? false,
        };
        const halfProblem = halfDayTypeProblem(created);
        if (halfProblem) throw invalid('half_day_allowed', halfProblem);
        const below = current.floor ? belowFloor(current.floor, created) : [];
        if (below.length > 0) throw new MockError(400, 'VALIDATION_FAILED', below.map((field) => ({ field, code: 'BELOW_STATUTORY_MINIMUM' })));
        db.types.push(created);
        return HttpResponse.json(created, { status: 201 });
      }),
    ),
    http.get('*/v1/leave/employees/:id/balances', ({ params, request }) =>
      guard(() => {
        const person = employee(params.id);
        const asOf = new URL(request.url).searchParams.get('as_of') ?? db.today;
        return HttpResponse.json({ employee_id: person.id, as_of: asOf, items: withBalanceDetail(db, person, balancesOf(db, person, asOf), asOf) });
      }),
    ),
    http.post('*/v1/leave/employees/:id/balance-adjustments', ({ params, request }) =>
      guard(async () => {
        const person = employee(params.id);
        const body = (await request.json()) as BalanceAdjustmentInput;
        if (findType(db, body.leave_type_code).balance_rule !== 'ACCRUAL') throw invalid('leave_type_code', 'NOT_ADJUSTABLE');
        if (body.days_x100 === 0 || Math.abs(body.days_x100) > 36600) throw invalid('days_x100', 'OUT_OF_RANGE');
        db.adjustments.push({ employee_id: person.id, leave_type_code: body.leave_type_code, days_x100: body.days_x100 });
        return HttpResponse.json(balancesOf(db, person).find((b) => b.leave_type_code === body.leave_type_code));
      }),
    ),
    http.get('*/v1/leave/day-count', ({ request }) =>
      guard(() => {
        const url = new URL(request.url);
        const leaveType = findType(db, url.searchParams.get('leave_type_code') ?? '');
        const start = url.searchParams.get('start_date') ?? '';
        const end = url.searchParams.get('end_date') ?? '';
        if (end < start) throw invalid('end_date', 'BEFORE_START_DATE');
        const asked = url.searchParams.get('day_part');
        const part: DayPart | null = asked === 'FIRST_HALF' || asked === 'SECOND_HALF' ? asked : null;
        if (part && start !== end) throw invalid('day_part', 'NOT_ONE_DAY');
        const counted = countDays(db, leaveType, start, end, url.searchParams.get('employee_id') ?? db.me ?? undefined);
        // T-0253: asked as a half day, the half's clock times or the 400 a submit would give.
        const half = part ? halfDayOf(db, leaveType, url.searchParams.get('employee_id') ?? db.me ?? undefined, start, part, counted.working_days) : null;
        const after = leaveType.paper_after_days;
        // T-0252 (u666-6): an ACCRUAL type also gives the balance a request for these dates is checked against, by the
        // same rule as the submit check (pending requests already taken off); the employee is the caller's own if omitted.
        const person = db.employees.find((e) => e.id === (url.searchParams.get('employee_id') ?? db.me));
        const availability = db.annualAvailability ?? 'ACCRUED';
        const balance =
          leaveType.balance_rule === 'ACCRUAL' && person && end >= start
            ? balancesOf(db, person, availability === 'FULL_YEAR' ? nextServiceYearStart(person.hire_date, end) : end).find(
                (b) => b.leave_type_code === leaveType.code,
              )
            : undefined;
        return HttpResponse.json({
          leave_type_code: leaveType.code,
          day_count: leaveType.day_count,
          ...counted,
          days_x100: half ? 50 : counted.days * 100,
          ...(half ? { half_day: half } : {}),
          paper_required: typeof after === 'number' && counted.days > after,
          ...(balance ? { available_x100: balance.available_x100, availability } : {}),
        });
      }),
    ),
    http.get('*/v1/leave/calendar', ({ request }) => guard(() => HttpResponse.json(calendarPage(db, new URL(request.url))))),
    http.get('*/v1/leave/requests', ({ request }) => {
      const url = new URL(request.url);
      db.requests.forEach((r) => syncStatus(db, r));
      const employeeFilter = url.searchParams.get('employee_id');
      const status = url.searchParams.get('status');
      const items = db.requests
        .filter((r) => (!employeeFilter || r.employee_id === employeeFilter) && (!status || r.status === status))
        .sort((a, b) => (a.start_date < b.start_date ? 1 : -1));
      const limit = Math.min(Number(url.searchParams.get('limit') ?? 50) || 50, 200);
      const offset = Number(url.searchParams.get('cursor') ?? 0) || 0;
      const has_more = offset + limit < items.length;
      return HttpResponse.json({ items: items.slice(offset, offset + limit).map((r) => withChanges(db, withPaper(db, r))), page: { has_more, next_cursor: has_more ? String(offset + limit) : null } });
    }),
    http.get('*/v1/leave/requests/:id', ({ params }) => {
      const found = db.requests.find((r) => r.id === params.id);
      if (!found) return errorBody(404, 'NOT_FOUND');
      syncStatus(db, found);
      return HttpResponse.json(withChanges(db, withPaper(db, found)));
    }),
    http.get('*/v1/leave/requests/:id/cancellation', ({ params }) =>
      guard(() => {
        const found = toTakeBack(db, params.id);
        if (found.status !== 'APPROVED') throw conflict('status', 'NOT_APPROVED');
        mustBeCounted(db, found);
        const available = () => balancesOf(db, employee(found.employee_id)).find((b) => b.leave_type_code === found.leave_type_code)?.available_x100;
        const before = available();
        found.status = 'CANCELLED';
        const after = available();
        found.status = 'APPROVED';
        const runs = runsWith(db, found);
        const preview: LeaveCancellationPreview = {
          leave_request_id: found.id,
          employee_id: found.employee_id,
          leave_type_code: found.leave_type_code,
          start_date: found.start_date,
          end_date: found.end_date,
          days: found.days,
          days_x100: x100(found),
          balance: before === undefined || after === undefined ? null : { as_of: db.today, available_before_x100: before, available_after_x100: after },
          pay_runs: runs,
          refusal: runs.some((run) => run.status === 'LOCKED') ? 'PAYROLL_LOCKED' : null,
        };
        return HttpResponse.json(preview);
      }),
    ),
    http.post('*/v1/leave/requests/:id/cancellation', ({ params, request }) =>
      guard(async () => {
        const reason = ((await request.json()) as { reason: string }).reason.trim();
        const length = [...reason].length;
        if (length < 10 || length > 300) throw invalid('reason', 'LENGTH');
        const found = toTakeBack(db, params.id);
        if (found.cancellation) return HttpResponse.json(found);
        if (found.status !== 'APPROVED') throw conflict('status', 'NOT_APPROVED');
        if (db.payrollBusy) throw conflict('month', 'PAYROLL_BUSY');
        if (runsWith(db, found).some((run) => run.status === 'LOCKED')) throw conflict('pay_run', 'PAYROLL_LOCKED');
        mustBeCounted(db, found);
        found.status = 'CANCELLED';
        found.cancellation = { cancelled_at: `${db.today}T09:30:00Z`, cancelled_by_membership_id: MOCK_ME, reason };
        return HttpResponse.json(found);
      }),
    ),
    http.post('*/v1/leave/requests', ({ request }) =>
      guard(async () => {
        const body = (await request.json()) as LeaveRequestInput;
        const target = body.employee_id ?? db.me;
        if (!target) throw invalid('employee_id', 'NOT_LINKED');
        return HttpResponse.json(withPaper(db, create(db, target, body, MOCK_ME)), { status: 201 });
      }),
    ),
    http.get('*/v1/leave/holidays', ({ request }) => {
      const year = new URL(request.url).searchParams.get('year') ?? '';
      const touchesYear = (h: Holiday) => h.holiday_date <= `${year}-12-31` && (h.end_date ?? h.holiday_date) >= `${year}-01-01`;
      return HttpResponse.json({
        items: db.holidays.filter(touchesYear).sort((a, b) => (a.holiday_date < b.holiday_date ? -1 : 1)),
      });
    }),
    http.post('*/v1/leave/holidays', ({ request }) =>
      guard(async () => {
        const created = holidayFrom(uuid('60000000', 100 + db.seq + 1), (await request.json()) as HolidayInput, 'CONFIRMED');
        if (db.holidays.some((h) => h.holiday_date === created.holiday_date && h.code === created.code)) throw conflict('holiday_date', 'DUPLICATE');
        db.seq += 1;
        const before = snapshotDays(db);
        db.holidays.push(created);
        recount(db, before);
        return HttpResponse.json(created, { status: 201 });
      }),
    ),
    http.put('*/v1/leave/holidays/:id', ({ request, params }) =>
      guard(async () => {
        const index = db.holidays.findIndex((h) => h.id === params.id);
        if (index < 0) throw new MockError(404, 'NOT_FOUND');
        const old = db.holidays[index]!;
        const body = (await request.json()) as HolidayInput;
        // PUT replaces every field: one left out takes its default (status excepted).
        const edited = holidayFrom(old.id, body, body.status ?? old.status ?? 'CONFIRMED');
        if (db.holidays.some((h) => h.id !== old.id && h.holiday_date === edited.holiday_date && h.code === edited.code)) {
          throw conflict('holiday_date', 'DUPLICATE');
        }
        const before = snapshotDays(db);
        db.holidays[index] = edited;
        db.holidayPuts = [...(db.holidayPuts ?? []), body];
        return HttpResponse.json({ holiday: edited, ...recount(db, before) } satisfies HolidayEdit);
      }),
    ),
    http.delete('*/v1/leave/holidays/:id', ({ params }) => {
      const before = snapshotDays(db);
      const count = db.holidays.length;
      db.holidays = db.holidays.filter((h) => h.id !== params.id);
      if (db.holidays.length === count) return errorBody(404, 'NOT_FOUND');
      recount(db, before);
      return new HttpResponse(null, { status: 204 });
    }),
  ];
}
