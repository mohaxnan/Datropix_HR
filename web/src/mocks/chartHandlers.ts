import { http, HttpResponse, type RequestHandler } from 'msw';
import type { Employee } from '@/modules/people/peopleTypes';
import type { ChartLevel, ChartNode, ChartPerson } from '@/modules/people/chart/chartApi';
import { errorBody } from './employeeFileHandlers';
import type { PeopleDb } from './peopleData';

/**
 * He heads a unit that has no parent unit: the top of the company, without a manager by design
 * (the server's `top_of_company`, q667-4).
 */
export function topOfCompany(people: PeopleDb, employee: Employee): boolean {
  return people.orgUnits.some((unit) => unit.parent_id === null && people.heads.get(unit.id)?.employee_id === employee.id);
}

/**
 * The people chart (T-0263 S2) for the MSW mock: SYNTHETIC data, the server's rules (`people::chart`). The
 * reader is the structure overview's (`people.structure.limited` = he reads only the first half of the active
 * employees); a person out of reach, inactive or unknown answers 404.
 */
export function createChartHandlers(people: PeopleDb): RequestHandler[] {
  const find = (id: string | null | undefined) => people.employees.find((e) => e.id === id);
  const inReach = () => {
    const all = people.employees.filter((e) => e.status === 'ACTIVE');
    return people.structure?.limited ? all.slice(0, Math.ceil(all.length / 2)) : all;
  };
  const reachLimited = () => !!people.structure?.limited;
  const ref = ({ id, employee_code, full_name_ar, full_name_en }: Employee) => ({ id, employee_code, full_name_ar, full_name_en });
  const byCode = (a: Employee, b: Employee) => a.employee_code.localeCompare(b.employee_code);
  function node(e: Employee, reach: readonly Employee[]): ChartNode {
    const unit = people.orgUnits.find((u) => u.id === e.org_unit_id);
    const position = people.positions.find((p) => p.id === e.position_id);
    return {
      employee: ref(e),
      direct_reports: reach.filter((r) => r.manager_id === e.id).length,
      org_unit: unit ? { id: unit.id, name_ar: unit.name_ar, name_en: unit.name_en } : null,
      position: position ? { id: position.id, name_ar: position.title_ar, name_en: position.title_en } : null,
      top_of_company: topOfCompany(people, e),
    };
  }
  function level(rows: readonly Employee[], reach: readonly Employee[], url: URL): ChartLevel {
    const limit = Number(url.searchParams.get('limit') ?? 50);
    const from = Number(url.searchParams.get('cursor') ?? 0);
    const has_more = from + limit < rows.length;
    return {
      items: rows.slice(from, from + limit).map((e) => node(e, reach)),
      limited: reachLimited(),
      page: { has_more, next_cursor: has_more ? String(from + limit) : null },
    };
  }
  /** The person when he is an ACTIVE employee within reach; otherwise the 404 the server gives. */
  function target(id: string, reach: readonly Employee[]): Employee | Response {
    return reach.find((e) => e.id === id) ?? errorBody(404, 'NOT_FOUND');
  }

  return [
    http.get('*/v1/people/chart', ({ request }) => {
      const reach = inReach();
      const ids = new Set(reach.map((e) => e.id));
      const top = reach.filter((e) => !e.manager_id || !ids.has(e.manager_id)).sort(byCode);
      return HttpResponse.json(level(top, reach, new URL(request.url)));
    }),
    http.get('*/v1/people/chart/:id/reports', ({ request, params }) => {
      const reach = inReach();
      const person = target(String(params.id), reach);
      if (person instanceof Response) return person;
      const reports = reach.filter((e) => e.manager_id === person.id).sort(byCode);
      return HttpResponse.json(level(reports, reach, new URL(request.url)));
    }),
    http.get('*/v1/people/chart/:id', ({ params }) => {
      const reach = inReach();
      const person = target(String(params.id), reach);
      if (person instanceof Response) return person;
      // Names above, also beyond reach (q667-8); stops at a manager who left, and before a loop.
      const above: Employee[] = [];
      let manager = find(person.manager_id);
      while (manager && manager.status === 'ACTIVE' && manager.id !== person.id && !above.includes(manager)) {
        above.unshift(manager);
        manager = find(manager.manager_id);
      }
      const body: ChartPerson = { node: node(person, reach), above: above.map(ref), limited: reachLimited() };
      return HttpResponse.json(body);
    }),
  ];
}
