import { daysBetween, todayCivilDate } from '@datropix/date-utils';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type {
  EmployeeEntitlement,
  EmployeeEntitlementInput,
  EntitlementTerms,
  LeaveEntitlement,
  LeaveEntitlementChange,
  LeaveEntitlementInput,
  LeaveEntitlementRecalculation,
  LeaveEntitlementRecalculationInput,
  LeaveEntitlementRefusal,
} from '@/modules/leave/leaveTypes';
import type { Employee } from '@/modules/people/peopleTypes';

/**
 * MSW handlers for the T-0252 S1 entitlement routes (same paths and shapes as `contracts/openapi.yaml`): the company
 * list with one default, each employee's dated rows (terms copied when written), assign, and the recalculation with its
 * preview. The law's floor as the backend (`law::annual_floor`): 21 days a year, 30 from five years of service on.
 * The available balance is a simple accrual from the hire date (enough to show before / after). Synthetic data only.
 */

const pad = (n: number) => n.toString(16).padStart(12, '0');
const uuid = (prefix: string, n: number) => `${prefix}-0000-4000-8000-${pad(n)}`;
const REQUEST_ID = '0b8e6f5c-1d2a-4c3b-9e8f-7a6b5c4d3e2f';

interface Row {
  id: string;
  employee_id: string;
  effective_from: string;
  terms: EntitlementTerms;
  source: EmployeeEntitlement['source'];
  written_at: string;
}

export interface EntitlementDb {
  employees: Employee[];
  entitlements: LeaveEntitlement[];
  rows: Row[];
  /** The signed-in user's employee: assigning or recalculating him answers `selfCode` when set (q651-6). */
  me: string | null;
  selfCode: string | null;
  /** A one-off refusal for the next assign / recalculation (e.g. `{ status: 409, code: 'CONFLICT' }`). */
  next: { status: number; code: string; details?: Array<{ field: string; code: string }> } | null;
  today: string;
  seq: number;
}

function entitlement(n: number, name_ar: string, name_en: string, days: number, extra: Partial<LeaveEntitlement> = {}): LeaveEntitlement {
  return { id: uuid('52000000', n), name_ar, name_en, days_per_year: days, upgrade: null, is_default: false, active: true, holder_count: 0, ...extra };
}

/** The law's entitlement (default), a richer one, and a flat 21 without an increase. */
export function defaultEntitlements(): LeaveEntitlement[] {
  return [
    entitlement(1, 'الاستحقاق النظامي', 'Statutory', 21, { upgrade: { after_years: 5, days_per_year: 30, audience: null }, is_default: true }),
    entitlement(2, 'استحقاق الإدارة', 'Management', 30),
    entitlement(3, 'استحقاق ثابت', 'Flat 21', 21),
  ];
}

export function createEntitlementDb({
  employees,
  me = null,
  today = todayCivilDate(),
  empty = false,
}: {
  employees: Employee[];
  me?: string | null;
  today?: string;
  /** No entitlement in the list yet. */
  empty?: boolean;
}): EntitlementDb {
  return { employees, entitlements: empty ? [] : defaultEntitlements(), rows: [], me, selfCode: null, next: null, today, seq: 100 };
}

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

function serviceYears(hire: string, on: string): number {
  if (on < hire) return 0;
  const years = Number(on.slice(0, 4)) - Number(hire.slice(0, 4));
  return on.slice(5) < hire.slice(5) ? years - 1 : years;
}

function termsOf(item: LeaveEntitlement): EntitlementTerms {
  return {
    entitlement_id: item.id,
    days_per_year: item.days_per_year,
    upgrade_after_years: item.upgrade?.after_years ?? null,
    upgrade_days: item.upgrade?.days_per_year ?? null,
  };
}

/** Days a year the terms give on `on` (null terms = the annual type version: the law). */
function rateOn(terms: EntitlementTerms | null, hire: string, on: string): number {
  const years = serviceYears(hire, on);
  if (!terms) return years >= 5 ? 30 : 21;
  return terms.upgrade_after_years !== null && terms.upgrade_days !== null && years >= terms.upgrade_after_years ? terms.upgrade_days : terms.days_per_year;
}

function belowFloor(terms: EntitlementTerms, hire: string, from: string): boolean {
  return rateOn(terms, hire, from) < (serviceYears(hire, from) >= 5 ? 30 : 21);
}

function validate(body: LeaveEntitlementInput): Array<{ field: string; code: string }> {
  const problems: Array<{ field: string; code: string }> = [];
  for (const field of ['name_ar', 'name_en'] as const) {
    const length = body[field].trim().length;
    if (length < 1 || length > 100) problems.push({ field, code: 'INVALID_VALUE' });
  }
  if (body.days_per_year < 21) problems.push({ field: 'days_per_year', code: 'BELOW_STATUTORY_MINIMUM' });
  else if (body.days_per_year > 366) problems.push({ field: 'days_per_year', code: 'OUT_OF_RANGE' });
  const upgrade = body.upgrade;
  if (upgrade) {
    if (upgrade.after_years < 1 || upgrade.after_years > 50) problems.push({ field: 'upgrade.after_years', code: 'OUT_OF_RANGE' });
    if (upgrade.days_per_year > 366) problems.push({ field: 'upgrade.days_per_year', code: 'OUT_OF_RANGE' });
    else if (upgrade.after_years >= 5 && upgrade.days_per_year < 30) problems.push({ field: 'upgrade.days_per_year', code: 'BELOW_STATUTORY_MINIMUM' });
    else if (upgrade.days_per_year <= body.days_per_year) problems.push({ field: 'upgrade.days_per_year', code: 'NOT_MORE_THAN_DAYS_PER_YEAR' });
  }
  if (body.is_default && body.active === false) problems.push({ field: 'is_default', code: 'INACTIVE' });
  return problems;
}

export function createEntitlementHandlers(db: EntitlementDb): RequestHandler[] {
  const employee = (id: unknown) => {
    const found = db.employees.find((one) => one.id === id);
    if (!found) throw new MockError(404, 'NOT_FOUND');
    return found;
  };
  const rowsOf = (id: string) => db.rows.filter((row) => row.employee_id === id).sort((a, b) => b.effective_from.localeCompare(a.effective_from));
  const heldOn = (id: string, on: string) => rowsOf(id).find((row) => row.effective_from <= on) ?? null;
  const withCounts = (item: LeaveEntitlement): LeaveEntitlement => ({
    ...item,
    holder_count: db.employees.filter((one) => heldOn(one.id, db.today)?.terms.entitlement_id === item.id).length,
  });
  const sorted = () => [...db.entitlements].sort((a, b) => a.days_per_year - b.days_per_year || a.name_en.localeCompare(b.name_en)).map(withCounts);
  const nameOf = (id: string) => db.entitlements.find((item) => item.id === id);
  const toApi = (row: Row): EmployeeEntitlement => ({
    id: row.id,
    entitlement_id: row.terms.entitlement_id,
    name_ar: nameOf(row.terms.entitlement_id)?.name_ar ?? '',
    name_en: nameOf(row.terms.entitlement_id)?.name_en ?? '',
    effective_from: row.effective_from,
    days_per_year: row.terms.days_per_year,
    upgrade_after_years: row.terms.upgrade_after_years,
    upgrade_days: row.terms.upgrade_days,
    source: row.source,
    written_at: `${db.today}T09:00:00Z`,
  });
  const listOf = (person: Employee) => {
    const current = heldOn(person.id, db.today);
    return {
      employee_id: person.id,
      days_per_year_today: Math.max(rateOn(current?.terms ?? null, person.hire_date, db.today), serviceYears(person.hire_date, db.today) >= 5 ? 30 : 21),
      current: current ? toApi(current) : null,
      items: rowsOf(person.id).map(toApi),
    };
  };
  const write = (person: Employee, from: string, terms: EntitlementTerms, source: Row['source']) => {
    db.rows = db.rows.filter((row) => !(row.employee_id === person.id && row.effective_from === from));
    db.seq += 1;
    db.rows.push({ id: uuid('53000000', db.seq), employee_id: person.id, effective_from: from, terms, source, written_at: `${db.today}T09:00:00Z` });
  };
  const takeNext = () => {
    const next = db.next;
    if (!next) return;
    db.next = null;
    throw new MockError(next.status, next.code, next.details ?? []);
  };
  const refuseSelf = (id: string | null | undefined) => {
    if (db.selfCode && id && id === db.me) throw new MockError(400, 'VALIDATION_FAILED', [{ field: 'employee_id', code: db.selfCode }]);
  };
  const available = (person: Employee, terms: EntitlementTerms | null, asOf: string) =>
    Math.floor((rateOn(terms, person.hire_date, asOf) * 100 * Math.max(0, daysBetween(person.hire_date, asOf))) / 365);

  function run(input: LeaveEntitlementRecalculationInput, written: boolean): LeaveEntitlementRecalculation {
    takeNext();
    const effective = input.effective_from ?? db.today;
    const asOf = input.as_of ?? (db.today > effective ? db.today : effective);
    const people = input.employee_id ? [employee(input.employee_id)] : db.employees.filter((one) => one.status === 'ACTIVE');
    refuseSelf(input.employee_id);
    const fallback = db.entitlements.find((item) => item.is_default && item.active);
    const changes: LeaveEntitlementChange[] = [];
    const refused: LeaveEntitlementRefusal[] = [];
    let unchanged = 0;
    for (const person of people) {
      const from = effective > person.hire_date ? effective : person.hire_date;
      const current = heldOn(person.id, from)?.terms ?? null;
      const held = current ? db.entitlements.find((item) => item.id === current.entitlement_id && item.active) : undefined;
      const target = held ?? fallback;
      if (!target) {
        unchanged += 1;
        continue;
      }
      const terms = termsOf(target);
      if (current && JSON.stringify(current) === JSON.stringify(terms)) unchanged += 1;
      else if (belowFloor(terms, person.hire_date, from)) refused.push({ employee_id: person.id, code: 'BELOW_STATUTORY_MINIMUM' });
      else {
        changes.push({
          employee_id: person.id,
          before: current,
          after: terms,
          name_ar: target.name_ar,
          name_en: target.name_en,
          effective_from: from,
          available_before_x100: available(person, current, asOf),
          available_after_x100: available(person, terms, asOf),
        });
        if (written) write(person, from, terms, 'RECALCULATED');
      }
    }
    return { written, effective_from: effective, as_of: asOf, changes, refused, unchanged_count: unchanged };
  }

  const guard = async (work: () => Response | Promise<Response>): Promise<Response> => {
    try {
      return await work();
    } catch (error) {
      if (error instanceof MockError) {
        return HttpResponse.json({ error: { code: error.code, message: error.code, request_id: REQUEST_ID, details: error.details } }, { status: error.status });
      }
      throw error;
    }
  };
  const save = (body: LeaveEntitlementInput, id: string | null): LeaveEntitlement => {
    const problems = validate(body);
    if (problems.length > 0) throw new MockError(400, 'VALIDATION_FAILED', problems);
    if (body.is_default) for (const item of db.entitlements) item.is_default = false;
    const kept = id ? db.entitlements.find((item) => item.id === id) : undefined;
    if (id && !kept) throw new MockError(404, 'NOT_FOUND');
    db.seq += 1;
    const made: LeaveEntitlement = {
      id: kept?.id ?? uuid('52000000', db.seq),
      name_ar: body.name_ar.trim(),
      name_en: body.name_en.trim(),
      days_per_year: body.days_per_year,
      upgrade: body.upgrade ?? null,
      is_default: body.is_default ?? false,
      active: body.active ?? true,
      holder_count: 0,
    };
    db.entitlements = kept ? db.entitlements.map((item) => (item.id === kept.id ? made : item)) : [...db.entitlements, made];
    return withCounts(made);
  };

  return [
    http.get('*/v1/leave/entitlements', () => HttpResponse.json({ items: sorted() })),
    http.post('*/v1/leave/entitlements', ({ request }) =>
      guard(async () => HttpResponse.json(save((await request.json()) as LeaveEntitlementInput, null), { status: 201 })),
    ),
    http.put('*/v1/leave/entitlements/:id', ({ request, params }) =>
      guard(async () => HttpResponse.json(save((await request.json()) as LeaveEntitlementInput, String(params.id)))),
    ),
    http.get('*/v1/leave/employees/:id/entitlements', ({ params }) => guard(() => HttpResponse.json(listOf(employee(params.id))))),
    http.post('*/v1/leave/employees/:id/entitlements', ({ params, request }) =>
      guard(async () => {
        const person = employee(params.id);
        const body = (await request.json()) as EmployeeEntitlementInput;
        takeNext();
        refuseSelf(person.id);
        if (body.effective_from < person.hire_date) throw invalid('effective_from', 'BEFORE_HIRE_DATE');
        const item = db.entitlements.find((one) => one.id === body.entitlement_id);
        if (!item) throw invalid('entitlement_id', 'NOT_FOUND');
        if (!item.active) throw invalid('entitlement_id', 'INACTIVE');
        const terms = termsOf(item);
        if (belowFloor(terms, person.hire_date, body.effective_from)) throw invalid('entitlement_id', 'BELOW_STATUTORY_MINIMUM');
        write(person, body.effective_from, terms, 'ASSIGNED');
        return HttpResponse.json(listOf(person));
      }),
    ),
    http.post('*/v1/leave/entitlement-recalculations/preview', ({ request }) =>
      guard(async () => HttpResponse.json(run((await request.json()) as LeaveEntitlementRecalculationInput, false))),
    ),
    http.post('*/v1/leave/entitlement-recalculations', ({ request }) =>
      guard(async () => HttpResponse.json(run((await request.json()) as LeaveEntitlementRecalculationInput, true))),
    ),
  ];
}
