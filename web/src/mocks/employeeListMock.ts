import { addDays } from '@datropix/date-utils';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type { Schemas } from '@datropix/api-client';
import type { Employee, EmployeeSummary } from '@/modules/people/peopleTypes';
import { errorBody } from './employeeFileHandlers';
import { membersOf } from './groupsHandlers';
import type { PeopleDb } from './peopleData';

/**
 * The T-0239 additions of the employee list in the mock (`contracts/openapi.yaml`): the states of each
 * employee, the new filters, the order, the counts and the saved views. Same rules as the server, on
 * the synthetic data; a test may set `db.list` to play a limited reader or another person's views.
 */

type EmploymentState = Schemas['EmploymentState'];
type EmployeeView = Schemas['EmployeeView'];
type ViewInput = Schemas['EmployeeViewInput'];

export interface ListMockDb {
  /** The reader may read only some people (a team-only reader): `limited: true`, no identity columns. */
  limited?: boolean;
  /** The reader holds `people.employee.write` for the whole company (may share a view). */
  companyWrite?: boolean;
  /** Saved views: `owner` = 'me' for the reader's own. */
  views: Array<EmployeeView & { owner: string }>;
  seq: number;
}

export const createListMockDb = (): ListMockDb => ({ views: [], seq: 0 });

const NEW_DAYS = 30;
const DEFAULT_WITHIN = 30;
const IDENTITY = ['ID_NUMBER', 'PASSPORT_NUMBER', 'LEAVING_REASON'];
const SORTS = [
  'EMPLOYEE_CODE', 'NAME_AR', 'NAME_EN', 'STATUS', 'ORG_UNIT', 'POSITION', 'MANAGER', 'WORK_LOCATION', 'BUSINESS_UNIT', 'GRADE', 'AREA', 'NATIONALITY', 'GENDER',
  'CONTRACT_TYPE', 'WORK_EMAIL', 'HIRE_DATE', 'END_DATE', 'CONTRACT_END', 'PROBATION_END', 'ID_EXPIRY', 'PASSPORT_EXPIRY',
];

const latestContract = (db: PeopleDb, e: Employee) => (db.contracts.get(e.id) ?? []).at(-1);
const working = (db: PeopleDb, e: Employee) => e.status === 'ACTIVE' && (!e.end_date || e.end_date >= db.today);

export function employmentStates(db: PeopleDb, e: Employee): EmploymentState[] {
  if (!working(db, e)) return ['TERMINATED'];
  const started = e.hire_date <= db.today;
  const probationEnd = latestContract(db, e)?.probation_end_date;
  return [
    'ACTIVE' as const,
    ...(started && e.hire_date > addDays(db.today, -NEW_DAYS) ? (['NEW'] as const) : []),
    ...(started && probationEnd && probationEnd >= db.today ? (['PROBATION'] as const) : []),
    ...(e.end_date && e.end_date >= db.today ? (['NOTICE'] as const) : []),
  ];
}

function expiries(db: PeopleDb, e: Employee) {
  const docs = db.documents.get(e.id) ?? [];
  const day = (types: string[]) => docs.find((doc) => types.includes(doc.document_type))?.expiry_date?.gregorian ?? null;
  return { CONTRACT: latestContract(db, e)?.end_date ?? null, ID: day(['NATIONAL_ID', 'IQAMA']), PASSPORT: day(['PASSPORT']) };
}

function documentsDue(db: PeopleDb, e: Employee, params: URLSearchParams): boolean {
  const how = params.get('document_expiry') ?? 'EXPIRED_OR_EXPIRING';
  const only = params.get('expiry_document');
  const until = addDays(db.today, Number(params.get('expiry_within_days') ?? DEFAULT_WITHIN));
  return Object.entries(expiries(db, e)).some(
    ([kind, day]) =>
      day !== null &&
      (!only || kind === only) &&
      (how === 'EXPIRED' ? day < db.today : how === 'EXPIRING' ? day >= db.today && day <= until : day <= until),
  );
}

/** The list's own extra cells of one employee (the summary carries them always, T-0239). */
export function listCells(db: PeopleDb, e: Employee, columns: string[]): Partial<EmployeeSummary> {
  const { ID, PASSPORT } = expiries(db, e);
  const ask = (code: string) => columns.includes(code);
  return {
    employment_states: employmentStates(db, e),
    has_iban: !!e.iban,
    has_user_account: db.memberships.has(e.id),
    probation_end_date: latestContract(db, e)?.probation_end_date ?? null,
    id_expiry_date: ID,
    passport_expiry_date: PASSPORT,
    ...(ask('MOBILE') ? { mobile: e.mobile } : {}),
    ...(ask('PERSONAL_EMAIL') ? { personal_email: db.file.homes.get(e.id)?.personal_email ?? null } : {}),
    ...(ask('BIRTH_DATE') ? { birth_date: e.birth_date ?? null } : {}),
    ...(ask('ID_NUMBER') ? { id_number: e.national_id ?? e.iqama_number } : {}),
    ...(ask('PASSPORT_NUMBER') ? { passport_number: e.passport_number } : {}),
    ...(ask('LEAVING_REASON') ? { leaving_reason: e.status === 'INACTIVE' ? 'استقالة' : null } : {}),
  };
}

/** 400 / 403 before reading anything, as the server answers; null = the request may run. */
export function listProblem(db: PeopleDb, params: URLSearchParams, { counts = false } = {}): Response | null {
  const columns = (params.get('columns') ?? '').split(',').filter(Boolean);
  if (!counts && columns.some((code) => IDENTITY.includes(code)) && db.list.limited) return errorBody(403, 'FORBIDDEN');
  if (!counts && params.get('sort') && !SORTS.includes(params.get('sort')!)) return errorBody(400, 'VALIDATION_FAILED', [{ field: 'sort', code: 'INVALID_VALUE' }]);
  const within = params.get('expiry_within_days');
  if (within && !(Number(within) >= 1 && Number(within) <= 365)) return errorBody(400, 'VALIDATION_FAILED', [{ field: 'expiry_within_days', code: 'INVALID_VALUE' }]);
  if (params.get('expiry_document') && !params.get('document_expiry')) return errorBody(400, 'VALIDATION_FAILED', [{ field: 'document_expiry', code: 'REQUIRED' }]);
  const group = params.get('group_id');
  if (group && !db.groups.groups.some((one) => one.id === group)) return errorBody(400, 'VALIDATION_FAILED', [{ field: 'group_id', code: 'NOT_FOUND' }]);
  return null;
}

/** The T-0239 filters on top of those of T-0210 (`matching` in `peopleHandlers.ts`). */
export function meetsListFilters(db: PeopleDb, e: Employee, params: URLSearchParams): boolean {
  const is = (key: string, value: string | null | undefined) => !params.get(key) || params.get(key) === value;
  const state = params.get('employment_state') as EmploymentState | null;
  const [from, to] = [params.get('hire_date_from'), params.get('hire_date_to')];
  const group = params.get('group_id');
  const stored = group ? db.groups.groups.find((one) => one.id === group) : undefined;
  return (
    (!state || employmentStates(db, e).includes(state)) &&
    (!params.get('document_expiry') || documentsDue(db, e, params)) &&
    is('payment_details', e.iban ? 'PRESENT' : 'MISSING') &&
    is('contract_type', latestContract(db, e)?.contract_type) &&
    (!from || e.hire_date >= from) &&
    (!to || e.hire_date <= to) &&
    is('user_account', db.memberships.has(e.id) ? 'LINKED' : 'NONE') &&
    (!stored || membersOf(db, stored).some(({ employee }) => employee.id === e.id))
  );
}

/** The order of `sort` + `descending`: empty values last, ties by employee code. */
/** `gradeOrder`: a grade's place on the ladder as text (`GRADE` sorts by it, as the server does). */
export function sorted(rows: EmployeeSummary[], params: URLSearchParams, gradeOrder: (id: string | null | undefined) => string | null = () => null): EmployeeSummary[] {
  const sort = params.get('sort') ?? 'EMPLOYEE_CODE';
  const down = params.get('descending') === 'true';
  const value = (row: EmployeeSummary): string | null => {
    switch (sort) {
      case 'NAME_AR': return row.full_name_ar;
      case 'NAME_EN': return row.full_name_en;
      case 'ORG_UNIT': return row.org_unit_name_ar ?? null;
      case 'POSITION': return row.position_title_ar ?? null;
      case 'MANAGER': return row.manager_name_ar ?? null;
      case 'WORK_LOCATION': return row.work_location_name_ar ?? null;
      case 'BUSINESS_UNIT': return row.business_unit_name_ar ?? null;
      case 'GRADE': return gradeOrder(row.grade_id);
      case 'AREA': return row.area_name_ar ?? null;
      case 'HIRE_DATE': return row.hire_date;
      case 'END_DATE': return row.end_date ?? null;
      case 'CONTRACT_END': return row.contract_end_date ?? null;
      case 'PROBATION_END': return row.probation_end_date ?? null;
      case 'ID_EXPIRY': return row.id_expiry_date ?? null;
      case 'PASSPORT_EXPIRY': return row.passport_expiry_date ?? null;
      case 'WORK_EMAIL': return row.work_email ?? null;
      case 'CONTRACT_TYPE': return row.contract_type ?? null;
      case 'STATUS': return row.status;
      case 'NATIONALITY': return row.nationality;
      case 'GENDER': return row.gender;
      default: return row.employee_code;
    }
  };
  return [...rows].sort((a, b) => {
    const [x, y] = [value(a), value(b)];
    if (x === null || y === null) return x === y ? a.employee_code.localeCompare(b.employee_code) : x === null ? 1 : -1;
    const order = x.localeCompare(y, 'ar') * (down ? -1 : 1);
    return order || a.employee_code.localeCompare(b.employee_code);
  });
}

/** The numbers of the quick cards; documents due within the request's window (and kind, if given). */
export function countsFor(db: PeopleDb, found: Employee[], params: URLSearchParams): Schemas['EmployeeCounts'] {
  const having = (state: EmploymentState) => found.filter((e) => employmentStates(db, e).includes(state)).length;
  const window = new URLSearchParams();
  for (const key of ['document_expiry', 'expiry_within_days', 'expiry_document']) if (params.get(key)) window.set(key, params.get(key)!);
  return {
    all: found.length,
    active: having('ACTIVE'),
    new: having('NEW'),
    probation: having('PROBATION'),
    notice: having('NOTICE'),
    terminated: having('TERMINATED'),
    documents: found.filter((e) => working(db, e) && documentsDue(db, e, window)).length,
    without_user_account: found.filter((e) => working(db, e) && !db.memberships.has(e.id)).length,
    limited: !!db.list.limited,
  };
}

const now = () => new Date().toISOString();

/** The saved views (`/v1/people/employee-views`), with the server's checks and codes. */
export function employeeViewsHandlers(db: PeopleDb): RequestHandler[] {
  const list = db.list;
  const out = ({ owner, ...view }: ListMockDb['views'][number]) => ({ ...view, mine: owner === 'me' });
  const visible = () => list.views.filter((view) => view.owner === 'me' || view.shared);
  function problems(input: ViewInput, self: string | null): Response | null {
    const name = (input.name ?? '').trim();
    if (!name || name.length > 100) return errorBody(400, 'VALIDATION_FAILED', [{ field: 'name', code: 'INVALID_VALUE' }]);
    if (input.filters && 'q' in input.filters && input.filters.q) return errorBody(400, 'VALIDATION_FAILED', [{ field: 'filters.q', code: 'NOT_ALLOWED' }]);
    if (input.shared && list.companyWrite === false) return errorBody(403, 'FORBIDDEN');
    const mine = list.views.filter((view) => view.owner === 'me' && view.id !== self);
    if (!self && mine.length >= 50) return errorBody(400, 'VALIDATION_FAILED', [{ field: 'name', code: 'TOO_MANY' }]);
    if (mine.some((view) => view.name.toLowerCase() === name.toLowerCase())) return errorBody(409, 'CONFLICT', [{ field: 'name', code: 'DUPLICATE' }]);
    return null;
  }
  const stored = (input: ViewInput) => ({
    name: input.name.trim(),
    shared: !!input.shared,
    columns: input.columns ?? [],
    filters: input.filters ?? {},
    sort: input.sort ?? null,
  });
  function own(id: unknown, url: string): ListMockDb['views'][number] | Response {
    const view = list.views.find((one) => one.id === id && (one.owner === 'me' || one.shared));
    if (!view) return errorBody(404, 'NOT_FOUND');
    if (view.owner !== 'me') return errorBody(403, 'FORBIDDEN');
    if (Number(new URL(url).searchParams.get('expected_version')) !== view.version) {
      return errorBody(409, 'CONFLICT', [{ field: 'expected_version', code: 'STALE_VERSION' }]);
    }
    return view;
  }
  return [
    http.get('*/v1/people/employee-views', () =>
      HttpResponse.json({
        items: visible()
          .sort((a, b) => Number(b.owner === 'me') - Number(a.owner === 'me') || a.name.localeCompare(b.name, 'ar'))
          .map(out),
      }),
    ),
    http.post('*/v1/people/employee-views', async ({ request }) => {
      const input = (await request.json()) as ViewInput;
      const refused = problems(input, null);
      if (refused) return refused;
      const view = { id: `0f800000-0000-4000-8000-${String(++list.seq).padStart(12, '0')}`, owner: 'me', mine: true, version: 1, updated_at: now(), ...stored(input) };
      list.views.push(view);
      return HttpResponse.json(out(view), { status: 201 });
    }),
    http.put('*/v1/people/employee-views/:id', async ({ params, request }) => {
      const view = own(params.id, request.url);
      if (view instanceof Response) return view;
      const input = (await request.json()) as ViewInput;
      const refused = problems(input, view.id);
      if (refused) return refused;
      Object.assign(view, stored(input), { version: view.version + 1, updated_at: now() });
      return HttpResponse.json(out(view));
    }),
    http.delete('*/v1/people/employee-views/:id', ({ params, request }) => {
      const view = own(params.id, request.url);
      if (view instanceof Response) return view;
      list.views.splice(list.views.indexOf(view), 1);
      return new HttpResponse(null, { status: 204 });
    }),
  ];
}
