import { http, HttpResponse, type RequestHandler } from 'msw';
import type { Area, AreaInput } from '@/modules/people/catalogues/cataloguesApi';
import type { WorkLocation, WorkLocationInput } from '@/modules/people/job/jobApi';
import { isNationalityCode } from '@/modules/people/nationalities';
import type { Employee } from '@/modules/people/peopleTypes';
import { namesRefusal } from './catalogueHandlers';
import { errorBody } from './employeeFileHandlers';
import type { PeopleDb } from './peopleData';

/**
 * The company's areas above its work locations (T-0249 S2) for the MSW mock: SYNTHETIC values, the server's
 * rules (`people::areas`, `people::work_locations`). The reader is the list's: `people.list.limited` = a reader
 * of only some employees (the first half of the active ones), who sees only their counts and managers and
 * may not write.
 */
export type StoredArea = Omit<Area, 'manager' | 'work_location_count' | 'active_employee_count'> & { manager_employee_id: string | null };

export interface AreaDb {
  areas: StoredArea[];
  /** The area of each work location that has one (location id → area id). */
  placeAreas: Map<string, string>;
}

const CREATED = '2026-01-01T09:00:00Z';
const areaId = (n: number) => `0e900000-0000-4000-8000-${String(n).padStart(12, '0')}`;

/** Central and Western (Saudi), a Gulf one with no place yet, and a switched-off one. */
export function createAreaDb(managerId: string | null): AreaDb {
  const area = (n: number, code: string | null, name_ar: string, name_en: string, country: string, active: boolean, manager: string | null): StoredArea => ({
    id: areaId(n),
    code,
    name_ar,
    name_en,
    country,
    active,
    manager_employee_id: manager,
    created_at: CREATED,
    updated_at: CREATED,
  });
  return {
    areas: [
      area(1, 'CEN', 'المنطقة الوسطى', 'Central region', 'SAU', true, managerId),
      area(2, 'WST', 'المنطقة الغربية', 'Western region', 'SAU', true, null),
      area(3, null, 'منطقة الإمارات', 'Emirates region', 'ARE', true, null),
      area(4, 'NTH', 'المنطقة الشمالية', 'Northern region', 'SAU', false, null),
    ],
    placeAreas: new Map(),
  };
}

/** The head office goes in Central, the Jeddah branch in Western; the closed warehouse in none. */
export function seedPlaceAreas(db: AreaDb, locations: readonly WorkLocation[]): void {
  const [first, second] = locations;
  if (first) db.placeAreas.set(first.id, areaId(1));
  if (second) db.placeAreas.set(second.id, areaId(2));
}

/** The area of a work location as its list shows it; null = none. */
export function locationArea(db: AreaDb, locationId: string | null | undefined): WorkLocation['area'] {
  const area = locationId ? db.areas.find((value) => value.id === db.placeAreas.get(locationId)) : undefined;
  return area ? { id: area.id, name_ar: area.name_ar, name_en: area.name_en, country: area.country, active: area.active } : null;
}

/** A work location as the server sends it: its area joined, its own zone or null. */
export const presentPlace = (db: AreaDb, place: WorkLocation): WorkLocation => ({ ...place, area: locationArea(db, place.id), time_zone: place.time_zone ?? null });

/** An IANA id the zone database knows (the server: the same characters, at most 64, known to `jiff`). */
function isTimeZone(zone: string): boolean {
  if (!/^[A-Za-z][A-Za-z0-9_+/-]{0,63}$/.test(zone)) return false;
  try {
    new Intl.DateTimeFormat('en', { timeZone: zone });
    return true;
  } catch {
    return false;
  }
}

/**
 * The area and the zone of a work location save (`area_id` / `time_zone` left out = unchanged). The area is
 * checked only when it is set or changed: 400 INVALID_REFERENCE / INACTIVE; a zone it does not know: 400
 * INVALID_FORMAT. Returns the refusal, or applies both to the place.
 */
export function placeAreaRefusal(db: AreaDb, input: WorkLocationInput, placeId: string | null): Response | null {
  const zone = input.time_zone?.trim();
  if (zone && !isTimeZone(zone)) return errorBody(400, 'VALIDATION_FAILED', [{ field: 'time_zone', code: 'INVALID_FORMAT' }]);
  const before = placeId ? (db.placeAreas.get(placeId) ?? null) : null;
  const wanted = input.area_id === undefined ? before : input.area_id;
  if (wanted && wanted !== before) {
    const area = db.areas.find((value) => value.id === wanted);
    if (!area) return errorBody(400, 'VALIDATION_FAILED', [{ field: 'area_id', code: 'INVALID_REFERENCE' }]);
    if (!area.active) return errorBody(400, 'VALIDATION_FAILED', [{ field: 'area_id', code: 'INACTIVE' }]);
  }
  return null;
}

/** After a save that passed `placeAreaRefusal`: the area and the zone the place now has. */
export function applyPlaceArea(db: AreaDb, input: WorkLocationInput, place: WorkLocation): void {
  if (input.area_id !== undefined) {
    if (input.area_id) db.placeAreas.set(place.id, input.area_id);
    else db.placeAreas.delete(place.id);
  }
  if (input.time_zone !== undefined) place.time_zone = input.time_zone?.trim() || null;
}

let sequence = 0;

export function createAreaHandlers(people: PeopleDb): RequestHandler[] {
  const db = () => people.catalogues;
  const limited = () => Boolean(people.list.limited);
  const inReach = (): Employee[] => {
    const all = people.employees.filter((e) => e.status === 'ACTIVE');
    return limited() ? all.slice(0, Math.ceil(all.length / 2)) : all;
  };
  const forbidden = () => (limited() ? errorBody(403, 'FORBIDDEN') : null);
  const invalid = (field: string, code: string) => errorBody(400, 'VALIDATION_FAILED', [{ field, code }]);
  const placesIn = (id: string) => [...db().placeAreas.values()].filter((value) => value === id).length;

  function present(area: StoredArea): Area {
    const reach = inReach();
    const found = people.employees.find((e) => e.id === area.manager_employee_id);
    const manager = found && (!limited() || reach.some((e) => e.id === found.id)) ? found : null;
    return {
      id: area.id,
      code: area.code,
      name_ar: area.name_ar,
      name_en: area.name_en,
      country: area.country,
      active: area.active,
      created_at: area.created_at,
      updated_at: area.updated_at,
      manager: manager ? { id: manager.id, employee_code: manager.employee_code, full_name_ar: manager.full_name_ar, full_name_en: manager.full_name_en } : null,
      work_location_count: placesIn(area.id),
      active_employee_count: reach.filter((e) => {
        const place = people.job.places.get(e.id);
        return place ? db().placeAreas.get(place) === area.id : false;
      }).length,
    };
  }

  function save(input: AreaInput, base: StoredArea | null): Response {
    const refused = forbidden() ?? namesRefusal(input, db().areas, base?.id);
    if (refused) return refused;
    const country = input.country.trim();
    if (!/^[A-Z]{3}$/.test(country) || !isNationalityCode(country)) return invalid('country', 'INVALID_VALUE');
    const wanted = input.manager_employee_id ?? null;
    if (wanted && wanted !== base?.manager_employee_id) {
      const manager = people.employees.find((e) => e.id === wanted);
      if (!manager) return invalid('manager_employee_id', 'INVALID_REFERENCE');
      if (manager.status !== 'ACTIVE') return invalid('manager_employee_id', 'INACTIVE');
    }
    const now = new Date().toISOString();
    const saved: StoredArea = {
      id: base?.id ?? areaId(1000 + ++sequence),
      code: input.code?.trim() || null,
      name_ar: input.name_ar.trim(),
      name_en: input.name_en.trim(),
      country,
      manager_employee_id: wanted,
      active: input.active,
      created_at: base?.created_at ?? now,
      updated_at: now,
    };
    db().areas = base ? db().areas.map((area) => (area.id === base.id ? saved : area)) : [...db().areas, saved];
    return HttpResponse.json(present(saved), { status: base ? 200 : 201 });
  }

  return [
    http.get('*/v1/people/areas', () => {
      const items = [...db().areas].sort((a, b) => Number(b.active) - Number(a.active) || a.name_ar.localeCompare(b.name_ar, 'ar')).map(present);
      return HttpResponse.json({ items, limited: limited() });
    }),
    http.post('*/v1/people/areas', async ({ request }) => save((await request.json()) as AreaInput, null)),
    http.put('*/v1/people/areas/:id', async ({ params, request }) => {
      const base = db().areas.find((area) => area.id === params.id);
      if (!base) return errorBody(404, 'NOT_FOUND');
      return save((await request.json()) as AreaInput, base);
    }),
    http.delete('*/v1/people/areas/:id', ({ params }) => {
      const refused = forbidden();
      if (refused) return refused;
      const base = db().areas.find((area) => area.id === params.id);
      if (!base) return errorBody(404, 'NOT_FOUND');
      // A work location in it, also a closed one.
      if (placesIn(base.id) > 0) return errorBody(409, 'CONFLICT', [{ field: 'id', code: 'IN_USE' }]);
      db().areas = db().areas.filter((area) => area.id !== base.id);
      return new HttpResponse(null, { status: 204 });
    }),
  ];
}
