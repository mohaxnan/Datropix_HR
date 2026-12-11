import { daysBetween } from '@datropix/date-utils';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type { Employee, EmployeeInput, EmployeeSummary, ExpiringDocument, NamedRef } from '@/modules/people/peopleTypes';
import { MOCK_LEGAL_ENTITIES, MOCK_ORG_UNITS, MOCK_POSITIONS, type PeopleDb, createPeopleDb } from './peopleData';

/**
 * MSW handlers for the people API — the web draft of T-0117 (paths in `peopleApi.ts`). `*` matches any
 * origin, so the same handlers serve tests (`http://api.test`) and the mock dev server.
 */

function errorBody(status: number, code: string, details: Array<{ field: string; code: string }> = []) {
  return HttpResponse.json(
    { error: { code, message: code, request_id: '0b8e6f5c-1d2a-4c3b-9e8f-7a6b5c4d3e2f', details } },
    { status },
  );
}

function summary(employee: Employee): EmployeeSummary {
  const { id, employee_code, full_name_ar, full_name_en, status, hire_date, legal_entity, org_unit, position } = employee;
  return { id, employee_code, full_name_ar, full_name_en, status, hire_date, legal_entity, org_unit, position };
}

function page<T>(items: T[], url: URL) {
  const limit = Math.min(Number(url.searchParams.get('limit') ?? 25) || 25, 100);
  const offset = Number(url.searchParams.get('cursor') ?? 0) || 0;
  const slice = items.slice(offset, offset + limit);
  const has_more = offset + limit < items.length;
  return { items: slice, page: { has_more, next_cursor: has_more ? String(offset + limit) : null } };
}

const named = (list: Array<{ id: string; name_ar: string; name_en: string }>, id: string | null): NamedRef | null => {
  const found = id ? list.find((item) => item.id === id) : undefined;
  return found ? { id: found.id, name_ar: found.name_ar, name_en: found.name_en } : null;
};

function applyInput(db: PeopleDb, input: EmployeeInput, base: Employee | null, id: string): Employee | Response {
  const duplicate = db.employees.find((e) => e.employee_code === input.employee_code && e.id !== id);
  if (duplicate) return errorBody(409, 'CONFLICT', [{ field: 'employee_code', code: 'DUPLICATE' }]);
  const legal = named(MOCK_LEGAL_ENTITIES, input.legal_entity_id);
  if (!legal) return errorBody(400, 'VALIDATION_FAILED', [{ field: 'legal_entity_id', code: 'INVALID' }]);
  const position = MOCK_POSITIONS.find((p) => p.id === input.position_id);
  const manager = db.employees.find((e) => e.id === input.manager_id);
  const fullAr = [input.first_name_ar, input.second_name_ar, input.third_name_ar, input.family_name_ar].filter(Boolean).join(' ');
  const fullEn = [input.first_name_en, input.second_name_en, input.third_name_en, input.family_name_en].filter(Boolean).join(' ');
  return {
    id,
    employee_code: input.employee_code,
    full_name_ar: fullAr,
    full_name_en: fullEn,
    first_name_ar: input.first_name_ar,
    second_name_ar: input.second_name_ar,
    third_name_ar: input.third_name_ar,
    family_name_ar: input.family_name_ar,
    first_name_en: input.first_name_en,
    second_name_en: input.second_name_en,
    third_name_en: input.third_name_en,
    family_name_en: input.family_name_en,
    gender: input.gender,
    birth_date: input.birth_date ? { gregorian: input.birth_date, hijri: null, calendar_source: 'GREGORIAN' } : null,
    nationality: input.nationality,
    marital_status: input.marital_status,
    mobile: input.mobile,
    work_email: input.work_email,
    id_type: input.id_type,
    id_number_last4: input.id_number ? input.id_number.slice(-4) : (base?.id_number_last4 ?? '0000'),
    iban_last4: input.iban ? input.iban.slice(-4) : (base?.iban_last4 ?? null),
    status: input.status,
    hire_date: input.hire_date,
    legal_entity: legal,
    org_unit: named(MOCK_ORG_UNITS, input.org_unit_id),
    position: position ? { id: position.id, name_ar: position.title_ar, name_en: position.title_en } : null,
    manager: manager
      ? { id: manager.id, employee_code: manager.employee_code, full_name_ar: manager.full_name_ar, full_name_en: manager.full_name_en }
      : null,
  };
}

export function createPeopleHandlers(db: PeopleDb = createPeopleDb()): RequestHandler[] {
  const find = (id: unknown) => db.employees.find((e) => e.id === id);
  return [
    http.get('*/v1/people/employees', ({ request }) => {
      const url = new URL(request.url);
      const q = (url.searchParams.get('q') ?? '').trim().toLowerCase();
      const legal = url.searchParams.get('legal_entity_id');
      const unitId = url.searchParams.get('org_unit_id');
      const status = url.searchParams.get('status');
      const manager = url.searchParams.get('manager_id');
      const matches = db.employees.filter(
        (e) =>
          (!q ||
            e.full_name_ar.toLowerCase().includes(q) ||
            e.full_name_en.toLowerCase().includes(q) ||
            e.employee_code.toLowerCase().includes(q)) &&
          (!legal || e.legal_entity.id === legal) &&
          (!unitId || e.org_unit?.id === unitId) &&
          (!status || e.status === status) &&
          (!manager || e.manager?.id === manager),
      );
      return HttpResponse.json(page(matches.map(summary), url));
    }),
    http.post('*/v1/people/employees', async ({ request }) => {
      const input = (await request.json()) as EmployeeInput;
      const id = `em000000-0000-4000-8000-${String(db.employees.length + 1).padStart(12, '0')}`;
      const created = applyInput(db, input, null, id);
      if (created instanceof Response) return created;
      db.employees.push(created);
      return HttpResponse.json(created, { status: 201 });
    }),
    http.get('*/v1/people/employees/:id', ({ params }) => {
      const employee = find(params.id);
      return employee ? HttpResponse.json(employee) : errorBody(404, 'NOT_FOUND');
    }),
    http.put('*/v1/people/employees/:id', async ({ params, request }) => {
      const base = find(params.id);
      if (!base) return errorBody(404, 'NOT_FOUND');
      const updated = applyInput(db, (await request.json()) as EmployeeInput, base, base.id);
      if (updated instanceof Response) return updated;
      db.employees = db.employees.map((e) => (e.id === base.id ? updated : e));
      return HttpResponse.json(updated);
    }),
    http.get('*/v1/people/employees/:id/documents', ({ params }) =>
      find(params.id) ? HttpResponse.json({ items: db.documents.get(String(params.id)) ?? [] }) : errorBody(404, 'NOT_FOUND'),
    ),
    http.get('*/v1/people/employees/:id/contracts', ({ params }) =>
      find(params.id) ? HttpResponse.json({ items: db.contracts.get(String(params.id)) ?? [] }) : errorBody(404, 'NOT_FOUND'),
    ),
    http.get('*/v1/people/employees/:id/events', ({ params }) =>
      find(params.id) ? HttpResponse.json({ items: db.events.get(String(params.id)) ?? [] }) : errorBody(404, 'NOT_FOUND'),
    ),
    http.get('*/v1/people/org-units', () => HttpResponse.json({ items: MOCK_ORG_UNITS })),
    http.get('*/v1/people/positions', ({ request }) => HttpResponse.json(page(MOCK_POSITIONS, new URL(request.url)))),
    http.get('*/v1/people/documents/expiring', ({ request }) => {
      const within = Number(new URL(request.url).searchParams.get('within_days') ?? 60);
      const items: ExpiringDocument[] = [];
      for (const employee of db.employees) {
        if (employee.status === 'TERMINATED') continue;
        for (const document of db.documents.get(employee.id) ?? []) {
          if (!document.expiry_date) continue;
          if (daysBetween(db.today, document.expiry_date.gregorian) <= within) {
            items.push({
              document,
              employee: {
                id: employee.id,
                employee_code: employee.employee_code,
                full_name_ar: employee.full_name_ar,
                full_name_en: employee.full_name_en,
              },
            });
          }
        }
      }
      items.sort((a, b) => a.document.expiry_date!.gregorian.localeCompare(b.document.expiry_date!.gregorian));
      return HttpResponse.json({ items });
    }),
    // Legal entities (existing T-0092 endpoint) — only the fields the people screens read.
    http.get('*/v1/tenancy/legal-entities', () =>
      HttpResponse.json({
        items: MOCK_LEGAL_ENTITIES.map((entity) => ({ ...entity, status: 'ACTIVE' })),
        page: { has_more: false, next_cursor: null },
      }),
    ),
  ];
}
