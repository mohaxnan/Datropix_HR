import { addDays, daysBetween, todayCivilDate } from '@datropix/date-utils';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { asApiObject } from '@/modules/approvals/approvalsTypes';
import type { Employee } from '@/modules/people/peopleTypes';
import { isoWeekday, saudiDateOf, saudiTimeOf, toSaudiInstant } from '@/modules/time/timeModel';
import type {
  AttendanceCorrection,
  AttendanceDay,
  AttendanceTotals,
  CorrectionInput,
  PunchDirection,
  PunchInput,
  PunchRecord,
  Shift,
  ShiftAssignment,
  ShiftAssignmentInput,
  ShiftDetails,
  ShiftInput,
} from '@/modules/time/timeTypes';
import { CORRECTION_APPROVAL_TYPE_CODE } from '@/modules/time/timeTypes';
import { type ApprovalsDb, MOCK_ME, MOCK_TYPE_DEFAULTS, submitMockRequest } from './approvalsHandlers';
import { type OvertimeRequestDb, addOvertimeRequestType, createOvertimeRequestDb, createOvertimeRequestHandlers } from './overtimeRequestHandlers';
import { createPeopleDb, employeeId } from './peopleData';
import { type ShortAbsenceDb, addShortAbsenceType, coveredMinutes, createShortAbsenceDb, createShortAbsenceHandlers } from './shortAbsenceHandlers';
import { type OutsideMark, countsOn, createOutsidePunchHandlers } from './outsidePunchHandlers';
import { type PoliciesDb, correctionPolicyCheck, createPoliciesDb, createTimePoliciesHandlers } from './timePoliciesHandlers';

/**
 * MSW handlers for the T-0120 time & attendance API (same paths and shapes as `contracts/openapi.yaml`):
 * shifts + assignments, punches (manual + file import), days computed on read up to yesterday
 * (simplified: the employee's own assignment or the default shift; first IN / last OUT; full late
 * minutes beyond the grace), the monthly summary, and corrections through the approvals mock. Synthetic only.
 */

const T0 = '2026-12-01T07:00:00Z';

/** The fence fields of a punch nobody checked (HR entry, file import): T-0242 S2 always sends them. */
export function notChecked(): Pick<PunchRecord, 'verdict' | 'location' | 'distance_m' | 'accuracy_m' | 'flags'> {
  return { verdict: 'NOT_CHECKED', location: null, distance_m: null, accuracy_m: null, flags: [] };
}
const pad = (n: number) => n.toString(16).padStart(12, '0');
const uuid = (prefix: string, n: number) => `${prefix}-0000-4000-8000-${pad(n)}`;

export interface TimeDb {
  employees: Employee[];
  shifts: Shift[];
  assignments: ShiftAssignment[];
  punches: PunchRecord[];
  /** Punches outside every window, by punch id (T-0255). */
  outside: Map<string, OutsideMark>;
  corrections: AttendanceCorrection[];
  /** Short absences and the company's limit (T-0207). */
  short: ShortAbsenceDb;
  /** Overtime requests (T-0207 slice 2). */
  overtime: OvertimeRequestDb;
  /** Overtime, excuse and punch-correction policies (T-0237). */
  policies: PoliciesDb;
  /** `employee|date` → leave type code (approved leave, as the leave port would answer). */
  leave: Map<string, string>;
  holidays: Set<string>;
  /** Is he exempt from attendance deductions on this day (T-0284)? Absent = nobody is. */
  deductionExempt?: (employeeId: string, date: string) => boolean;
  approvals?: ApprovalsDb;
  today: string;
  seq: number;
}

function shift(n: number, code: string, ar: string, en: string, start: string, end: string, extra: Partial<Shift> = {}): Shift {
  return {
    id: uuid('80000000', n),
    code,
    name_ar: ar,
    name_en: en,
    start_time: start,
    end_time: end,
    overnight: end <= start,
    grace_minutes: 15,
    work_days: [1, 2, 3, 4, 7],
    is_default: false,
    active: true,
    ...extra,
  };
}

/** A fresh synthetic data set: two shifts, ~5 weeks of punches up to yesterday, some late, some absent, some leave. */
export function createTimeDb({
  employees = createPeopleDb().employees,
  approvals,
  today = todayCivilDate(),
  days = 35,
  withPunches = true,
}: { employees?: Employee[]; approvals?: ApprovalsDb; today?: string; days?: number; withPunches?: boolean } = {}): TimeDb {
  const db: TimeDb = {
    employees,
    shifts: [
      shift(1, 'DAY', 'الدوام الصباحي', 'Day shift', '08:00', '17:00', { is_default: true }),
      shift(2, 'NIGHT', 'الدوام الليلي', 'Night shift', '22:00', '06:00', { grace_minutes: 10 }),
    ],
    assignments: [],
    punches: [],
    outside: new Map(),
    corrections: [],
    short: createShortAbsenceDb(),
    overtime: createOvertimeRequestDb(),
    policies: createPoliciesDb(),
    leave: new Map(),
    holidays: new Set(),
    approvals,
    today,
    seq: 0,
  };
  if (approvals && !approvals.types.some((type) => type.code === CORRECTION_APPROVAL_TYPE_CODE)) {
    const typeId = uuid('10000000', 120);
    approvals.types.push({
      id: typeId,
      code: CORRECTION_APPROVAL_TYPE_CODE,
      name_ar: 'تصحيح الحضور',
      name_en: 'Attendance correction',
      module: 'time',
      enabled: true,
      submit_mode: 'BOTH',
      created_at: T0,
      updated_at: T0,
      ...MOCK_TYPE_DEFAULTS,
    });
    approvals.chains.push({
      id: uuid('20000000', 120),
      request_type_id: typeId,
      people: [],
      name: 'المدير ثم الموارد البشرية',
      priority: 100,
      condition: null,
      steps: [
        { actor: 'DIRECT_MANAGER', manager_level: 1, sla_days: 2, on_timeout: 'ESCALATE' },
        { actor: 'ROLE', role_code: 'hr_admin', sla_days: 0, on_timeout: 'ESCALATE' },
      ],
      active: true,
      version: 1,
      created_at: T0,
      updated_at: T0,
    });
  }
  addShortAbsenceType(db);
  addOvertimeRequestType(db);
  if (!withPunches) return db;
  employees.forEach((employee, i) => {
    if (employee.status !== 'ACTIVE') return;
    for (let back = days; back >= 1; back -= 1) {
      const date = addDays(today, -back);
      if (date < employee.hire_date || ![1, 2, 3, 4, 7].includes(isoWeekday(date))) continue;
      const seed = i * 31 + back * 7;
      if (seed % 23 === 0) {
        // Every other one is a private type as a reader outside its circle sees it (T-0178 R8, T-0247).
        db.leave.set(`${employee.id}|${date}`, seed % 46 === 0 ? 'private' : 'ANNUAL');
        continue;
      }
      if (seed % 13 === 0) continue; // absent
      const late = seed % 5 === 0 ? 16 + (seed % 40) : seed % 7;
      const inAt = toSaudiInstant(date, minutesToTime(8 * 60 - 5 + late));
      record(db, employee.id, inAt, 'IN', 'IMPORT');
      if (seed % 17 !== 0) record(db, employee.id, toSaudiInstant(date, minutesToTime(17 * 60 + (seed % 20))), 'OUT', 'IMPORT');
    }
  });
  return db;
}

function minutesToTime(total: number): string {
  return `${String(Math.floor(total / 60)).padStart(2, '0')}:${String(total % 60).padStart(2, '0')}`;
}
function timeToMinutes(time: string): number {
  const [h, m] = time.split(':').map(Number) as [number, number];
  return h * 60 + m;
}

function record(db: TimeDb, employee: string, at: string, direction: PunchDirection, source: PunchRecord['source']): PunchRecord {
  db.seq += 1;
  const punch: PunchRecord = {
    id: uuid('81000000', db.seq),
    employee_id: employee,
    punched_at: new Date(at).toISOString(),
    direction,
    source,
    recorded_by_membership_id: source === 'MANUAL' ? MOCK_ME : null,
    created_at: T0,
    ...notChecked(),
  };
  db.punches.push(punch);
  return punch;
}

// --- errors --------------------------------------------------------------------------------------

class MockError extends Error {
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
const invalid = (field: string, code: string) => new MockError(400, 'VALIDATION_FAILED', [{ field, code }]);

function errorBody(status: number, code: string, details: Array<{ field: string; code: string }> = []) {
  return HttpResponse.json({ error: { code, message: code, request_id: '0b8e6f5c-1d2a-4c3b-9e8f-7a6b5c4d3e2f', details } }, { status });
}

async function guard(run: () => Response | Promise<Response>): Promise<Response> {
  try {
    return await run();
  } catch (error) {
    if (error instanceof MockError) return errorBody(error.status, error.code, error.details);
    throw error;
  }
}

function paged<T>(items: T[], url: URL) {
  const limit = Math.min(Number(url.searchParams.get('limit') ?? 50) || 50, 200);
  const offset = Number(url.searchParams.get('cursor') ?? 0) || 0;
  const has_more = offset + limit < items.length;
  return { items: items.slice(offset, offset + limit), page: { has_more, next_cursor: has_more ? String(offset + limit) : null } };
}

// --- computation ---------------------------------------------------------------------------------

function shiftFor(db: TimeDb, employee: Employee, date: string): Shift | null {
  const own = db.assignments
    .filter((a) => a.employee_id === employee.id && a.effective_from <= date && (!a.effective_to || a.effective_to >= date))
    .sort((a, b) => (a.effective_from < b.effective_from ? 1 : -1))[0];
  const unit = db.assignments
    .filter((a) => a.org_unit_id === employee.org_unit_id && a.effective_from <= date && (!a.effective_to || a.effective_to >= date))
    .sort((a, b) => (a.effective_from < b.effective_from ? 1 : -1))[0];
  const chosen = own ?? unit;
  if (chosen) return db.shifts.find((s) => s.id === chosen.shift_id) ?? null;
  return db.shifts.find((s) => s.is_default && s.active) ?? null;
}

function syncCorrection(db: TimeDb, correction: AttendanceCorrection) {
  if (!db.approvals || !correction.approval_request_id || correction.status !== 'PENDING') return;
  const approval = db.approvals.requests.find((r) => r.id === correction.approval_request_id);
  const next = { APPROVED: 'APPROVED', REJECTED: 'REJECTED', CANCELLED: 'CANCELLED' } as const;
  const status = approval ? next[approval.status as keyof typeof next] : undefined;
  if (status) {
    correction.status = status;
    correction.decided_at = approval?.decided_at ?? T0;
  }
}

export function computeDay(db: TimeDb, employee: Employee, date: string): AttendanceDay {
  const base: AttendanceDay = {
    date,
    status: 'NOT_SCHEDULED',
    shift_id: null,
    check_in: null,
    check_out: null,
    late_minutes: 0,
    early_leave_minutes: 0,
    worked_minutes: 0,
    missing_punch: false,
    corrected: false,
    leave_type_code: null,
    deduction_exempt: db.deductionExempt?.(employee.id, date) ?? false,
  };
  if (date < employee.hire_date || (employee.end_date && date > employee.end_date)) return { ...base, status: 'NOT_EMPLOYED' };
  if (db.holidays.has(date)) return { ...base, status: 'HOLIDAY' };
  const leave = db.leave.get(`${employee.id}|${date}`);
  if (leave) return { ...base, status: 'ON_LEAVE', leave_type_code: leave };
  const current = shiftFor(db, employee, date);
  if (!current) return base;
  if (!current.work_days.includes(isoWeekday(date))) return { ...base, status: 'WEEKEND', shift_id: current.id };
  const punches = db.punches.filter((p) => p.employee_id === employee.id && countsOn(db, p) === date);
  let checkIn = punches.find((p) => p.direction === 'IN')?.punched_at ?? null;
  let checkOut = [...punches].reverse().find((p) => p.direction === 'OUT')?.punched_at ?? null;
  db.corrections.forEach((c) => syncCorrection(db, c));
  const correction = db.corrections.find((c) => c.employee_id === employee.id && c.work_date === date && c.status === 'APPROVED');
  if (correction) {
    checkIn = correction.check_in_at ?? checkIn;
    checkOut = correction.check_out_at ?? checkOut;
  }
  if (!checkIn && !checkOut) return { ...base, status: 'ABSENT', shift_id: current.id, corrected: Boolean(correction) };
  const start = timeToMinutes(current.start_time);
  const end = timeToMinutes(current.end_time);
  const inMin = checkIn ? timeToMinutes(saudiTimeOf(checkIn)) : null;
  const outMin = checkOut ? timeToMinutes(saudiTimeOf(checkOut)) : null;
  const late = inMin !== null && inMin - start > current.grace_minutes ? inMin - start : 0;
  const early = !current.overnight && outMin !== null && end - outMin > current.grace_minutes ? end - outMin : 0;
  // The minutes stay as they are here; what an approved short absence covers stands beside them.
  const covered = coveredMinutes(db, employee.id, date, { start, end, grace: current.grace_minutes, in: inMin, out: outMin, late, early });
  return {
    ...base,
    status: 'PRESENT',
    shift_id: current.id,
    check_in: checkIn,
    check_out: checkOut,
    late_minutes: late,
    early_leave_minutes: early,
    worked_minutes: checkIn && checkOut ? Math.max(0, Math.round((Date.parse(checkOut) - Date.parse(checkIn)) / 60000)) : 0,
    missing_punch: !checkIn || !checkOut,
    corrected: Boolean(correction),
    excused_minutes: covered.late + covered.early,
  };
}

export function totalsOf(days: readonly AttendanceDay[]): AttendanceTotals {
  const count = (test: (d: AttendanceDay) => boolean) => days.filter(test).length;
  const sum = (pick: (d: AttendanceDay) => number) => days.reduce((total, d) => total + pick(d), 0);
  return {
    scheduled_days: count((d) => d.status === 'PRESENT' || d.status === 'ABSENT'),
    present_days: count((d) => d.status === 'PRESENT'),
    absent_days: count((d) => d.status === 'ABSENT'),
    leave_days: count((d) => d.status === 'ON_LEAVE'),
    holiday_days: count((d) => d.status === 'HOLIDAY'),
    weekend_days: count((d) => d.status === 'WEEKEND'),
    not_scheduled_days: count((d) => d.status === 'NOT_SCHEDULED'),
    late_days: count((d) => d.late_minutes > 0),
    late_minutes: sum((d) => d.late_minutes),
    early_leave_days: count((d) => d.early_leave_minutes > 0),
    early_leave_minutes: sum((d) => d.early_leave_minutes),
    worked_minutes: sum((d) => d.worked_minutes),
    missing_punch_days: count((d) => d.missing_punch),
  };
}

function daysOf(db: TimeDb, employee: Employee, from: string, to: string): { days: AttendanceDay[]; computed_to: string | null } {
  const last = to < db.today ? to : addDays(db.today, -1);
  if (last < from) return { days: [], computed_to: null };
  const days: AttendanceDay[] = [];
  for (let i = 0; i <= daysBetween(from, last); i += 1) days.push(computeDay(db, employee, addDays(from, i)));
  return { days, computed_to: last };
}

// --- import parser (the main formats of the contract description) ---------------------------------

const DIRECTIONS: Record<string, PunchDirection> = {
  IN: 'IN', I: 'IN', '0': 'IN', 'CHECK IN': 'IN', 'C/IN': 'IN', 'C-IN': 'IN',
  OUT: 'OUT', O: 'OUT', '1': 'OUT', 'CHECK OUT': 'OUT', 'C/OUT': 'OUT', 'C-OUT': 'OUT',
};

function parseTimestamp(text: string): string | null {
  const iso = /^(\d{4})[-/](\d{2})[-/](\d{2})[ T](\d{2}):(\d{2})(?::(\d{2}))?$/.exec(text);
  if (iso) return `${iso[1]}-${iso[2]}-${iso[3]}T${iso[4]}:${iso[5]}:${iso[6] ?? '00'}+03:00`;
  const dmy = /^(\d{2})\/(\d{2})\/(\d{4}) (\d{2}):(\d{2})(?::(\d{2}))?$/.exec(text);
  if (dmy) return `${dmy[3]}-${dmy[2]}-${dmy[1]}T${dmy[4]}:${dmy[5]}:${dmy[6] ?? '00'}+03:00`;
  return Number.isNaN(Date.parse(text)) || !/[T ]\d{2}:\d{2}/.test(text) ? null : text;
}

export function importCsv(db: TimeDb, csv: string) {
  const lines = csv.replace(/^\uFEFF/, '').split(/\r\n|\n|\r/);
  if (csv.length > 1_500_000) throw invalid('csv', 'TOO_LARGE');
  if (lines.length > 20_000) throw invalid('csv', 'TOO_MANY_LINES');
  const first = lines.find((line) => line.trim()) ?? '';
  const separator = first.includes('\t') ? '\t' : first.includes(';') ? ';' : ',';
  const errors: Array<{ line: number; code: string }> = [];
  let valid = 0;
  let imported = 0;
  let duplicates = 0;
  let sawData = false;
  lines.forEach((raw, index) => {
    const line = index + 1;
    if (!raw.trim()) return;
    const cells = raw.split(separator).map((cell) => cell.trim().replace(/^"(.*)"$/, '$1'));
    if (!sawData && !/\d/.test(cells[1] ?? '')) return; // header
    sawData = true;
    if (cells.length < 3) return void errors.push({ line, code: 'MISSING_COLUMNS' });
    const [code, ...rest] = cells as [string, ...string[]];
    const direction = DIRECTIONS[(rest[rest.length - 1] ?? '').toUpperCase()];
    const stamp = parseTimestamp(rest.length >= 3 ? `${rest[0]} ${rest[1]}` : rest[0]!);
    if (!/^[A-Za-z0-9_-]{1,32}$/.test(code)) return void errors.push({ line, code: 'INVALID_EMPLOYEE_CODE' });
    if (!stamp) return void errors.push({ line, code: 'INVALID_TIMESTAMP' });
    if (!direction) return void errors.push({ line, code: 'INVALID_DIRECTION' });
    const employee = db.employees.find((e) => e.employee_code === code);
    if (!employee) return void errors.push({ line, code: 'UNKNOWN_EMPLOYEE' });
    if (Date.parse(stamp) > Date.now()) return void errors.push({ line, code: 'FUTURE_TIMESTAMP' });
    valid += 1;
    const at = new Date(stamp).toISOString();
    if (db.punches.some((p) => p.employee_id === employee.id && p.punched_at === at && p.direction === direction)) duplicates += 1;
    else {
      record(db, employee.id, at, direction, 'IMPORT');
      imported += 1;
    }
  });
  if (valid === 0 && errors.length === 0) throw invalid('csv', 'EMPTY');
  return { valid_lines: valid, imported, duplicates, errors };
}

// --- handlers ------------------------------------------------------------------------------------

export function createTimeHandlers(db: TimeDb = createTimeDb()): RequestHandler[] {
  const employee = (id: string | readonly string[] | undefined) => {
    const found = db.employees.find((e) => e.id === id);
    if (!found) throw new MockError(404, 'NOT_FOUND');
    return found;
  };
  const shiftById = (id: string | readonly string[] | undefined) => {
    const found = db.shifts.find((s) => s.id === id);
    if (!found) throw new MockError(404, 'NOT_FOUND');
    return found;
  };
  const checkShift = (body: ShiftDetails) => {
    if (body.end_time === body.start_time) throw invalid('end_time', 'EQUALS_START_TIME');
    if (body.grace_minutes < 0 || body.grace_minutes > 240) throw invalid('grace_minutes', 'OUT_OF_RANGE');
    if (body.is_default && !body.active) throw invalid('is_default', 'INACTIVE_SHIFT');
  };
  const applyShift = (target: Shift, body: ShiftDetails) => {
    if (body.is_default) db.shifts.forEach((s) => (s.is_default = false));
    Object.assign(target, body, { overnight: body.end_time <= body.start_time });
  };
  return [
    ...createShortAbsenceHandlers(db, (person, date) => shiftFor(db, person, date)),
    ...createOvertimeRequestHandlers(
      db,
      (person, date) => shiftFor(db, person, date),
      (person, date) => computeDay(db, person, date),
    ),
    ...createTimePoliciesHandlers(db.policies, () => db.employees),
    ...createOutsidePunchHandlers(db),
    http.get('*/v1/time/shifts', () => HttpResponse.json({ items: [...db.shifts].sort((a, b) => a.code.localeCompare(b.code)) })),
    http.post('*/v1/time/shifts', ({ request }) =>
      guard(async () => {
        const body = (await request.json()) as ShiftInput;
        if (!/^[A-Z][A-Z0-9_]{0,30}$/.test(body.code)) throw invalid('code', 'INVALID_FORMAT');
        if (db.shifts.some((s) => s.code === body.code)) throw new MockError(409, 'CONFLICT', [{ field: 'code', code: 'DUPLICATE' }]);
        checkShift(body);
        db.seq += 1;
        const created = shift(100 + db.seq, body.code, body.name_ar, body.name_en, body.start_time, body.end_time);
        applyShift(created, body);
        db.shifts.push(created);
        return HttpResponse.json(created, { status: 201 });
      }),
    ),
    http.put('*/v1/time/shifts/:id', ({ request, params }) =>
      guard(async () => {
        const target = shiftById(params.id);
        const body = (await request.json()) as ShiftDetails;
        checkShift(body);
        applyShift(target, body);
        return HttpResponse.json(target);
      }),
    ),
    http.get('*/v1/time/shift-assignments', ({ request }) => {
      const url = new URL(request.url);
      const e = url.searchParams.get('employee_id');
      const u = url.searchParams.get('org_unit_id');
      const s = url.searchParams.get('shift_id');
      const items = db.assignments.filter((a) => (!e || a.employee_id === e) && (!u || a.org_unit_id === u) && (!s || a.shift_id === s));
      return HttpResponse.json({ items: [...items].reverse() });
    }),
    http.post('*/v1/time/shift-assignments', ({ request }) =>
      guard(async () => {
        const body = (await request.json()) as ShiftAssignmentInput;
        if (Boolean(body.employee_id) === Boolean(body.org_unit_id)) throw invalid('employee_id', 'EMPLOYEE_OR_ORG_UNIT');
        if (body.effective_to && body.effective_to < body.effective_from) throw invalid('effective_to', 'BEFORE_EFFECTIVE_FROM');
        if (!db.shifts.some((s) => s.id === body.shift_id)) throw invalid('shift_id', 'NOT_FOUND');
        if (body.employee_id) employee(body.employee_id);
        db.seq += 1;
        const created: ShiftAssignment = {
          id: uuid('82000000', db.seq),
          shift_id: body.shift_id,
          employee_id: body.employee_id ?? null,
          org_unit_id: body.org_unit_id ?? null,
          effective_from: body.effective_from,
          effective_to: body.effective_to ?? null,
        };
        db.assignments.push(created);
        return HttpResponse.json(created, { status: 201 });
      }),
    ),
    http.delete('*/v1/time/shift-assignments/:id', ({ params }) => {
      const before = db.assignments.length;
      db.assignments = db.assignments.filter((a) => a.id !== params.id);
      return db.assignments.length < before ? new HttpResponse(null, { status: 204 }) : errorBody(404, 'NOT_FOUND');
    }),
    http.get('*/v1/time/punches', ({ request }) =>
      guard(() => {
        const url = new URL(request.url);
        const person = employee(url.searchParams.get('employee_id') ?? '');
        const from = url.searchParams.get('from') ?? '';
        const to = url.searchParams.get('to') ?? '';
        if (to < from) throw invalid('to', 'BEFORE_FROM');
        const items = db.punches
          .filter((p) => p.employee_id === person.id && saudiDateOf(p.punched_at) >= from && saudiDateOf(p.punched_at) <= to)
          .sort((a, b) => (a.punched_at < b.punched_at ? -1 : 1));
        return HttpResponse.json(paged(items, url));
      }),
    ),
    http.post('*/v1/time/punches', ({ request }) =>
      guard(async () => {
        const body = (await request.json()) as PunchInput;
        const person = employee(body.employee_id);
        const at = new Date(body.punched_at).toISOString();
        if (Date.parse(at) > Date.now()) throw invalid('punched_at', 'IN_THE_FUTURE');
        if (db.punches.some((p) => p.employee_id === person.id && p.punched_at === at && p.direction === body.direction)) {
          throw new MockError(409, 'CONFLICT', [{ field: 'punched_at', code: 'DUPLICATE' }]);
        }
        return HttpResponse.json(record(db, person.id, at, body.direction, 'MANUAL'), { status: 201 });
      }),
    ),
    http.post('*/v1/time/punches/import', ({ request }) =>
      guard(async () => {
        const body = (await request.json()) as { csv: string };
        return HttpResponse.json(importCsv(db, body.csv));
      }),
    ),
    http.get('*/v1/time/employees/:id/attendance', ({ params, request }) =>
      guard(() => {
        const person = employee(params.id);
        const url = new URL(request.url);
        const from = url.searchParams.get('from') ?? '';
        const to = url.searchParams.get('to') ?? '';
        if (to < from) throw invalid('to', 'BEFORE_FROM');
        if (daysBetween(from, to) > 62) throw invalid('to', 'OUT_OF_RANGE');
        const { days, computed_to } = daysOf(db, person, from, to);
        return HttpResponse.json({ employee_id: person.id, from, computed_to, days, totals: totalsOf(days) });
      }),
    ),
    http.get('*/v1/time/attendance/summary', ({ request }) =>
      guard(() => {
        const url = new URL(request.url);
        const month = url.searchParams.get('month') ?? '';
        if (!/^\d{4}-\d{2}$/.test(month)) throw invalid('month', 'INVALID_FORMAT');
        const from = `${month}-01`;
        const [y, m] = month.split('-').map(Number) as [number, number];
        const to = addDays(m === 12 ? `${y + 1}-01-01` : `${y}-${String(m + 1).padStart(2, '0')}-01`, -1);
        let computed: string | null = null;
        const items = db.employees.map((person) => {
          const { days, computed_to } = daysOf(db, person, from, to);
          computed = computed_to;
          return { employee_id: person.id, totals: totalsOf(days) };
        });
        return HttpResponse.json({ month, from, computed_to: computed, ...paged(items, url) });
      }),
    ),
    http.get('*/v1/time/corrections', ({ request }) => {
      const url = new URL(request.url);
      db.corrections.forEach((c) => syncCorrection(db, c));
      const e = url.searchParams.get('employee_id');
      const status = url.searchParams.get('status');
      const items = db.corrections
        .filter((c) => (!e || c.employee_id === e) && (!status || c.status === status))
        .sort((a, b) => (a.work_date < b.work_date ? 1 : -1));
      return HttpResponse.json(paged(items, url));
    }),
    http.get('*/v1/time/corrections/:id', ({ params }) => {
      const found = db.corrections.find((c) => c.id === params.id);
      if (!found) return errorBody(404, 'NOT_FOUND');
      syncCorrection(db, found);
      return HttpResponse.json(found);
    }),
    http.post('*/v1/time/corrections', ({ request }) =>
      guard(async () => {
        const body = (await request.json()) as CorrectionInput;
        const target = body.employee_id ?? employeeId(0);
        const person = employee(target);
        if (body.work_date >= db.today) throw invalid('work_date', 'IN_THE_FUTURE');
        if (!body.check_in_at && !body.check_out_at) throw invalid('check_in_at', 'REQUIRED');
        if (body.check_in_at && body.check_out_at && body.check_out_at < body.check_in_at) throw invalid('check_out_at', 'BEFORE_CHECK_IN');
        if (db.corrections.some((c) => c.employee_id === person.id && c.work_date === body.work_date && c.status === 'PENDING')) {
          throw new MockError(409, 'CONFLICT', [{ field: 'work_date', code: 'PENDING_EXISTS' }]);
        }
        const month = body.work_date.slice(0, 7);
        const requests = db.corrections.filter(
          (c) => c.employee_id === person.id && c.work_date.startsWith(month) && (c.status === 'PENDING' || c.status === 'APPROVED'),
        ).length;
        const refused = correctionPolicyCheck(db.policies, person, { workDate: body.work_date, today: db.today, requests });
        if (refused) throw new MockError(refused.status, refused.status === 400 ? 'VALIDATION_FAILED' : 'CONFLICT', [{ field: refused.field, code: refused.code }]);
        db.seq += 1;
        const id = uuid('83000000', db.seq);
        let approvalId: string | null = null;
        if (db.approvals) {
          const approval = submitMockRequest(
            db.approvals,
            MOCK_ME,
            { request_type_code: CORRECTION_APPROVAL_TYPE_CODE, subject_ref: person.id, entity_ref: id, facts: asApiObject({ work_date: body.work_date }) },
            `${db.today}T08:00:00Z`,
          );
          // The server names the employee to everyone who reads the request (T-0194). Employee 0 is the signed-in user.
          const { id: personId, employee_code, full_name_ar, full_name_en } = person;
          approval.subject = person.id === employeeId(0) ? approval.requester : { id: personId, employee_code, full_name_ar, full_name_en };
          approvalId = approval.id;
        }
        const created: AttendanceCorrection = {
          id,
          employee_id: person.id,
          work_date: body.work_date,
          check_in_at: body.check_in_at ? new Date(body.check_in_at).toISOString() : null,
          check_out_at: body.check_out_at ? new Date(body.check_out_at).toISOString() : null,
          reason: body.reason,
          status: 'PENDING',
          approval_request_id: approvalId,
          requested_by_membership_id: MOCK_ME,
          decided_at: null,
          created_at: `${db.today}T08:00:00.000Z`,
        };
        db.corrections.push(created);
        return HttpResponse.json(created, { status: 201 });
      }),
    ),
  ];
}
