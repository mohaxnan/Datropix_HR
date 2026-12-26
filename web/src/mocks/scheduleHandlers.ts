import type { Schemas } from '@datropix/api-client';
import { addDays, daysBetween, todayCivilDate } from '@datropix/date-utils';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type { PeopleDb } from './peopleData';

/**
 * Demo-mode mock of the T-0144 endpoints (work patterns, roster draft → publish, special cases, my
 * schedule), so the screens run without the API (`vite --mode mock`). Synthetic data only. The real
 * rules (precedence, warnings, refusals) live in the backend; this mock keeps just enough to click through.
 */

type WorkPattern = Schemas['WorkPattern'];
type Assignment = Schemas['RosterAssignment'];
type ScheduleDay = Schemas['ScheduleDay'];
type Rule = Schemas['EmployeeRule'];

export interface ScheduleDb {
  patterns: WorkPattern[];
  assignments: Assignment[];
  rules: Rule[];
  employees: PeopleDb['employees'];
  /** The employee the demo user is linked to. */
  me: string | null;
  /** Approved leave by `employee_id|date` → the type code as the reader sees it (`private`: T-0247). */
  leave?: Map<string, string>;
}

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

export function createScheduleDb({ people, today = todayCivilDate() }: { people: PeopleDb; today?: string }): ScheduleDb {
  const office = fixed('5c4e0000-0000-4000-8000-0000000000a1', 'OFFICE', 'الدوام المكتبي (مثال)', 'Office day (sample)', 1, [['08:00', '17:00', 60]], { is_default: true });
  const split = fixed('5c4e0000-0000-4000-8000-0000000000a2', 'SPLIT', 'دوام الفترتين (مثال)', 'Split day (sample)', 2, [['09:00', '13:00', 0], ['17:00', '22:00', 0]], {
    warnings: WEEK.map((weekday) => ({ code: 'SPAN_OVER_12' as const, weekday })),
  });
  const night = fixed('5c4e0000-0000-4000-8000-0000000000a3', 'NIGHT', 'حراسة ليلية (مثال)', 'Night guard (sample)', 3, [['22:00', '06:00', 30]]);
  const flex: WorkPattern = {
    ...fixed('5c4e0000-0000-4000-8000-0000000000a4', 'FLEX', 'ساعات مرنة (مثال)', 'Flexible hours (sample)', 4, []),
    kind: 'OPEN',
    periods: [],
    open_mode: 'DAILY',
    open_required_minutes: 480,
    ot_mode: 'AFTER_TARGET',
  };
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
  return {
    patterns: [office, split, night, flex],
    assignments,
    rules: [
      {
        id: uuid(),
        employee_id: employees[5]!.id,
        punch_exempt: true,
        ramadan_reduced: false,
        effective_from: addDays(today, -30),
        effective_to: null,
        reason_code: 'SENIOR',
        reason_text: null,
      },
    ],
    employees,
    me: employees[0]?.id ?? null,
  };
}

function errorBody(status: number, code: string, details: Array<{ field: string; code: string }> = []) {
  return HttpResponse.json({ error: { code, message: code, request_id: '0b8e6f5c-1d2a-4c3b-9e8f-7a6b5c4d3e2f', details } }, { status });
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
      (!employeeIds || employeeIds.length === 0 || (assignment.employee_id !== null && employeeIds.includes(assignment.employee_id))),
  );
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
      const periods = (body.periods ?? []).map((period, index) => ({
        weekday: period.weekday,
        seq: index + 1,
        start_time: period.start_time,
        end_time: period.end_time,
        ends_next_day: period.end_time <= period.start_time,
        unpaid_break_minutes: period.unpaid_break_minutes ?? 0,
      }));
      const created: WorkPattern = {
        ...fixed(uuid(), `P${db.patterns.length + 1}`, body.name_ar, body.name_en, body.color ?? 1, []),
        kind: body.kind,
        periods,
        work_days: body.kind === 'FIXED' ? [...new Set(periods.map((period) => period.weekday))] : (body.work_days ?? []),
        open_mode: body.open_mode ?? null,
        open_required_minutes: body.open_required_minutes ?? null,
      };
      db.patterns.push(created);
      return HttpResponse.json(created, { status: 201 });
    }),
    http.put('*/v1/time/patterns/:id', async ({ params, request }) => {
      const pattern = findPattern(String(params.id));
      if (!pattern) return errorBody(404, 'NOT_FOUND');
      const body = (await request.json()) as Schemas['WorkPatternInput'];
      if (body.kind !== pattern.kind) return errorBody(400, 'VALIDATION_FAILED', [{ field: 'kind', code: 'KIND_FIXED' }]);
      if (body.is_default) db.patterns.forEach((item) => (item.is_default = false));
      Object.assign(pattern, { name_ar: body.name_ar, name_en: body.name_en, color: body.color ?? pattern.color, is_default: body.is_default ?? pattern.is_default, applies_from: body.apply_from ?? null });
      return HttpResponse.json(withCount(pattern));
    }),
    http.post('*/v1/time/patterns/:id/deactivate', ({ params }) => {
      const pattern = findPattern(String(params.id));
      if (!pattern) return errorBody(404, 'NOT_FOUND');
      if (pattern.is_default) return errorBody(409, 'DEFAULT_PATTERN');
      const count = peopleCount(pattern);
      if (count > 0) return errorBody(409, 'IN_USE', [{ field: 'people_count', code: String(count) }]);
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
      const q = (url.searchParams.get('q') ?? '').toLowerCase();
      const items = db.employees
        .filter((employee) => !q || `${employee.full_name_ar} ${employee.full_name_en} ${employee.employee_code}`.toLowerCase().includes(q))
        .map((employee) => ({
          employee_id: employee.id,
          employee_code: employee.employee_code,
          full_name_ar: employee.full_name_ar,
          full_name_en: employee.full_name_en,
          org_unit_id: null,
          work_location_id: null,
          days: dates(from, to).map((date) => resolve(db, employee.id, date, withDraft)),
        }));
      const pending = withDraft ? drafts(db, from, to) : [];
      return HttpResponse.json({
        from,
        to,
        items,
        page: { has_more: false, next_cursor: null },
        draft_changes: pending.length,
        draft_employees: new Set(pending.map((assignment) => assignment.employee_id)).size,
        day_counts: [],
        groups: [],
      });
    }),
    http.get('*/v1/time/roster/export', ({ request }) => {
      const url = new URL(request.url);
      const lines = ['employee_code,date,pattern', ...db.employees.slice(0, 3).map((employee) => `${employee.employee_code},${url.searchParams.get('from')},OFFICE`)];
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
      const gone = drafts(db, body.from, body.to, body.employee_ids);
      db.assignments = db.assignments.filter((assignment) => !gone.includes(assignment));
      return HttpResponse.json({ discarded: gone.length });
    }),
    http.post('*/v1/time/roster/publish/preview', async ({ request }) => {
      const body = (await request.json()) as Schemas['RosterScopeInput'];
      const changes = drafts(db, body.from, body.to, body.employee_ids);
      const warnings = changes
        .filter((change) => change.shift_id === db.patterns[1]?.id && change.employee_id)
        .map((change) => ({ employee_id: change.employee_id!, date: change.effective_from, code: 'SPAN_OVER_12' as const }));
      return HttpResponse.json({ changes, employees: new Set(changes.map((change) => change.employee_id)).size, warnings, conflicts: [], blocked: false });
    }),
    http.post('*/v1/time/roster/publish', async ({ request }) => {
      const body = (await request.json()) as Schemas['RosterPublishInput'];
      const changes = drafts(db, body.from, body.to, body.employee_ids);
      const batch = uuid();
      for (const change of changes) Object.assign(change, { status: 'PUBLISHED', publish_batch_id: batch, published_at: new Date().toISOString() });
      const notified = body.notify === false ? 0 : new Set(changes.map((change) => change.employee_id)).size;
      return HttpResponse.json({ batch_id: batch, published: changes.length, notified });
    }),
    http.post('*/v1/time/roster/unpublish', async ({ request }) => {
      const body = (await request.json()) as Schemas['RosterUnpublishInput'];
      let count = 0;
      for (const assignment of db.assignments) {
        if (body.assignment_ids.includes(assignment.id) && assignment.status === 'PUBLISHED') {
          assignment.status = 'DRAFT';
          count += 1;
        }
      }
      return HttpResponse.json({ unpublished: count });
    }),

    http.get('*/v1/time/employee-rules', ({ request }) => {
      const employee = new URL(request.url).searchParams.get('employee_id');
      return HttpResponse.json({ items: db.rules.filter((rule) => !employee || rule.employee_id === employee) });
    }),
    http.post('*/v1/time/employee-rules', async ({ request }) => {
      const body = (await request.json()) as Schemas['EmployeeRuleInput'];
      const rule: Rule = { id: uuid(), ...body, effective_to: body.effective_to ?? null, reason_text: body.reason_text ?? null };
      db.rules.unshift(rule);
      return HttpResponse.json(rule, { status: 201 });
    }),
    http.put('*/v1/time/employee-rules/:id', async ({ params, request }) => {
      const rule = db.rules.find((item) => item.id === params.id);
      if (!rule) return errorBody(404, 'NOT_FOUND');
      Object.assign(rule, (await request.json()) as Schemas['EmployeeRuleDetails']);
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
