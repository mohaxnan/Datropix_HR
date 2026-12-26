import { addDays } from '@datropix/date-utils';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type { Employee } from '@/modules/people/peopleTypes';
import type {
  StructureAssignInput,
  StructureAssignRow,
  StructureGap,
  StructureGapRow,
  StructureOverview,
} from '@/modules/people/structure/structureApi';
import { topOfCompany } from './chartHandlers';
import { unitsWithoutHead } from './departmentHeads';
import { errorBody } from './employeeFileHandlers';
import { createJobEngine } from './jobChangeHandlers';
import type { PeopleDb } from './peopleData';

/**
 * The structure overview, its gaps and the assignment in place (T-0263 S1) for the MSW mock: SYNTHETIC data,
 * the server's rules (`people::structure`). `limited` = a reader of only some employees: here the first half.
 */
export interface StructureMock {
  limited?: boolean;
  /** Every assignment body the mock received. */
  seen: StructureAssignInput[];
}

const GAPS: readonly StructureGap[] = ['WITHOUT_MANAGER', 'WITHOUT_ORG_UNIT', 'WITHOUT_WORK_LOCATION'];

export function createStructureHandlers(people: PeopleDb): RequestHandler[] {
  // Read on each request: a test may set `people.structure` after the handlers are made.
  const state = (): StructureMock => (people.structure ??= { seen: [] });
  const engine = createJobEngine(people);
  const find = (id: string | null) => people.employees.find((e) => e.id === id);
  const active = (e: Employee | undefined) => e?.status === 'ACTIVE';
  const openPlaces = () => people.job.locations.filter((place) => place.status === 'ACTIVE');
  const inReach = () => {
    const all = people.employees.filter(active);
    return state().limited ? all.slice(0, Math.ceil(all.length / 2)) : all;
  };
  function lacks(gap: StructureGap, e: Employee): boolean {
    if (gap === 'WITHOUT_MANAGER') return !e.manager_id || !active(find(e.manager_id));
    if (gap === 'WITHOUT_ORG_UNIT') return !e.org_unit_id;
    return openPlaces().length > 0 && !people.job.places.get(e.id);
  }
  const ref = ({ id, employee_code, full_name_ar, full_name_en }: Employee) => ({ id, employee_code, full_name_ar, full_name_en });
  function row(e: Employee): StructureGapRow {
    const unit = people.orgUnits.find((u) => u.id === e.org_unit_id);
    const position = people.positions.find((p) => p.id === e.position_id);
    const place = people.job.locations.find((l) => l.id === people.job.places.get(e.id));
    const manager = find(e.manager_id);
    return {
      employee: ref(e),
      hire_date: e.hire_date,
      manager: manager ? ref(manager) : null,
      org_unit: unit ? { id: unit.id, name_ar: unit.name_ar, name_en: unit.name_en } : null,
      position: position ? { id: position.id, name_ar: position.title_ar, name_en: position.title_en } : null,
      work_location: place ? { id: place.id, name_ar: place.name_ar, name_en: place.name_en } : null,
      top_of_company: topOfCompany(people, e),
    };
  }

  return [
    http.get('*/v1/people/structure', () => {
      const reach = inReach();
      const count = (gap: StructureGap) => reach.filter((e) => lacks(gap, e)).length;
      const wide = !state().limited;
      const body: StructureOverview = {
        employees: reach.length,
        limited: !wide,
        without_manager: count('WITHOUT_MANAGER'),
        without_manager_top: reach.filter((e) => lacks('WITHOUT_MANAGER', e) && topOfCompany(people, e)).length,
        without_org_unit: count('WITHOUT_ORG_UNIT'),
        without_work_location: count('WITHOUT_WORK_LOCATION'),
        org_units: wide ? people.orgUnits.length : null,
        positions: wide ? people.positions.length : null,
        work_locations: wide ? openPlaces().length : null,
        org_units_without_head: wide ? unitsWithoutHead(people).length : null,
      };
      return HttpResponse.json(body);
    }),
    http.get('*/v1/people/structure/gaps', ({ request }) => {
      const url = new URL(request.url);
      const gap = GAPS.find((known) => known === url.searchParams.get('gap'));
      if (!gap) return errorBody(400, 'VALIDATION_FAILED', [{ field: 'gap', code: 'INVALID_VALUE' }]);
      const items = inReach()
        .filter((e) => lacks(gap, e))
        .sort((a, b) => a.employee_code.localeCompare(b.employee_code))
        .map(row);
      const limit = Number(url.searchParams.get('limit') ?? 50);
      const from = Number(url.searchParams.get('cursor') ?? 0);
      const has_more = from + limit < items.length;
      return HttpResponse.json({
        items: items.slice(from, from + limit),
        limited: !!state().limited,
        page: { has_more, next_cursor: has_more ? String(from + limit) : null },
      });
    }),
    http.post('*/v1/people/structure/assign', async ({ request }) => {
      const input = (await request.json()) as StructureAssignInput;
      state().seen.push(input);
      if (state().limited) return errorBody(403, 'FORBIDDEN');
      const problems: Array<{ field: string; code: string }> = [];
      const ids = input.employee_ids;
      if (ids.length === 0) problems.push({ field: 'employee_ids', code: 'REQUIRED' });
      else if (ids.length > 100) problems.push({ field: 'employee_ids', code: 'TOO_MANY' });
      else if (new Set(ids).size !== ids.length) problems.push({ field: 'employee_ids', code: 'DUPLICATE' });
      const reason = input.reason.trim().length;
      if (reason < 3 || reason > 500) problems.push({ field: 'reason', code: 'INVALID_VALUE' });
      if (input.effective_date > addDays(people.today, 366)) problems.push({ field: 'effective_date', code: 'TOO_FAR_AHEAD' });
      const known =
        input.field === 'ORG_UNIT'
          ? people.orgUnits.some((u) => u.id === input.value)
          : input.field === 'POSITION'
            ? people.positions.some((p) => p.id === input.value)
            : input.field === 'WORK_LOCATION'
              ? people.job.locations.some((l) => l.id === input.value)
              : input.field === 'BUSINESS_UNIT'
                ? people.catalogues.units.some((u) => u.id === input.value)
                : input.field === 'GRADE'
                  ? people.catalogues.grades.some((g) => g.id === input.value)
                  : Boolean(find(input.value));
      if (!known) problems.push({ field: 'value', code: 'INVALID_REFERENCE' });
      if (problems.length > 0) return errorBody(400, 'VALIDATION_FAILED', problems);

      const change = { effective_date: input.effective_date, reason: input.reason.trim(), changes: [{ field: input.field, value: input.value }] };
      const items: StructureAssignRow[] = [];
      for (const id of ids) {
        const employee = find(id);
        const refused = employee ? engine.refusal(employee, change) : errorBody(404, 'NOT_FOUND');
        if (refused || !employee) {
          const body = (await refused?.json()) as { error: { code: string; details: Array<{ field: string; code: string }> } } | undefined;
          const detail = body?.error.details[0];
          items.push({
            employee_id: id,
            outcome: 'REFUSED',
            change_id: null,
            change_status: null,
            error_code: detail?.code ?? body?.error.code ?? 'NOT_FOUND',
            error_field: detail ? (detail.field.startsWith('changes') ? 'value' : detail.field) : null,
          });
          continue;
        }
        const made = engine.create(employee, change);
        items.push({ employee_id: id, outcome: 'DONE', change_id: made.id, change_status: made.status, error_code: null, error_field: null });
      }
      const done = items.filter((item) => item.outcome === 'DONE').length;
      return HttpResponse.json({ items, done, refused: items.length - done });
    }),
  ];
}
