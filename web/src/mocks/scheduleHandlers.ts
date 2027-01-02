import type { Schemas } from '@datropix/api-client';
import { addDays, daysBetween, todayCivilDate } from '@datropix/date-utils';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type { PeopleDb } from './peopleData';
import { createRosterImportHandlers } from './rosterImportHandlers';

/**
 * Demo-mode mock of the T-0144 endpoints (work patterns, roster draft → publish, special cases, my
 * schedule), so the screens run without the API (`vite --mode mock`). Synthetic data only. The real
 * rules (precedence, warnings, refusals) live in the backend; this mock keeps just enough to click through.
 */

type WorkPattern = Schemas['WorkPattern'];
type Assignment = Schemas['RosterAssignment'];
type ScheduleDay = Schemas['ScheduleDay'];
type Rule = Schemas['EmployeeRule'];
type Conflict = Schemas['RosterConflict'];
type DayCount = Schemas['RosterDayCount'];

/** What the roster needs of an overtime request or a short absence; `row` is the attendance mock's own object. */
export interface MockDayRequest {
  kind: Schemas['RosterRequestKind'];
  row: { id: string; employee_id: string; work_date: string; status: string; approval_request_id: string | null };
}

export interface ScheduleDb {
  patterns: WorkPattern[];
  assignments: Assignment[];
  rules: Rule[];
  employees: PeopleDb['employees'];
  /** The employee the demo user is linked to. */
  me: string | null;
  /** Approved leave by `employee_id|date` → the type code as the reader sees it (`private`: T-0247). */
  leave?: Map<string, string>;
  /** Org units (for the `org_unit_id` filter with its sub-units). */
  units?: ReadonlyArray<{ id: string; parent_id: string | null }>;
  /** Work location per employee (`work_location_id` filter and grouping, T-0262 S1). */
  places?: ReadonlyMap<string, string | null>;
  /** Where somebody works, in words, for the list of special cases. */
  worksAt?: (employeeId: string) => Pick<Schemas['EmployeeRuleRow'], 'org_unit' | 'job_title' | 'work_location'>;
  /**
   * The overtime requests and short absences of the attendance mock (T-0262 S3): the same row objects, so a request the
   * roster closes is CANCELLED there too. `cancelApproval` ends its approval request, as the server does.
   */
  requests?: { rows: () => MockDayRequest[]; cancelApproval: (approvalRequestId: string) => void };
  /** Every publish that recorded an approved exception, as the server audits it. */
  exceptions: Array<{ reason: string; conflicts: Conflict[] }>;
}

/** Labor Law Art. 98: 48 hours a week (the server also knows the 36-hour Ramadan week; the mock does not). */
export const MOCK_WEEKLY_LIMIT_MINUTES = 48 * 60;
/** Under 12 hours between two shifts only warns (after Art. 101). */
export const MOCK_DAILY_REST_MINUTES = 12 * 60;

const WEEK = [1, 2, 3, 4, 7];
let sequence = 0;
const uuid = () => `5c4e0000-0000-4000-8000-${String((sequence += 1)).padStart(12, '0')}`;

function fixed(id: string, code: string, ar: string, en: string, color: number, periods: Array<[string, string, number]>, extra: Partial<WorkPattern> = {}): WorkPattern {
  return {
    id,
    code,
    name_ar: ar,
    name_en: en,
    kind: 'FIXED',
    color,
    note: null,
    is_default: false,
    active: true,
    work_days: [...WEEK],
    periods: WEEK.flatMap((weekday) =>
      periods.map(([start, end, rest], index) => ({ weekday, seq: index + 1, start_time: start, end_time: end, ends_next_day: end <= start, unpaid_break_minutes: rest })),
    ),
    ramadan_periods: [],
    has_ramadan_times: false,
    late_grace_minutes: 15,
    early_leave_grace_minutes: 0,
    late_counts_from: 'PERIOD_START',
    check_in_opens_before: 60,
    check_in_closes_after: 240,
    check_out_closes_after: 240,
    check_out_opens_before: null,
    flexible_start_minutes: 0,
    missing_out_rule: 'INCOMPLETE',
    open_mode: null,
    open_required_minutes: null,
    open_earliest: null,
    open_latest: null,
    ot_mode: 'AFTER_END',
    ot_min_minutes: 30,
    ot_needs_assignment: true,
    daily_cap_minutes: 600,
    applies_from: null,
    people_count: 0,
    warnings: [],
    ...extra,
  };
}

function worksAt(people: PeopleDb, employeeId: string): ReturnType<NonNullable<ScheduleDb['worksAt']>> {
  const person = people.employees.find(({ id }) => id === employeeId);
  const unit = people.orgUnits.find(({ id }) => id === person?.org_unit_id);
  const position = people.positions.find(({ id }) => id === person?.position_id);
  const place = people.job.locations.find(({ id }) => id === people.job.places.get(employeeId));
  return {
    org_unit: unit ? { name_ar: unit.name_ar, name_en: unit.name_en } : null,
    job_title: position ? { name_ar: position.title_ar, name_en: position.title_en } : null,
    work_location: place ? { name_ar: place.name_ar, name_en: place.name_en } : null,
  };
}

const periodsOf = (list: Schemas['WorkPatternInput']['periods']): WorkPattern['periods'] => {
  const count = new Map<number, number>();
  return (list ?? []).map((period) => {
    const seq = (count.get(period.weekday) ?? 0) + 1;
    count.set(period.weekday, seq);
    return { weekday: period.weekday, seq, start_time: period.start_time, end_time: period.end_time, ends_next_day: period.end_time <= period.start_time, unpaid_break_minutes: period.unpaid_break_minutes ?? 0 };
  });
};

/** What a create or an update stores (`attendance::patterns::normalize`): the whole pattern; a field left out takes its DEFAULT. */
function storedPattern(body: Schemas['WorkPatternInput']): Omit<WorkPattern, 'id' | 'code' | 'active' | 'people_count' | 'warnings' | 'is_default'> {
  const isFixed = body.kind === 'FIXED';
  const periods = isFixed ? periodsOf(body.periods) : [];
  const ramadan = isFixed ? periodsOf(body.ramadan_periods) : [];
  return {
    name_ar: body.name_ar,
    name_en: body.name_en,
    kind: body.kind,
    color: body.color ?? 1,
    note: body.note ?? null,
    work_days: isFixed ? [...new Set(periods.map((period) => period.weekday))] : (body.work_days ?? []),
    periods,
    ramadan_periods: ramadan,
    has_ramadan_times: ramadan.length > 0,
    late_grace_minutes: body.late_grace_minutes ?? 15,
    early_leave_grace_minutes: body.early_leave_grace_minutes ?? 0,
    late_counts_from: body.late_counts_from ?? 'PERIOD_START',
    check_in_opens_before: body.check_in_opens_before ?? 60,
    check_in_closes_after: body.check_in_closes_after ?? 240,
    check_out_closes_after: body.check_out_closes_after ?? 240,
    check_out_opens_before: body.check_out_opens_before ?? null,
    flexible_start_minutes: body.flexible_start_minutes ?? 0,
    missing_out_rule: body.missing_out_rule ?? 'INCOMPLETE',
    open_mode: body.open_mode ?? null,
    open_required_minutes: body.open_required_minutes ?? null,
    open_earliest: body.open_earliest ?? null,
    open_latest: body.open_latest ?? null,
    ot_mode: body.ot_mode ?? (isFixed ? 'AFTER_END' : 'AFTER_TARGET'),
    ot_min_minutes: body.ot_min_minutes ?? 30,
    ot_needs_assignment: body.ot_needs_assignment ?? true,
    daily_cap_minutes: body.daily_cap_minutes ?? 600,
    applies_from: body.apply_from ?? null,
  };
}

/** The refusals of the flexible start and the check-out opening (T-0255). */
function patternProblems(body: Schemas['WorkPatternInput']): Array<{ field: string; code: string }> {
  const problems: Array<{ field: string; code: string }> = [];
  const flexible = body.flexible_start_minutes ?? 0;
  const opens = body.check_out_opens_before;
  if (flexible < 0 || flexible > 360) problems.push({ field: 'flexible_start_minutes', code: 'OUT_OF_RANGE' });
  if (opens !== undefined && (opens === null || opens < 0 || opens > 720)) problems.push({ field: 'check_out_opens_before', code: 'OUT_OF_RANGE' });
  if (body.kind === 'OPEN') {
    if (flexible > 0) problems.push({ field: 'flexible_start_minutes', code: 'OPEN_PATTERN' });
    if (opens !== undefined) problems.push({ field: 'check_out_opens_before', code: 'OPEN_PATTERN' });
  } else if (flexible > 0 && [...periodsOf(body.periods), ...periodsOf(body.ramadan_periods)].some((period) => period.seq > 1)) {
    problems.push({ field: 'flexible_start_minutes', code: 'ONE_PERIOD_ONLY' });
  }
  return problems;
}

export function createScheduleDb({ people, today = todayCivilDate() }: { people: PeopleDb; today?: string }): ScheduleDb {
  const office = fixed('5c4e0000-0000-4000-8000-0000000000a1', 'OFFICE', 'الدوام المكتبي (مثال)', 'Office day (sample)', 1, [['08:00', '17:00', 60]], { is_default: true });
  const split = fixed('5c4e0000-0000-4000-8000-0000000000a2', 'SPLIT', 'دوام الفترتين (مثال)', 'Split day (sample)', 2, [['09:00', '13:00', 0], ['17:00', '22:00', 0]], {
    warnings: WEEK.map((weekday) => ({ code: 'SPAN_OVER_12' as const, weekday })),
  });
  const night = fixed('5c4e0000-0000-4000-8000-0000000000a3', 'NIGHT', 'حراسة ليلية (مثال)', 'Night guard (sample)', 3, [['22:00', '06:00', 30]], { check_in_closes_after: 15, check_out_opens_before: 120, check_out_closes_after: 15, flexible_start_minutes: 60 });
  const flex: WorkPattern = {
    ...fixed('5c4e0000-0000-4000-8000-0000000000a4', 'FLEX', 'ساعات مرنة (مثال)', 'Flexible hours (sample)', 4, []),
    kind: 'OPEN',
    periods: [],
    open_mode: 'DAILY',
    open_required_minutes: 480,
    ot_mode: 'AFTER_TARGET',
  };
  // Six 9-hour days = 54 hours a week: a draft with it shows the legal block (Art. 98) in the publish review.
  const longWeek = fixed('5c4e0000-0000-4000-8000-0000000000a5', 'SIX', 'أسبوع ستة أيام (مثال)', 'Six-day week (sample)', 5, [], {
    work_days: [1, 2, 3, 4, 6, 7],
    periods: [1, 2, 3, 4, 6, 7].map((weekday) => ({ weekday, seq: 1, start_time: '07:00', end_time: '17:00', ends_next_day: false, unpaid_break_minutes: 60 })),
  });
  const employees = people.employees.slice(0, 12);
  const assignments: Assignment[] = employees.slice(0, 4).map((employee, index) => ({
    id: uuid(),
    employee_id: employee.id,
    org_unit_id: null,
    kind: 'STANDING',
    status: 'PUBLISHED',
    shift_id: index < 2 ? split.id : index === 2 ? night.id : flex.id,
    rest_day: false,
    effective_from: addDays(today, -60),
    effective_to: null,
    weekdays: null,
    note: null,
    change_reason: null,
    drafted_by_membership_id: null,
    published_by_membership_id: null,
    published_at: null,
    publish_batch_id: null,
    work_location_id: null,
  }));
  assignments.push({
    ...assignments[0]!,
    id: uuid(),
    kind: 'TEMPORARY',
    status: 'DRAFT',
    shift_id: office.id,
    effective_from: addDays(today, 3),
    effective_to: addDays(today, 4),
    note: 'جرد (مثال)',
  });
  assignments.push({ ...assignments[3]!, id: uuid(), status: 'DRAFT', shift_id: longWeek.id, effective_from: addDays(today, 1), note: null });
  return {
    patterns: [office, split, night, flex, longWeek],
    assignments,
    rules: [
      {
        id: uuid(),
        employee_id: employees[5]!.id,
        punch_exempt: true,
        deduction_exempt: false,
        ramadan_reduced: false,
        effective_from: addDays(today, -30),
        effective_to: null,
        reason_code: 'SENIOR',
        reason_text: null,
      },
    ],
    employees,
    me: employees[0]?.id ?? null,
    units: people.orgUnits,
    places: people.job.places,
    worksAt: (id) => worksAt(people, id),
    exceptions: [],
  };
}

function errorBody(status: number, code: string, details: Array<{ field: string; code: string }> = []) {
  return HttpResponse.json({ error: { code, message: code, request_id: '0b8e6f5c-1d2a-4c3b-9e8f-7a6b5c4d3e2f', details } }, { status });
}

/** A rule in the list: with where the employee works. */
const ruleRow = (db: ScheduleDb, rule: Rule): Schemas['EmployeeRuleRow'] => ({ ...rule, org_unit: null, job_title: null, work_location: null, ...db.worksAt?.(rule.employee_id) });

function batchResult(results: Schemas['EmployeeRuleBatchRow'][]): Schemas['EmployeeRuleBatchResult'] {
  return { done: results.filter(({ code }) => code === null).length, refused: results.filter(({ code }) => code !== null).length, results };
}

function isoWeekday(date: string): number {
  const day = new Date(`${date}T00:00:00Z`).getUTCDay();
  return day === 0 ? 7 : day;
}

const covers = (assignment: Assignment, date: string) =>
  assignment.effective_from <= date &&
  (!assignment.effective_to || date <= assignment.effective_to) &&
  (!assignment.weekdays || assignment.weekdays.includes(isoWeekday(date)));

function resolve(db: ScheduleDb, employeeId: string, date: string, withDraft: boolean): ScheduleDay {
  const own = db.assignments.filter((assignment) => assignment.employee_id === employeeId && covers(assignment, date));
  const published = own.filter((assignment) => assignment.status === 'PUBLISHED');
  const temporary = published.find((assignment) => assignment.kind === 'TEMPORARY');
  const standing = published.find((assignment) => assignment.kind === 'STANDING');
  const chosen = temporary ?? standing ?? null;
  const pattern = chosen?.shift_id ? db.patterns.find((item) => item.id === chosen.shift_id) : db.patterns.find((item) => item.is_default);
  const weekday = isoWeekday(date);
  const rule = db.rules.find((item) => item.employee_id === employeeId && item.effective_from <= date && (!item.effective_to || date <= item.effective_to));
  const draft = withDraft ? own.find((assignment) => assignment.status === 'DRAFT') : undefined;
  const periods = pattern?.periods.filter((period) => period.weekday === weekday) ?? [];
  const working = pattern ? pattern.work_days.includes(weekday) : false;
  return {
    date,
    source: temporary ? 'TEMPORARY' : standing ? 'STANDING' : pattern ? 'COMPANY_DEFAULT' : 'NONE',
    assignment_id: chosen?.id ?? null,
    temporary: Boolean(temporary),
    shift_id: pattern?.id ?? null,
    pattern_name_ar: pattern?.name_ar ?? null,
    pattern_name_en: pattern?.name_en ?? null,
    color: pattern?.color ?? null,
    pattern_kind: pattern?.kind ?? null,
    rest_day: Boolean(chosen?.rest_day) || !working,
    periods,
    open_required_minutes: pattern?.open_required_minutes ?? null,
    late_grace_minutes: pattern?.late_grace_minutes ?? null,
    check_in_opens_before: pattern?.check_in_opens_before ?? null,
    holiday: false,
    leave: db.leave?.has(`${employeeId}|${date}`) ?? false,
    leave_type_code: db.leave?.get(`${employeeId}|${date}`) ?? null,
    exempt: Boolean(rule?.punch_exempt),
    ramadan: false,
    note: chosen?.note ?? null,
    draft: draft ? { assignment_id: draft.id, kind: draft.kind, shift_id: draft.shift_id, rest_day: draft.rest_day } : null,
  };
}

function dates(from: string, to: string): string[] {
  return Array.from({ length: daysBetween(from, to) + 1 }, (_, index) => addDays(from, index));
}

function drafts(db: ScheduleDb, from: string, to: string, employeeIds?: readonly string[] | null) {
  return db.assignments.filter(
    (assignment) =>
      assignment.status === 'DRAFT' &&
      assignment.effective_from <= to &&
      (!assignment.effective_to || assignment.effective_to >= from) &&
      // An empty list names nobody, like the server (`select_employees` keeps only the ids named).
      (!employeeIds || (assignment.employee_id !== null && employeeIds.includes(assignment.employee_id))),
  );
}

function unitAndBelow(units: ScheduleDb['units'], id: string): Set<string> {
  const ids = new Set([id]);
  let grew = true;
  while (grew) {
    grew = false;
    for (const unit of units ?? []) {
      if (unit.parent_id && ids.has(unit.parent_id) && !ids.has(unit.id)) {
        ids.add(unit.id);
        grew = true;
      }
    }
  }
  return ids;
}

/** Each employed person counts once a day, in the first bucket that fits: on leave, unassigned, off, planned. */
function bucketOf(day: ScheduleDay): keyof Omit<DayCount, 'date'> {
  if (day.leave) return 'on_leave';
  if (day.source === 'NONE') return 'unassigned';
  if (day.rest_day || day.holiday) return 'off';
  return 'planned';
}

/** The schedule as it would be after publishing `publishing` (those drafts win over what is published). */
function planned(db: ScheduleDb, publishing: readonly Assignment[]): ScheduleDb {
  const ids = new Set(publishing.map((assignment) => assignment.id));
  const others = db.assignments.filter((assignment) => !ids.has(assignment.id));
  return { ...db, assignments: [...publishing.map((assignment) => ({ ...assignment, status: 'PUBLISHED' as const })), ...others] };
}

const minutesOf = (time: string) => Number(time.slice(0, 2)) * 60 + Number(time.slice(3, 5));

/** A work day's span from the day's midnight (end may pass 24:00) and its worked minutes; null = no work. */
function workOf(day: ScheduleDay): { start: number; end: number; worked: number } | null {
  if (day.leave || day.holiday || day.rest_day || day.source === 'NONE') return null;
  if (day.periods.length === 0) return day.open_required_minutes ? { start: Number.NaN, end: Number.NaN, worked: day.open_required_minutes } : null;
  const spans = day.periods.map((period) => {
    const start = minutesOf(period.start_time);
    const end = minutesOf(period.end_time) + (period.ends_next_day ? 24 * 60 : 0);
    return { start, end, worked: end - start - period.unpaid_break_minutes };
  });
  return { start: Math.min(...spans.map((span) => span.start)), end: Math.max(...spans.map((span) => span.end)), worked: spans.reduce((sum, span) => sum + span.worked, 0) };
}

/** Sunday-first weeks (the mock company's week). */
function weekStartOf(date: string): string {
  return addDays(date, -(isoWeekday(date) % 7));
}

/**
 * The conflicts of one employee in `from..to` (T-0262 S1, simplified like the server): weekly hours over Art. 98
 * (whole weeks, blocks), under 12 h rest between two work days and overlapping shifts (warn), a work day on approved
 * leave (warn). Leave and holidays add no hours.
 */
function conflictsOf(db: ScheduleDb, employeeId: string, from: string, to: string): Conflict[] {
  const out: Conflict[] = [];
  const day = (date: string) => resolve(db, employeeId, date, false);
  for (const date of dates(from, to)) {
    const today = day(date);
    const work = workOf(today);
    if (today.leave && !today.rest_day && today.source !== 'NONE' && (today.periods.length > 0 || today.open_required_minutes)) {
      out.push({ employee_id: employeeId, date, code: 'SHIFT_ON_LEAVE', blocking: false, law_article: null, minutes: null, limit_minutes: null });
    }
    const before = workOf(day(addDays(date, -1)));
    if (work && before && Number.isFinite(work.start) && Number.isFinite(before.end)) {
      const gap = work.start + 24 * 60 - before.end;
      if (gap < 0) out.push({ employee_id: employeeId, date, code: 'OVERLAPPING_SHIFTS', blocking: false, law_article: null, minutes: -gap, limit_minutes: null });
      else if (gap < MOCK_DAILY_REST_MINUTES) out.push({ employee_id: employeeId, date, code: 'SHORT_DAILY_REST', blocking: false, law_article: null, minutes: gap, limit_minutes: MOCK_DAILY_REST_MINUTES });
    }
  }
  for (let start = weekStartOf(from); start <= to; start = addDays(start, 7)) {
    const worked = dates(start, addDays(start, 6)).reduce((sum, date) => sum + (workOf(day(date))?.worked ?? 0), 0);
    if (worked > MOCK_WEEKLY_LIMIT_MINUTES) {
      out.push({ employee_id: employeeId, date: start < from ? from : start, code: 'WEEKLY_HOURS_OVER_LEGAL', blocking: true, law_article: 98, minutes: worked, limit_minutes: MOCK_WEEKLY_LIMIT_MINUTES });
    }
  }
  return out;
}

/** The roster filters, as the read, the export and the draft scope take them (null / empty = not set). */
interface RosterQuery {
  from: string;
  to: string;
  q?: string | null;
  legal_entity_id?: string | null;
  org_unit_id?: string | null;
  work_location_id?: string | null;
  shift_id?: string | null;
  unassigned?: boolean | null;
  /** The days with the drafts (the read with the draft on); the export and the scope judge the published roster. */
  withDraft?: boolean;
}

const placeOf = (db: ScheduleDb, id: string) => db.places?.get(id) ?? null;

/** Every row of the filter, in no order (one filter for the read, the export and the scope, like the server). */
function rosterRows(db: ScheduleDb, query: RosterQuery) {
  const q = (query.q ?? '').toLowerCase();
  const units = query.org_unit_id ? unitAndBelow(db.units, query.org_unit_id) : null;
  return db.employees
    .filter((employee) => !q || `${employee.full_name_ar} ${employee.full_name_en} ${employee.employee_code}`.toLowerCase().includes(q))
    .filter((employee) => !query.legal_entity_id || employee.legal_entity_id === query.legal_entity_id)
    .filter((employee) => !units || (employee.org_unit_id !== null && units.has(employee.org_unit_id)))
    .filter((employee) => !query.work_location_id || placeOf(db, employee.id) === query.work_location_id)
    .map((employee) => ({
      employee_id: employee.id,
      employee_code: employee.employee_code,
      full_name_ar: employee.full_name_ar,
      full_name_en: employee.full_name_en,
      org_unit_id: employee.org_unit_id,
      work_location_id: placeOf(db, employee.id),
      days: dates(query.from, query.to).map((date) => resolve(db, employee.id, date, Boolean(query.withDraft))),
    }))
    .filter((row) => !query.shift_id || row.days.some((day) => day.shift_id === query.shift_id))
    .filter((row) => !query.unassigned || row.days.some((day) => day.source === 'NONE'));
}

/**
 * The drafts a preview / publish / discard covers. With `work_location_id` or `unassigned` set, only the drafts of the
 * employees in that filter: org-unit drafts are left out (they are not one location's). Neither = the old behaviour.
 */
function scopeDrafts(db: ScheduleDb, scope: Schemas['RosterScopeInput']) {
  const inPeriod = drafts(db, scope.from, scope.to, scope.employee_ids);
  if (!scope.work_location_id && !scope.unassigned) return inPeriod;
  const inFilter = new Set(rosterRows(db, scope).map((row) => row.employee_id));
  return inPeriod.filter((assignment) => assignment.employee_id !== null && inFilter.has(assignment.employee_id));
}

/** The preview of a publish of `scope`: its drafts and the conflicts of the employees they touch. */
function previewOf(db: ScheduleDb, scope: Schemas['RosterScopeInput']) {
  const changes = scopeDrafts(db, scope);
  const after = planned(db, changes);
  const affected = [...new Set(changes.map((change) => change.employee_id).filter((id): id is string => id !== null))];
  const conflicts = affected.flatMap((id) => conflictsOf(after, id, scope.from, scope.to));
  return { changes, affected, conflicts, blocked: conflicts.some((conflict) => conflict.blocking), requests: requestsOnRemovedShifts(db, after) };
}

/** The waiting and approved requests on a day that had a shift and gets another one, or none, in `after` (T-0262 S3). */
function requestsOnRemovedShifts(db: ScheduleDb, after: ScheduleDb): MockDayRequest[] {
  const plan = (day: ScheduleDay) => JSON.stringify([day.shift_id, day.rest_day, day.periods, day.open_required_minutes]);
  return (db.requests?.rows() ?? [])
    .filter(({ row }) => row.status === 'PENDING' || row.status === 'APPROVED')
    .filter(({ row }) => {
      const was = resolve(db, row.employee_id, row.work_date, false);
      return was.source !== 'NONE' && !was.rest_day && plan(was) !== plan(resolve(after, row.employee_id, row.work_date, false));
    });
}

const affectedOf = ({ kind, row }: MockDayRequest): Schemas['RosterAffectedRequest'] => ({
  request_id: row.id,
  kind,
  status: row.status as Schemas['RosterRequestStatus'],
  employee_id: row.employee_id,
  work_date: row.work_date,
  approval_request_id: row.approval_request_id,
});

/** Closes the waiting ones and leaves the approved ones; the answer lists both as they stood before. */
function closeRequests(db: ScheduleDb, found: readonly MockDayRequest[]): Pick<Schemas['RosterUnpublishResult'], 'closed_requests' | 'affected_requests'> {
  const affected_requests = found.map(affectedOf);
  const waiting = found.filter(({ row }) => row.status === 'PENDING');
  for (const { row } of waiting) {
    row.status = 'CANCELLED';
    if (row.approval_request_id) db.requests?.cancelApproval(row.approval_request_id);
  }
  return { closed_requests: waiting.length, affected_requests };
}

/** The read / export filters from the query string. */
function queryOf(url: URL): RosterQuery {
  const get = (name: string) => url.searchParams.get(name);
  return {
    from: get('from')!,
    to: get('to')!,
    q: get('q'),
    legal_entity_id: get('legal_entity_id'),
    org_unit_id: get('org_unit_id'),
    work_location_id: get('work_location_id'),
    shift_id: get('shift_id'),
    unassigned: get('unassigned') === 'true',
  };
}

export function createScheduleHandlers(db: ScheduleDb): RequestHandler[] {
  const peopleCount = (pattern: WorkPattern) =>
    pattern.is_default
      ? db.employees.length - db.assignments.filter((assignment) => assignment.status === 'PUBLISHED' && assignment.kind === 'STANDING').length
      : db.assignments.filter((assignment) => assignment.status === 'PUBLISHED' && assignment.shift_id === pattern.id).length;
  const withCount = (pattern: WorkPattern) => ({ ...pattern, people_count: peopleCount(pattern) });
  const findPattern = (id: string) => db.patterns.find((pattern) => pattern.id === id);

  return [
    http.get('*/v1/time/patterns', ({ request }) => {
      const all = new URL(request.url).searchParams.get('include_inactive') === 'true';
      return HttpResponse.json({ items: db.patterns.filter((pattern) => all || pattern.active).map(withCount) });
    }),
    http.get('*/v1/time/patterns/:id', ({ params }) => {
      const pattern = findPattern(String(params.id));
      return pattern ? HttpResponse.json(withCount(pattern)) : errorBody(404, 'NOT_FOUND');
    }),
    http.post('*/v1/time/patterns', async ({ request }) => {
      const body = (await request.json()) as Schemas['WorkPatternInput'];
      const problems = patternProblems(body);
      if (problems.length > 0) return errorBody(400, 'VALIDATION_FAILED', problems);
      const created: WorkPattern = { ...fixed(uuid(), `P${db.patterns.length + 1}`, body.name_ar, body.name_en, 1, []), ...storedPattern(body) };
      db.patterns.push(created);
      return HttpResponse.json(created, { status: 201 });
    }),
    http.put('*/v1/time/patterns/:id', async ({ params, request }) => {
      const pattern = findPattern(String(params.id));
      if (!pattern) return errorBody(404, 'NOT_FOUND');
      const body = (await request.json()) as Schemas['WorkPatternInput'];
      if (body.kind !== pattern.kind) return errorBody(400, 'VALIDATION_FAILED', [{ field: 'kind', code: 'KIND_FIXED' }]);
      const problems = patternProblems(body);
      if (problems.length > 0) return errorBody(400, 'VALIDATION_FAILED', problems);
      if (body.is_default) db.patterns.forEach((item) => (item.is_default = false));
      Object.assign(pattern, storedPattern(body), { is_default: body.is_default ?? pattern.is_default });
      return HttpResponse.json(withCount(pattern));
    }),
    http.post('*/v1/time/patterns/:id/deactivate', ({ params }) => {
      const pattern = findPattern(String(params.id));
      if (!pattern) return errorBody(404, 'NOT_FOUND');
      if (pattern.is_default) return errorBody(409, 'DEFAULT_PATTERN');
      const count = peopleCount(pattern);
      if (count > 0) return errorBody(409, 'CONFLICT', [{ field: 'people_count', code: 'IN_USE' }]);
      pattern.active = false;
      return HttpResponse.json(withCount(pattern));
    }),
    http.post('*/v1/time/patterns/:id/activate', ({ params }) => {
      const pattern = findPattern(String(params.id));
      if (!pattern) return errorBody(404, 'NOT_FOUND');
      pattern.active = true;
      return HttpResponse.json(withCount(pattern));
    }),

    http.get('*/v1/time/roster', ({ request }) => {
      const url = new URL(request.url);
      const from = url.searchParams.get('from')!;
      const to = url.searchParams.get('to')!;
      const withDraft = url.searchParams.get('include_drafts') === 'true';
      const groupBy = url.searchParams.get('group_by');
      const groupOf = (row: { org_unit_id: string | null; work_location_id: string | null }) =>
        groupBy === 'ORG_UNIT' ? row.org_unit_id : groupBy === 'WORK_LOCATION' ? row.work_location_id : null;
      // Group order like the server: by id, people without one last; then by employee code (plain text order).
      const order = (a: string | null, b: string | null) => (a === b ? 0 : a === null ? 1 : b === null ? -1 : a < b ? -1 : 1);
      const all = rosterRows(db, { ...queryOf(url), withDraft })
        .sort((a, b) => (groupBy ? order(groupOf(a), groupOf(b)) : 0) || order(a.employee_code, b.employee_code));
      const day_counts: DayCount[] = dates(from, to).map((date, index) => {
        const count: DayCount = { date, planned: 0, off: 0, on_leave: 0, unassigned: 0 };
        for (const row of all) count[bucketOf(row.days[index]!)] += 1;
        return count;
      });
      const groups: Schemas['RosterGroup'][] = [];
      if (groupBy) {
        for (const row of all) {
          const id = groupOf(row);
          const last = groups.at(-1);
          if (last && last.id === id) last.employees += 1;
          else groups.push({ id, employees: 1 });
        }
      }
      const limit = Math.min(200, Math.max(1, Number(url.searchParams.get('limit') ?? 50) || 50));
      const offset = Number(url.searchParams.get('cursor') ?? 0) || 0;
      const items = all.slice(offset, offset + limit);
      const hasMore = offset + limit < all.length;
      const inFilter = new Set(all.map((row) => row.employee_id));
      const pending = withDraft ? drafts(db, from, to).filter((assignment) => assignment.employee_id === null || inFilter.has(assignment.employee_id)) : [];
      return HttpResponse.json({
        from,
        to,
        items,
        page: { has_more: hasMore, next_cursor: hasMore ? String(offset + limit) : null },
        draft_changes: pending.length,
        draft_employees: new Set(pending.map((assignment) => assignment.employee_id)).size,
        day_counts,
        groups,
      });
    }),
    // The roster from one Excel file (T-0262 S2): drafts only, like the server.
    ...createRosterImportHandlers(db),
    http.get('*/v1/time/roster/export', ({ request }) => {
      const query = queryOf(new URL(request.url));
      const rows = rosterRows(db, query).sort((a, b) => (a.employee_code < b.employee_code ? -1 : a.employee_code > b.employee_code ? 1 : 0));
      const lines = ['employee_code,date,pattern', ...rows.map((row) => `${row.employee_code},${query.from},${row.days[0]?.shift_id ? 'OFFICE' : ''}`)];
      return HttpResponse.json({ file_name: 'roster.csv', content_type: 'text/csv', content: `${String.fromCharCode(0xfeff)}${lines.join('\r\n')}`, row_count: lines.length - 1 });
    }),
    http.post('*/v1/time/roster/changes', async ({ request }) => {
      const body = (await request.json()) as Schemas['RosterChangeInput'];
      const created = (body.employee_ids ?? [null]).map((employeeId) => {
        const assignment: Assignment = {
          id: uuid(),
          employee_id: employeeId,
          org_unit_id: body.org_unit_id ?? null,
          kind: body.kind,
          status: 'DRAFT',
          shift_id: body.shift_id ?? null,
          rest_day: Boolean(body.rest_day),
          effective_from: body.from,
          effective_to: body.to ?? null,
          weekdays: body.weekdays ?? null,
          note: body.note ?? null,
          change_reason: body.change_reason ?? null,
          drafted_by_membership_id: null,
          published_by_membership_id: null,
          published_at: null,
          publish_batch_id: null,
          work_location_id: body.work_location_id ?? null,
        };
        return assignment;
      });
      db.assignments.push(...created);
      return HttpResponse.json({ items: created }, { status: 201 });
    }),
    http.delete('*/v1/time/roster/changes/:id', ({ params }) => {
      const index = db.assignments.findIndex((assignment) => assignment.id === params.id && assignment.status === 'DRAFT');
      if (index < 0) return errorBody(409, 'CONFLICT', [{ field: 'assignment_id', code: 'PUBLISHED' }]);
      db.assignments.splice(index, 1);
      return new HttpResponse(null, { status: 204 });
    }),
    http.post('*/v1/time/roster/discard', async ({ request }) => {
      const body = (await request.json()) as Schemas['RosterScopeInput'];
      const gone = scopeDrafts(db, body);
      db.assignments = db.assignments.filter((assignment) => !gone.includes(assignment));
      return HttpResponse.json({ discarded: gone.length });
    }),
    http.post('*/v1/time/roster/publish/preview', async ({ request }) => {
      const body = (await request.json()) as Schemas['RosterScopeInput'];
      const { changes, affected, conflicts, blocked, requests } = previewOf(db, body);
      const warnings = changes
        .filter((change) => change.shift_id === db.patterns[1]?.id && change.employee_id)
        .map((change) => ({ employee_id: change.employee_id!, date: change.effective_from, code: 'SPAN_OVER_12' as const }));
      return HttpResponse.json({ changes, employees: affected.length, warnings, conflicts, blocked, affected_requests: requests.map(affectedOf) });
    }),
    http.post('*/v1/time/roster/publish', async ({ request }) => {
      const body = (await request.json()) as Schemas['RosterPublishInput'];
      const reason = body.legal_exception_reason?.trim() || null;
      const accept = body.accept_legal_conflicts === true;
      if (!accept && reason) return errorBody(400, 'VALIDATION_FAILED', [{ field: 'legal_exception_reason', code: 'ONLY_WITH_ACCEPT' }]);
      if (accept && !reason) return errorBody(400, 'VALIDATION_FAILED', [{ field: 'legal_exception_reason', code: 'REQUIRED' }]);
      if (reason && [...reason].length > 300) return errorBody(400, 'VALIDATION_FAILED', [{ field: 'legal_exception_reason', code: 'TOO_LONG' }]);
      const { changes, conflicts, requests } = previewOf(db, body);
      const legal = conflicts.filter((conflict) => conflict.blocking);
      if (legal.length > 0 && !accept) {
        return errorBody(
          409,
          'CONFLICT',
          legal.map((conflict) => ({ field: conflict.employee_id, code: `${conflict.code}_${conflict.date.replaceAll('-', '')}` })),
        );
      }
      if (legal.length > 0 && reason) db.exceptions.push({ reason, conflicts: legal });
      const batch = uuid();
      for (const change of changes) Object.assign(change, { status: 'PUBLISHED', publish_batch_id: batch, published_at: new Date().toISOString() });
      const notified = body.notify === false ? 0 : new Set(changes.map((change) => change.employee_id)).size;
      return HttpResponse.json({ batch_id: batch, published: changes.length, notified, ...closeRequests(db, requests) });
    }),
    http.post('*/v1/time/roster/unpublish', async ({ request }) => {
      const body = (await request.json()) as Schemas['RosterUnpublishInput'];
      const back = db.assignments.filter((assignment) => body.assignment_ids.includes(assignment.id) && assignment.status === 'PUBLISHED');
      const found = requestsOnRemovedShifts(db, { ...db, assignments: db.assignments.filter((assignment) => !back.includes(assignment)) });
      for (const assignment of back) assignment.status = 'DRAFT';
      return HttpResponse.json({ unpublished: back.length, ...closeRequests(db, found) });
    }),

    http.get('*/v1/time/employee-rules', ({ request }) => {
      const query = new URL(request.url).searchParams;
      const [employee, kind, on] = [query.get('employee_id'), query.get('kind'), query.get('effective_on')];
      const wanted = db.rules
        .filter((rule) => !employee || rule.employee_id === employee)
        .filter((rule) => !kind || (kind === 'PUNCH_EXEMPT' ? rule.punch_exempt : kind === 'DEDUCTION_EXEMPT' ? rule.deduction_exempt : rule.ramadan_reduced))
        .filter((rule) => !on || (rule.effective_from <= on && (!rule.effective_to || on <= rule.effective_to)))
        .sort((a, b) => b.effective_from.localeCompare(a.effective_from));
      const start = Number(query.get('cursor') ?? 0);
      const limit = Number(query.get('limit') ?? 1000);
      const more = wanted.length > start + limit;
      return HttpResponse.json({ items: wanted.slice(start, start + limit).map((rule) => ruleRow(db, rule)), page: { has_more: more, next_cursor: more ? String(start + limit) : null } });
    }),
    http.post('*/v1/time/employee-rules', async ({ request }) => {
      const body = (await request.json()) as Schemas['EmployeeRuleInput'];
      const rule: Rule = { id: uuid(), ...body, effective_to: body.effective_to ?? null, reason_text: body.reason_text ?? null };
      db.rules.unshift(rule);
      return HttpResponse.json(rule, { status: 201 });
    }),
    http.post('*/v1/time/employee-rules/batch', async ({ request }) => {
      const { employee_ids: ids, rule: details } = (await request.json()) as Schemas['EmployeeRuleBatchInput'];
      if (ids.length < 1 || ids.length > 200) return errorBody(400, 'VALIDATION_FAILED', [{ field: 'employee_ids', code: 'OUT_OF_RANGE' }]);
      return HttpResponse.json(
        batchResult(
          ids.map((id, index) => {
            if (!db.employees.some((one) => one.id === id)) return { id, rule: null, code: 'NOT_FOUND' };
            if (ids.indexOf(id) < index) return { id, rule: null, code: 'DUPLICATE' };
            const exempts = details.punch_exempt || Boolean(details.deduction_exempt);
            if (exempts && id === db.me) return { id, rule: null, code: 'OWN_RECORD' };
            const other = db.rules.some(
              (one) =>
                one.employee_id === id &&
                (details.punch_exempt ? one.deduction_exempt : details.deduction_exempt && one.punch_exempt) &&
                (!details.effective_to || one.effective_from <= details.effective_to) &&
                (!one.effective_to || one.effective_to >= details.effective_from),
            );
            if (other) return { id, rule: null, code: 'EXEMPTION_TWICE' };
            const rule: Rule = { id: uuid(), employee_id: id, ...details, deduction_exempt: details.deduction_exempt ?? false, effective_to: details.effective_to ?? null, reason_text: details.reason_text ?? null };
            db.rules.unshift(rule);
            return { id, rule, code: null };
          }),
        ),
      );
    }),
    http.post('*/v1/time/employee-rules/end', async ({ request }) => {
      const { rule_ids: ids, effective_to: last } = (await request.json()) as Schemas['EmployeeRuleEndInput'];
      return HttpResponse.json(
        batchResult(
          ids.map((id) => {
            const rule = db.rules.find((one) => one.id === id);
            if (!rule) return { id, rule: null, code: 'NOT_FOUND' };
            if ((rule.punch_exempt || rule.deduction_exempt) && rule.employee_id === db.me) return { id, rule: null, code: 'OWN_RECORD' };
            if (rule.effective_from > last) return { id, rule: null, code: 'ENDS_BEFORE_IT_BEGINS' };
            if (rule.effective_to && rule.effective_to <= last) return { id, rule: null, code: 'ALREADY_ENDED' };
            rule.effective_to = last;
            return { id, rule, code: null };
          }),
        ),
      );
    }),
    http.put('*/v1/time/employee-rules/:id', async ({ params, request }) => {
      const rule = db.rules.find((item) => item.id === params.id);
      if (!rule) return errorBody(404, 'NOT_FOUND');
      // Left out: the rule keeps what it has, as on the server.
      const { deduction_exempt, ...details } = (await request.json()) as Schemas['EmployeeRuleDetails'];
      Object.assign(rule, details, { deduction_exempt: deduction_exempt ?? rule.deduction_exempt });
      return HttpResponse.json(rule);
    }),
    http.delete('*/v1/time/employee-rules/:id', ({ params }) => {
      db.rules = db.rules.filter((rule) => rule.id !== params.id);
      return new HttpResponse(null, { status: 204 });
    }),

    http.get('*/v1/me/schedule', ({ request }) => {
      if (!db.me) return errorBody(404, 'NOT_FOUND');
      const url = new URL(request.url);
      const from = url.searchParams.get('from')!;
      const to = url.searchParams.get('to')!;
      return HttpResponse.json({ employee_id: db.me, from, to, days: dates(from, to).map((date) => resolve(db, db.me!, date, false)) });
    }),
  ];
}
