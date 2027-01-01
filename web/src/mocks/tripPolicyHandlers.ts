import { http, HttpResponse } from 'msw';
import type { TripCandidate, TripCandidatePage, TripCity, TripPolicy, TripPolicyInput, TripPolicySummary, TripPolicyUpdate } from '@/modules/payroll/payrollTypes';
import { nameKey } from '@/modules/payroll/entryName';
import type { PeopleDb } from './peopleData';
import { MOCK_LEGAL_ENTITIES } from './peopleData';

/** The business trip policies of the mock company (T-0283), with the rules of `payroll::trip_policies`. */
export interface TripsMock {
  cities: TripCity[];
  policies: Array<Omit<TripPolicy, 'destinations' | 'employees'> & { destinations: TripPolicyInput['destinations']; employees: string[] }>;
  mayChange: boolean;
  /** The reader has `people.employee.read`: grades and locations are for him. */
  readsPeople: boolean;
  seq: number;
}
export const createTripsMock = (): TripsMock => ({ cities: [], policies: [], mayChange: true, readsPeople: true, seq: 0 });
export const tripId = (db: TripsMock, kind: 'c' | 'd') => `0${kind}830000-0000-4000-8000-${String((db.seq += 1)).padStart(12, '0')}`;

interface Named {
  id: string;
  name_ar: string;
  name_en: string;
}
export interface TripMockPerson extends Pick<TripCandidate, 'employee' | 'active'> {
  work_location: Named | null;
  org_unit: Named | null;
  grade: Named | null;
  position: Named | null;
  legal_entity: Named | null;
}

export function tripPeople(db: PeopleDb): TripMockPerson[] {
  const find = (list: readonly Named[], id: string | null | undefined) => list.find((one) => one.id === id) ?? null;
  return db.employees
    .map((one) => ({
      employee: { id: one.id, employee_code: one.employee_code, full_name_ar: one.full_name_ar, full_name_en: one.full_name_en },
      active: one.status === 'ACTIVE',
      work_location: find(db.job.locations, db.job.places.get(one.id)),
      org_unit: find(db.orgUnits, one.org_unit_id),
      grade: find(db.catalogues.grades, one.grade_id),
      position: find(db.positions.map(({ id, title_ar, title_en }) => ({ id, name_ar: title_ar, name_en: title_en })), one.position_id),
      legal_entity: find(MOCK_LEGAL_ENTITIES, one.legal_entity_id),
    }));
}

type Problem = { field: string; code: string };
const refused = (status: 400 | 403 | 404 | 409, details: Problem[] = []) =>
  HttpResponse.json({ error: { code: status === 403 ? 'FORBIDDEN' : status === 404 ? 'NOT_FOUND' : status === 409 ? 'CONFLICT' : 'VALIDATION_FAILED', message: 'mock', request_id: 'mock', details } }, { status });
const STALE = { field: 'expected_version', code: 'STALE_VERSION' };
const clean = (name: string) => name.trim().replace(/\s+/g, ' ');
function nameProblems(name: string): Problem[] {
  const code = !clean(name) ? 'REQUIRED' : [...clean(name)].length > 100 ? 'TOO_LONG' : !/[\p{L}\p{N}]/u.test(name) ? 'INVALID_VALUE' : null;
  return code ? [{ field: 'name', code }] : [];
}
const FILTERS = [
  ['work_location_id', 'work_location', 'work_locations'],
  ['org_unit_id', 'org_unit', 'org_units'],
  ['grade_id', 'grade', 'grades'],
  ['position_id', 'position', 'positions'],
  ['legal_entity_id', 'legal_entity', 'legal_entities'],
] as const;

export function tripPolicyHandlers(db: TripsMock, people: () => readonly TripMockPerson[]) {
  const byCode = (a: TripMockPerson, b: TripMockPerson) => a.employee.employee_code.localeCompare(b.employee.employee_code);
  const shown = (policy: TripsMock['policies'][number]): TripPolicy => ({
    ...policy,
    destinations: policy.destinations.map((one) => ({ ...one, city_name: db.cities.find(({ id }) => id === one.city_id)!.name, total: one.accommodation + one.transport + one.food })),
    employees: people().filter(({ employee }) => policy.employees.includes(employee.id)).toSorted(byCode).map(({ employee, active }) => ({ employee, active })),
  });
  const listed = (policy: TripsMock['policies'][number]): TripPolicySummary => {
    const { employees, ...rest } = shown(policy);
    return { ...rest, employee_count: employees.length };
  };

  /** What is wrong with the values themselves; looked at before the version. */
  function misshaped(input: TripPolicyInput) {
    const wrong = nameProblems(input.name);
    if (input.destinations.length > 200) wrong.push({ field: 'destinations', code: 'TOO_MANY' });
    if (wrong.length > 0) return refused(400, wrong);
    input.destinations.forEach((one, n) => {
      const say = (field: string, code: string) => wrong.push({ field: `destinations[${n}].${field}`, code });
      if (input.destinations.findIndex(({ city_id }) => city_id === one.city_id) < n) say('city_id', 'DUPLICATE');
      if (!Number.isInteger(one.travel_days) || one.travel_days < 0 || one.travel_days > 365) say('travel_days', 'OUT_OF_RANGE');
      for (const field of ['accommodation', 'transport', 'food'] as const) if (one[field] < 0 || one[field] > 1_000_000_000) say(field, 'OUT_OF_RANGE');
    });
    input.employee_ids.forEach((id, n) => {
      if (input.employee_ids.indexOf(id) < n) wrong.push({ field: `employee_ids[${n}]`, code: 'DUPLICATE' });
    });
    return wrong.length > 0 ? refused(400, wrong) : null;
  }
  /** What the other rows say; `own` = the policy that is changed. */
  function clash(input: TripPolicyInput, own: TripsMock['policies'][number] | null) {
    const wrong: Problem[] = [];
    const others = db.policies.filter((policy) => policy !== own);
    if (others.some(({ name }) => nameKey(name) === nameKey(input.name))) return refused(409, [{ field: 'name', code: 'NAME_TAKEN' }]);
    input.destinations.forEach(({ city_id }, n) => {
      if (!db.cities.some(({ id }) => id === city_id)) wrong.push({ field: `destinations[${n}].city_id`, code: 'NOT_FOUND' });
    });
    input.employee_ids.forEach((id, n) => {
      const person = people().find(({ employee }) => employee.id === id);
      if (!person || (!person.active && !own?.employees.includes(id))) wrong.push({ field: `employee_ids[${n}]`, code: 'NOT_FOUND' });
    });
    if (wrong.length > 0) return refused(400, wrong);
    input.employee_ids.forEach((id, n) => {
      if (others.some(({ employees }) => employees.includes(id))) wrong.push({ field: `employee_ids[${n}]`, code: 'IN_OTHER_POLICY' });
    });
    return wrong.length > 0 ? refused(409, wrong) : null;
  }
  const stored = ({ name, stay_basis, destinations, employee_ids }: TripPolicyInput) => ({ name: clean(name), stay_basis, destinations, employees: [...employee_ids].sort() });

  return [
    http.get('*/v1/payroll/trip-cities', () => HttpResponse.json({ items: db.cities.toSorted((a, b) => a.name.localeCompare(b.name)) })),
    http.post('*/v1/payroll/trip-cities', async ({ request }) => {
      const { name } = (await request.json()) as { name: string };
      const wrong = nameProblems(name);
      if (wrong.length > 0) return refused(400, wrong);
      if (db.cities.some((city) => nameKey(city.name) === nameKey(name))) return refused(409, [{ field: 'name', code: 'NAME_TAKEN' }]);
      const city = { id: tripId(db, 'c'), name: clean(name) };
      db.cities.push(city);
      return HttpResponse.json(city, { status: 201 });
    }),
    http.get('*/v1/payroll/trip-policies', () => HttpResponse.json({ items: db.policies.map(listed), may_change: db.mayChange })),
    http.get('*/v1/payroll/trip-policies/candidates', ({ request }) => {
      const query = new URL(request.url).searchParams;
      if (!db.readsPeople && (query.get('work_location_id') || query.get('grade_id'))) return refused(403);
      const own = db.policies.find(({ id }) => id === query.get('policy_id'));
      if (query.get('policy_id') && !own) return refused(404);
      const all = people().filter(({ active, employee }) => active || own?.employees.includes(employee.id)).toSorted(byCode);
      const q = query.get('q')?.trim().toLowerCase();
      const found = all.filter(
        (person) =>
          FILTERS.every(([filter, key]) => !query.get(filter) || person[key]?.id === query.get(filter)) &&
          (!q || [person.employee.employee_code, person.employee.full_name_ar, person.employee.full_name_en].some((text) => text.toLowerCase().includes(q))),
      );
      const after = query.get('cursor');
      const start = after ? found.findIndex(({ employee }) => employee.id === after) + 1 : 0;
      if (after && start === 0) return refused(400, [{ field: 'cursor', code: 'INVALID_VALUE' }]);
      const end = start + Number(query.get('limit') ?? 50);
      const items = found.slice(start, end).map(({ employee, active, position }): TripCandidate => {
        const other = db.policies.find((policy) => policy !== own && policy.employees.includes(employee.id));
        return { employee, active, job_title_ar: position?.name_ar ?? null, job_title_en: position?.name_en ?? null, other_policy: other ? { id: other.id, name: other.name } : null };
      });
      const options = Object.fromEntries(
        FILTERS.map(([, key, name]) => [name, !db.readsPeople && (key === 'grade' || key === 'work_location') ? null : [...new Map(all.flatMap((person) => (person[key] ? [[person[key].id, { id: person[key].id, name_ar: person[key].name_ar, name_en: person[key].name_en }] as const] : []))).values()].toSorted((a, b) => a.name_ar.localeCompare(b.name_ar))]),
      ) as unknown as TripCandidatePage['options'];
      const more = end < found.length;
      return HttpResponse.json({ total: found.length, items, options, page: { has_more: more, next_cursor: more ? items.at(-1)!.employee.id : null } });
    }),
    http.post('*/v1/payroll/trip-policies', async ({ request }) => {
      const input = (await request.json()) as TripPolicyInput;
      const wrong = misshaped(input) ?? clash(input, null);
      if (wrong) return wrong;
      const policy = { id: tripId(db, 'd'), version: 1, ...stored(input) };
      db.policies.push(policy);
      return HttpResponse.json(shown(policy), { status: 201 });
    }),
    http.get('*/v1/payroll/trip-policies/:id', ({ params }) => {
      const policy = db.policies.find(({ id }) => id === params.id);
      return policy ? HttpResponse.json(shown(policy)) : refused(404);
    }),
    http.put('*/v1/payroll/trip-policies/:id', async ({ params, request }) => {
      const input = (await request.json()) as TripPolicyUpdate;
      const wrong = misshaped(input);
      if (wrong) return wrong;
      const policy = db.policies.find(({ id }) => id === params.id);
      if (!policy) return refused(404);
      if (policy.version !== input.expected_version) return refused(409, [STALE]);
      const next = stored(input);
      if (JSON.stringify(stored({ ...policy, employee_ids: policy.employees })) === JSON.stringify(next)) return HttpResponse.json(shown(policy));
      const clashes = clash(input, policy);
      if (clashes) return clashes;
      Object.assign(policy, next, { version: policy.version + 1 });
      return HttpResponse.json(shown(policy));
    }),
    http.delete('*/v1/payroll/trip-policies/:id', ({ params, request }) => {
      const policy = db.policies.find(({ id }) => id === params.id);
      if (!policy) return refused(404);
      if (policy.version !== Number(new URL(request.url).searchParams.get('expected_version'))) return refused(409, [STALE]);
      db.policies.splice(db.policies.indexOf(policy), 1);
      return new HttpResponse(null, { status: 204 });
    }),
  ];
}
