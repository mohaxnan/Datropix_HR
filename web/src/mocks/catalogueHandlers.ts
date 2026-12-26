import { http, HttpResponse, type RequestHandler } from 'msw';
import type { BusinessUnit, BusinessUnitInput, Grade, GradeInput } from '@/modules/people/catalogues/cataloguesApi';
import type { Employee } from '@/modules/people/peopleTypes';
import type { AreaDb } from './areaHandlers';
import { errorBody } from './employeeFileHandlers';
import type { PeopleDb } from './peopleData';

/**
 * The company's business units and grades (T-0249 S1) for the MSW mock: SYNTHETIC values, the server's
 * rules (`people::business_units`, `people::grades`). The reader is the list's: `people.list.limited` = a
 * reader of only some employees (here the first half of the active ones), who sees only their counts and
 * managers and may not write (writes need the whole company).
 */
export interface StoredUnit {
  id: string;
  code: string | null;
  name_ar: string;
  name_en: string;
  manager_employee_id: string | null;
  active: boolean;
  created_at: string;
  updated_at: string;
}
export type StoredGrade = Omit<Grade, 'active_employee_count'>;

export interface CatalogueDb extends AreaDb {
  units: StoredUnit[];
  grades: StoredGrade[];
}

const CREATED = '2026-01-01T09:00:00Z';
const unitId = (n: number) => `0e700000-0000-4000-8000-${String(n).padStart(12, '0')}`;
const gradeId = (n: number) => `0e800000-0000-4000-8000-${String(n).padStart(12, '0')}`;

/** Two units that are on and one switched off; three grades on and one switched off; areas: `createAreaDb`. */
export function createCatalogueDb(managerId: string | null, areas: AreaDb): CatalogueDb {
  const unit = (n: number, code: string, name_ar: string, name_en: string, active: boolean, manager: string | null): StoredUnit => ({
    id: unitId(n),
    code,
    name_ar,
    name_en,
    manager_employee_id: manager,
    active,
    created_at: CREATED,
    updated_at: CREATED,
  });
  const grade = (n: number, name_ar: string, name_en: string, sort_order: number, active: boolean): StoredGrade => ({
    id: gradeId(n),
    code: `G${n}`,
    name_ar,
    name_en,
    sort_order,
    active,
    created_at: CREATED,
    updated_at: CREATED,
  });
  return {
    ...areas,
    units: [
      unit(1, 'RET', 'قطاع التجزئة', 'Retail sector', true, managerId),
      unit(2, 'WHS', 'قطاع الجملة', 'Wholesale sector', true, null),
      unit(3, 'PRJ', 'قطاع المشاريع', 'Projects sector', false, null),
    ],
    grades: [
      grade(1, 'الدرجة الأولى', 'Grade 1', 1, true),
      grade(2, 'الدرجة الثانية', 'Grade 2', 2, true),
      grade(3, 'الدرجة الثالثة', 'Grade 3', 3, true),
      grade(4, 'درجة متدرب', 'Trainee grade', 10, false),
    ],
  };
}

/** The seeded value of employee `index`: some have none, some have the switched-off one. */
export function seededCatalogueValues(db: CatalogueDb, index: number): Pick<Employee, 'business_unit_id' | 'grade_id'> {
  const unit = [db.units[0], db.units[1], undefined, db.units[2]][index % 4];
  const grade = [db.grades[0], db.grades[1], db.grades[2], db.grades[3], undefined][index % 5];
  return { business_unit_id: unit?.id ?? null, grade_id: grade?.id ?? null };
}

/** True when `id` names a value of the catalogue that is switched off (an unknown id is left to its reference check). */
export function isSwitchedOff(people: PeopleDb, field: 'BUSINESS_UNIT' | 'GRADE', id: string | null | undefined): boolean {
  if (!id) return false;
  const list: ReadonlyArray<{ id: string; active: boolean }> = field === 'BUSINESS_UNIT' ? people.catalogues.units : people.catalogues.grades;
  return list.find((value) => value.id === id)?.active === false;
}

/** The ladder place of a grade, as three digits (the server sorts the list by it). */
export function gradeOrderText(people: PeopleDb, id: string | null | undefined): string | null {
  const grade = people.catalogues.grades.find((value) => value.id === id);
  return grade ? String(grade.sort_order).padStart(3, '0') : null;
}

/**
 * The shared checks of a catalogue value (`people::catalogue_values`): both names 1–200, the code's form,
 * then a code another value has (409 DUPLICATE). null = fine.
 */
export function namesRefusal(
  input: { code?: string | null; name_ar: string; name_en: string },
  taken: ReadonlyArray<{ id: string; code: string | null }>,
  self?: string,
): Response | null {
  const problems: Array<{ field: string; code: string }> = [];
  for (const field of ['name_ar', 'name_en'] as const) {
    const length = input[field].trim().length;
    if (length === 0) problems.push({ field, code: 'REQUIRED' });
    else if (length > 200) problems.push({ field, code: 'TOO_LONG' });
  }
  const code = input.code?.trim() || null;
  if (code && !/^[0-9A-Za-z_-]{1,30}$/.test(code)) problems.push({ field: 'code', code: 'INVALID_FORMAT' });
  if (problems.length > 0) return errorBody(400, 'VALIDATION_FAILED', problems);
  if (code && taken.some((value) => value.code === code && value.id !== self)) return errorBody(409, 'CONFLICT', [{ field: 'code', code: 'DUPLICATE' }]);
  return null;
}

let sequence = 0;

export function createCatalogueHandlers(people: PeopleDb): RequestHandler[] {
  const db = () => people.catalogues;
  const limited = () => Boolean(people.list.limited);
  const inReach = (): Employee[] => {
    const all = people.employees.filter((e) => e.status === 'ACTIVE');
    return limited() ? all.slice(0, Math.ceil(all.length / 2)) : all;
  };
  const find = (id: string | null) => people.employees.find((e) => e.id === id);
  const invalid = (field: string, code: string) => errorBody(400, 'VALIDATION_FAILED', [{ field, code }]);
  const conflict = (field: string, code: string) => errorBody(409, 'CONFLICT', [{ field, code }]);
  const forbidden = () => (limited() ? errorBody(403, 'FORBIDDEN') : null);
  /** An employee or a dated change (also a past one) names it. */
  const inUse = (key: 'business_unit_id' | 'grade_id', field: 'BUSINESS_UNIT' | 'GRADE', id: string) =>
    people.employees.some((e) => e[key] === id) ||
    people.job.changes.some((change) => change.changes.some((moved) => moved.field === field && (moved.after === id || moved.before === id)));

  function presentUnit(unit: StoredUnit): BusinessUnit {
    const reach = inReach();
    const found = find(unit.manager_employee_id);
    const manager = found && (!limited() || reach.some((e) => e.id === found.id)) ? found : null;
    return {
      id: unit.id,
      code: unit.code,
      name_ar: unit.name_ar,
      name_en: unit.name_en,
      active: unit.active,
      created_at: unit.created_at,
      updated_at: unit.updated_at,
      manager: manager ? { id: manager.id, employee_code: manager.employee_code, full_name_ar: manager.full_name_ar, full_name_en: manager.full_name_en } : null,
      active_employee_count: reach.filter((e) => e.business_unit_id === unit.id).length,
    };
  }
  const presentGrade = (grade: StoredGrade): Grade => ({ ...grade, active_employee_count: inReach().filter((e) => e.grade_id === grade.id).length });

  function saveUnit(input: BusinessUnitInput, base: StoredUnit | null): Response {
    const refused = forbidden() ?? namesRefusal(input, db().units, base?.id);
    if (refused) return refused;
    const wanted = input.manager_employee_id ?? null;
    if (wanted && wanted !== base?.manager_employee_id) {
      const manager = find(wanted);
      if (!manager) return invalid('manager_employee_id', 'INVALID_REFERENCE');
      if (manager.status !== 'ACTIVE') return invalid('manager_employee_id', 'INACTIVE');
    }
    const now = new Date().toISOString();
    const saved: StoredUnit = {
      id: base?.id ?? unitId(1000 + ++sequence),
      code: input.code?.trim() || null,
      name_ar: input.name_ar.trim(),
      name_en: input.name_en.trim(),
      manager_employee_id: wanted,
      active: input.active,
      created_at: base?.created_at ?? now,
      updated_at: now,
    };
    db().units = base ? db().units.map((unit) => (unit.id === base.id ? saved : unit)) : [...db().units, saved];
    return HttpResponse.json(presentUnit(saved), { status: base ? 200 : 201 });
  }

  function saveGrade(input: GradeInput, base: StoredGrade | null): Response {
    const order = !Number.isInteger(input.sort_order) || input.sort_order < 1 || input.sort_order > 999;
    const refused = forbidden() ?? (order ? invalid('sort_order', 'INVALID_VALUE') : namesRefusal(input, db().grades, base?.id));
    if (refused) return refused;
    const now = new Date().toISOString();
    const saved: StoredGrade = {
      id: base?.id ?? gradeId(1000 + ++sequence),
      code: input.code?.trim() || null,
      name_ar: input.name_ar.trim(),
      name_en: input.name_en.trim(),
      sort_order: input.sort_order,
      active: input.active,
      created_at: base?.created_at ?? now,
      updated_at: now,
    };
    db().grades = base ? db().grades.map((grade) => (grade.id === base.id ? saved : grade)) : [...db().grades, saved];
    // q689-1: the server answers 0 people after an update; the screen reads the list again.
    return HttpResponse.json(base ? { ...saved, active_employee_count: 0 } : presentGrade(saved), { status: base ? 200 : 201 });
  }

  return [
    http.get('*/v1/people/business-units', () => {
      const items = [...db().units]
        .sort((a, b) => Number(b.active) - Number(a.active) || a.name_ar.localeCompare(b.name_ar, 'ar'))
        .map(presentUnit);
      return HttpResponse.json({ items, limited: limited() });
    }),
    http.post('*/v1/people/business-units', async ({ request }) => saveUnit((await request.json()) as BusinessUnitInput, null)),
    http.put('*/v1/people/business-units/:id', async ({ params, request }) => {
      const base = db().units.find((unit) => unit.id === params.id);
      if (!base) return errorBody(404, 'NOT_FOUND');
      return saveUnit((await request.json()) as BusinessUnitInput, base);
    }),
    http.delete('*/v1/people/business-units/:id', ({ params }) => {
      const refused = forbidden();
      if (refused) return refused;
      const base = db().units.find((unit) => unit.id === params.id);
      if (!base) return errorBody(404, 'NOT_FOUND');
      if (inUse('business_unit_id', 'BUSINESS_UNIT', base.id)) return conflict('id', 'IN_USE');
      db().units = db().units.filter((unit) => unit.id !== base.id);
      return new HttpResponse(null, { status: 204 });
    }),
    http.get('*/v1/people/grades', () => {
      const items = [...db().grades].sort((a, b) => a.sort_order - b.sort_order || a.name_ar.localeCompare(b.name_ar, 'ar')).map(presentGrade);
      return HttpResponse.json({ items, limited: limited() });
    }),
    http.post('*/v1/people/grades', async ({ request }) => saveGrade((await request.json()) as GradeInput, null)),
    http.put('*/v1/people/grades/:id', async ({ params, request }) => {
      const base = db().grades.find((grade) => grade.id === params.id);
      if (!base) return errorBody(404, 'NOT_FOUND');
      return saveGrade((await request.json()) as GradeInput, base);
    }),
    http.delete('*/v1/people/grades/:id', ({ params }) => {
      const refused = forbidden();
      if (refused) return refused;
      const base = db().grades.find((grade) => grade.id === params.id);
      if (!base) return errorBody(404, 'NOT_FOUND');
      if (inUse('grade_id', 'GRADE', base.id)) return conflict('id', 'IN_USE');
      db().grades = db().grades.filter((grade) => grade.id !== base.id);
      return new HttpResponse(null, { status: 204 });
    }),
  ];
}
