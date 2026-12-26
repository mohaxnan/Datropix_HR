import { addDays } from '@datropix/date-utils';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type {
  EmploymentChange,
  EmploymentChangeInput,
  EmploymentField,
  WorkLocation,
  WorkLocationHeadInput,
  WorkLocationInput,
} from '@/modules/people/job/jobApi';
import type { Employee } from '@/modules/people/peopleTypes';
import { applyPlaceArea, placeAreaRefusal, presentPlace } from './areaHandlers';
import { isSwitchedOff } from './catalogueHandlers';
import { errorBody } from './employeeFileHandlers';
import { fileCounts } from './filesHandlers';
import type { PeopleDb } from './peopleData';

/**
 * Dated job changes and work locations (T-0200) for the MSW mock: SYNTHETIC data, the server's rules
 * (`people::employment_changes`). Nothing is applied later on: the mock's day does not turn.
 */
export interface JobDb {
  locations: WorkLocation[];
  /** Work location per employee. */
  places: Map<string, string | null>;
  changes: EmploymentChange[];
}

const KEY = {
  ORG_UNIT: 'org_unit_id',
  POSITION: 'position_id',
  MANAGER: 'manager_id',
  WORK_LOCATION: 'work_location_id',
  BUSINESS_UNIT: 'business_unit_id',
  GRADE: 'grade_id',
} as const satisfies Record<EmploymentField, string>;
const EVENT = {
  ORG_UNIT: 'TRANSFER',
  POSITION: 'POSITION_CHANGE',
  MANAGER: 'MANAGER_CHANGE',
  WORK_LOCATION: 'TRANSFER',
  BUSINESS_UNIT: 'TRANSFER',
  GRADE: 'POSITION_CHANGE',
} as const;

type ValueName = EmploymentChange['changes'][number]['after_name'];
const placeName = (place: WorkLocation | undefined): ValueName => (place ? { name_ar: place.name_ar, name_en: place.name_en } : null);
const ref = ({ id, employee_code, full_name_ar, full_name_en }: Employee) => ({ id, employee_code, full_name_ar, full_name_en });
const location = (n: number, name_ar: string, name_en: string, city: string, status: WorkLocation['status'] = 'ACTIVE'): WorkLocation => ({
  id: `0e300000-0000-4000-8000-00000000000${n}`,
  code: `L${n}`,
  name_ar,
  name_en,
  city,
  status,
  active_employee_count: 0,
  head: null,
  version: 1,
});

/** Employee 1 moves to Jeddah next month; one change of employee 2 could not be done. */
export function createJobDb(employees: readonly Employee[], today: string): JobDb {
  const locations = [
    location(1, 'المقر الرئيسي', 'Head office', 'الرياض'),
    location(2, 'فرع جدة', 'Jeddah branch', 'جدة'),
    location(3, 'مستودع المثال', 'Example warehouse', 'الدمام', 'ARCHIVED'),
  ];
  const places = new Map<string, string | null>(employees.map((employee, index) => [employee.id, index % 3 === 2 ? null : locations[index % 2]!.id]));
  const [first, second, third] = employees;
  const base = { applied_at: null, cancelled_at: null, failure_code: null, created_at: '2026-01-02T09:00:00Z' };
  const changes: EmploymentChange[] = [];
  if (first && second) {
    changes.push({
      ...base,
      id: '0e400000-0000-4000-8000-000000000001',
      employee: ref(second),
      effective_date: addDays(today, 16),
      reason: 'افتتاح فرع جديد',
      requested_by: ref(first),
      status: 'SCHEDULED',
      changes: [
        {
          field: 'WORK_LOCATION',
          before: places.get(second.id) ?? null,
          before_name: placeName(locations.find((l) => l.id === places.get(second.id))),
          after: locations[0]!.id,
          after_name: placeName(locations[0]),
        },
      ],
    });
  }
  if (first && third) {
    changes.push({
      ...base,
      id: '0e400000-0000-4000-8000-000000000002',
      employee: ref(third),
      effective_date: addDays(today, -3),
      reason: 'إعادة توزيع الفريق',
      requested_by: ref(first),
      status: 'FAILED',
      failure_code: 'WORK_LOCATION_ARCHIVED',
      changes: [{ field: 'WORK_LOCATION', before: null, before_name: null, after: locations[2]!.id, after_name: placeName(locations[2]) }],
    });
  }
  return { locations, places, changes };
}

let sequence = 0;
const newId = (group: string) => `${group}-0000-4000-8000-${String(++sequence).padStart(12, '0')}`;

/**
 * The rules of one dated change (`people::employment_changes::create`): why it is refused, and making it.
 * Shared by the file's own change and the structure assignment (T-0263), as on the server.
 */
export function createJobEngine(people: PeopleDb) {
  const db = people.job;
  const find = (id: unknown) => people.employees.find((e) => e.id === id);
  const conflict = (field: string, code: string) => errorBody(409, 'CONFLICT', [{ field, code }]);
  const valueOf = (employee: Employee, field: EmploymentField) =>
    field === 'WORK_LOCATION' ? (db.places.get(employee.id) ?? null) : (employee[KEY[field] as Exclude<(typeof KEY)[EmploymentField], 'work_location_id'>] ?? null);
  function nameOf(field: EmploymentField, id: string | null): ValueName {
    if (field === 'WORK_LOCATION') return placeName(db.locations.find((l) => l.id === id));
    if (field === 'ORG_UNIT') {
      const unit = people.orgUnits.find((u) => u.id === id);
      return unit ? { name_ar: unit.name_ar, name_en: unit.name_en } : null;
    }
    if (field === 'POSITION') {
      const position = people.positions.find((p) => p.id === id);
      return position ? { name_ar: position.title_ar, name_en: position.title_en } : null;
    }
    if (field === 'BUSINESS_UNIT' || field === 'GRADE') {
      const list: ReadonlyArray<{ id: string; name_ar: string; name_en: string }> = field === 'BUSINESS_UNIT' ? people.catalogues.units : people.catalogues.grades;
      const value = list.find((item) => item.id === id);
      return value ? { name_ar: value.name_ar, name_en: value.name_en } : null;
    }
    const manager = find(id);
    return manager ? { name_ar: manager.full_name_ar, name_en: manager.full_name_en } : null;
  }

  function apply(employee: Employee, change: EmploymentChange) {
    for (const { field, after } of change.changes) {
      if (field === 'WORK_LOCATION') db.places.set(employee.id, after);
      else people.employees = people.employees.map((e) => (e.id === employee.id ? { ...e, [KEY[field]]: after } : e));
      people.events.set(employee.id, [
        {
          id: newId('0f300000'),
          employee_id: employee.id,
          event_type: EVENT[field],
          effective_date: change.effective_date,
          changes: change.changes.filter((c) => c.field === field).map((c) => ({ field: KEY[field], before: c.before, after: c.after })),
          created_at: change.created_at,
          reason: change.reason,
          employment_change_id: change.id,
        },
        ...(people.events.get(employee.id) ?? []),
      ]);
    }
  }

  function refusal(employee: Employee, input: EmploymentChangeInput): Response | null {
    const { changes, effective_date: date } = input;
    if (date > addDays(people.today, 366)) return errorBody(400, 'VALIDATION_FAILED', [{ field: 'effective_date', code: 'TOO_FAR_AHEAD' }]);
    // The signed-in mock user is employee 0.
    if (employee.id === people.employees[0]?.id) return conflict('employee_id', 'OWN_RECORD');
    if (employee.status !== 'ACTIVE') return conflict('status', 'INACTIVE');
    if (date < employee.hire_date) return errorBody(400, 'VALIDATION_FAILED', [{ field: 'effective_date', code: 'BEFORE_HIRE_DATE' }]);
    const at = (index: number) => `changes[${index}].value`;
    for (const [index, { field, value }] of changes.entries()) {
      const waiting = db.changes.some(
        (c) => c.employee.id === employee.id && c.status === 'SCHEDULED' && c.effective_date === date && c.changes.some((x) => x.field === field),
      );
      if (waiting) return conflict(at(index), 'ALREADY_WAITING');
      const later = (people.events.get(employee.id) ?? []).some((e) => e.effective_date > date && e.changes.some((x) => x.field === KEY[field]));
      if (later) return conflict(at(index), 'LATER_CHANGE');
      if (field === 'MANAGER' && value) {
        if (find(value)?.status !== 'ACTIVE') return conflict(at(index), 'MANAGER_INACTIVE');
        for (let above: string | null | undefined = value; above; above = find(above)?.manager_id) {
          if (above === employee.id) return conflict(at(index), 'MANAGER_CYCLE');
        }
      }
      if (field === 'WORK_LOCATION' && value && db.locations.find((l) => l.id === value)?.status !== 'ACTIVE') {
        return conflict(at(index), 'WORK_LOCATION_ARCHIVED');
      }
      // T-0249 S1: a switched-off business unit or grade takes nobody new (his own value is NO_CHANGE below).
      if ((field === 'BUSINESS_UNIT' || field === 'GRADE') && value !== valueOf(employee, field) && isSwitchedOff(people, field, value)) {
        return conflict(at(index), 'VALUE_INACTIVE');
      }
      if (valueOf(employee, field) === value) return errorBody(400, 'VALIDATION_FAILED', [{ field: at(index), code: 'NO_CHANGE' }]);
    }
    return null;
  }

  /** Makes a change that passed `refusal`: done at once up to today, else it waits. */
  function create(employee: Employee, input: EmploymentChangeInput): EmploymentChange {
    const now = new Date().toISOString();
    const atOnce = input.effective_date <= people.today;
    const change: EmploymentChange = {
      id: newId('0e500000'),
      employee: ref(employee),
      effective_date: input.effective_date,
      reason: input.reason,
      requested_by: people.employees[0] ? ref(people.employees[0]) : null,
      created_at: now,
      applied_at: atOnce ? now : null,
      cancelled_at: null,
      failure_code: null,
      status: atOnce ? 'APPLIED' : 'SCHEDULED',
      changes: input.changes.map(({ field, value }) => {
        const before = valueOf(employee, field);
        return { field, before, before_name: nameOf(field, before), after: value, after_name: nameOf(field, value) };
      }),
    };
    db.changes.push(change);
    if (atOnce) apply(employee, change);
    return change;
  }

  return { find, valueOf, refusal, create };
}

export function createJobHandlers(people: PeopleDb): RequestHandler[] {
  const db = people.job;
  const { find, valueOf, refusal, create } = createJobEngine(people);
  const counted = (change: EmploymentChange): EmploymentChange => ({ ...change, ...fileCounts(people.files, 'employment_change_paper', change.id) });
  const notFound = () => errorBody(404, 'NOT_FOUND');
  const conflict = (field: string, code: string) => errorBody(409, 'CONFLICT', [{ field, code }]);

  return [
    http.get('*/v1/people/employment-changes', ({ request }) => {
      const url = new URL(request.url);
      const status = url.searchParams.get('status');
      const items = db.changes.filter((c) => !status || c.status === status).sort((a, b) => a.effective_date.localeCompare(b.effective_date));
      const limit = Number(url.searchParams.get('limit') ?? 50);
      const from = Number(url.searchParams.get('cursor') ?? 0);
      const has_more = from + limit < items.length;
      return HttpResponse.json({
        items: items.slice(from, from + limit).map(counted),
        page: { has_more, next_cursor: has_more ? String(from + limit) : null },
      });
    }),
    http.get('*/v1/people/employees/:id/employment-changes', ({ params }) => {
      const employee = find(params.id);
      if (!employee) return notFound();
      return HttpResponse.json({
        current: {
          org_unit_id: employee.org_unit_id,
          position_id: employee.position_id,
          manager_id: employee.manager_id,
          work_location_id: valueOf(employee, 'WORK_LOCATION'),
          business_unit_id: valueOf(employee, 'BUSINESS_UNIT'),
          grade_id: valueOf(employee, 'GRADE'),
        },
        items: db.changes.filter((c) => c.employee.id === employee.id).sort((a, b) => b.effective_date.localeCompare(a.effective_date)).map(counted),
      });
    }),
    http.post('*/v1/people/employees/:id/employment-changes', async ({ params, request }) => {
      const employee = find(params.id);
      if (!employee) return notFound();
      const input = (await request.json()) as EmploymentChangeInput;
      const refused = refusal(employee, input);
      if (refused) return refused;
      return HttpResponse.json(create(employee, input), { status: 201 });
    }),
    http.post('*/v1/people/employees/:id/employment-changes/:change/cancel', ({ params }) => {
      const change = db.changes.find((c) => c.id === params.change && c.employee.id === params.id);
      if (!change) return notFound();
      if (change.status !== 'SCHEDULED') return conflict('status', 'NOT_SCHEDULED');
      change.status = 'CANCELLED';
      change.cancelled_at = new Date().toISOString();
      return HttpResponse.json(change);
    }),
    http.get('*/v1/people/work-locations', () => {
      const count = (id: string) => people.employees.filter((e) => e.status === 'ACTIVE' && db.places.get(e.id) === id).length;
      const items = db.locations
        .map((l) => ({ ...presentPlace(people.catalogues, l), active_employee_count: count(l.id) }))
        .sort((a, b) => a.status.localeCompare(b.status) || a.name_ar.localeCompare(b.name_ar, 'ar'));
      return HttpResponse.json({ items });
    }),
    http.post('*/v1/people/work-locations', async ({ request }) => {
      const input = (await request.json()) as WorkLocationInput;
      if (input.code && db.locations.some((l) => l.code === input.code)) return conflict('code', 'DUPLICATE');
      const refused = placeAreaRefusal(people.catalogues, input, null);
      if (refused) return refused;
      const created: WorkLocation = {
        name_ar: input.name_ar,
        name_en: input.name_en,
        status: input.status,
        city: input.city ?? null,
        code: input.code ?? null,
        id: newId('0e600000'),
        active_employee_count: 0,
        head: null,
        version: 1,
      };
      db.locations.push(created);
      applyPlaceArea(people.catalogues, input, created);
      return HttpResponse.json(presentPlace(people.catalogues, created), { status: 201 });
    }),
    http.put('*/v1/people/work-locations/:location', async ({ params, request }) => {
      const placed = (await request.json()) as WorkLocationInput;
      const base = db.locations.find((l) => l.id === params.location);
      if (!base) return notFound();
      if (placed.code && db.locations.some((l) => l.code === placed.code && l.id !== base.id)) return conflict('code', 'DUPLICATE');
      const refused = placeAreaRefusal(people.catalogues, placed, base.id);
      if (refused) return refused;
      const fields = { code: placed.code ?? null, name_ar: placed.name_ar, name_en: placed.name_en, city: placed.city ?? null, status: placed.status };
      Object.assign(base, fields, { version: (base.version ?? 1) + 1 });
      applyPlaceArea(people.catalogues, placed, base);
      return HttpResponse.json(presentPlace(people.catalogues, base));
    }),
    // T-0236: the manager of a place (`people::work_locations::set_head`).
    http.put('*/v1/people/work-locations/:location/head', async ({ params, request }) => {
      const input = (await request.json()) as WorkLocationHeadInput;
      const base = db.locations.find((l) => l.id === params.location);
      if (!base) return notFound();
      if (input.expected_version !== (base.version ?? 1)) return conflict('expected_version', 'STALE_VERSION');
      const invalid = (field: string, code: string) => errorBody(400, 'VALIDATION_FAILED', [{ field, code }]);
      if (input.employee_id === null) {
        if (input.since) return invalid('since', 'NOT_ALLOWED');
        Object.assign(base, { head: null, version: (base.version ?? 1) + 1 });
        return HttpResponse.json(base);
      }
      const employee = find(input.employee_id);
      if (!employee) return invalid('employee_id', 'NOT_FOUND');
      if (employee.status !== 'ACTIVE') return invalid('employee_id', 'INACTIVE');
      const kept = base.head?.employee.id === employee.id ? base.head.since : people.today;
      const since = input.since ?? kept;
      if (since > people.today) return invalid('since', 'IN_THE_FUTURE');
      if (since < employee.hire_date) return invalid('since', 'BEFORE_HIRE_DATE');
      Object.assign(base, { head: { employee: ref(employee), issue: null, since }, version: (base.version ?? 1) + 1 });
      return HttpResponse.json(base);
    }),
  ];
}
