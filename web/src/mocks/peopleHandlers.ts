import { daysBetween } from '@datropix/date-utils';
import { http, HttpResponse, type RequestHandler } from 'msw';
import type {
  Contract,
  ContractInput,
  DeactivateInput,
  Employee,
  EmployeeInput,
  EmployeeSummary,
  ExpiringDocument,
  IdentityDocument,
  IdentityDocumentInput,
  OrgUnit,
  OrgUnitHeadInput,
  OrgUnitInput,
  Position,
  PositionInput,
} from '@/modules/people/peopleTypes';
import type { EmployeeDraftData } from '@/modules/people/drafts/draftsApi';
import { DRAFT_CODES } from '@/modules/prehire/reviewModel';
import { createAreaHandlers } from './areaHandlers';
import { createCatalogueHandlers, gradeOrderText, isSwitchedOff } from './catalogueHandlers';
import { unitsWithoutHead, withHead } from './departmentHeads';
import { createCustomFieldsHandlers, customValues, meetsConditions, readListFields } from './customFieldsMock';
import { createDraftHandlers, finishWith } from './draftHandlers';
import { type PrehireHire, createPrehireDb, createPrehireHandlers } from './prehireHandlers';
import {
  NO_HOME,
  createEmployeeFileHandlers,
  dependantRecord,
  emergencyRecord,
  errorBody,
  newRecordId,
  qualificationRecord,
} from './employeeFileHandlers';
import { createGroupsHandlers } from './groupsHandlers';
import { createPayrollDetailsHandlers } from './payrollDetailsMock';
import { type FileDecision, type FilesDb, fileCounts } from './filesHandlers';
import { overviewHandlers } from './employeeOverviewMock';
import { createJobHandlers } from './jobChangeHandlers';
import { createChartHandlers } from './chartHandlers';
import { createContractReviewHandlers, createReviewDb } from './contractReviewHandlers';
import { createStructureHandlers } from './structureHandlers';
import { countsFor, employeeViewsHandlers, listCells, listProblem, meetsListFilters, sorted } from './employeeListMock';
import { createFileUpdateHandlers } from './fileUpdateMock';
import { MOCK_LEGAL_ENTITIES, type PeopleDb, createPeopleDb, employeeId } from './peopleData';

/**
 * MSW handlers for the T-0117 people API (same paths and shapes as `contracts/openapi.yaml`). `*`
 * matches any origin, so the same handlers serve tests (`http://api.test`) and the mock dev server.
 */

function summary(db: PeopleDb, e: Employee): EmployeeSummary {
  const unit = db.orgUnits.find((u) => u.id === e.org_unit_id);
  const position = db.positions.find((p) => p.id === e.position_id);
  const manager = db.employees.find((person) => person.id === e.manager_id);
  const place = db.job.locations.find((l) => l.id === db.job.places.get(e.id));
  const contract = (db.contracts.get(e.id) ?? []).at(-1);
  const businessUnit = db.catalogues.units.find((u) => u.id === e.business_unit_id);
  const grade = db.catalogues.grades.find((g) => g.id === e.grade_id);
  const area = db.catalogues.areas.find((a) => place && a.id === db.catalogues.placeAreas.get(place.id));
  return {
    id: e.id,
    employee_code: e.employee_code,
    full_name_ar: e.full_name_ar,
    full_name_en: e.full_name_en,
    gender: e.gender,
    nationality: e.nationality,
    status: e.status,
    hire_date: e.hire_date,
    end_date: e.end_date,
    legal_entity_id: e.legal_entity_id,
    manager_id: e.manager_id,
    org_unit_id: e.org_unit_id,
    org_unit_name_ar: unit?.name_ar ?? null,
    org_unit_name_en: unit?.name_en ?? null,
    position_id: e.position_id,
    position_title_ar: position?.title_ar ?? null,
    position_title_en: position?.title_en ?? null,
    manager_name_ar: manager?.full_name_ar ?? null,
    manager_name_en: manager?.full_name_en ?? null,
    work_location_id: place?.id ?? null,
    work_location_name_ar: place?.name_ar ?? null,
    work_location_name_en: place?.name_en ?? null,
    business_unit_id: e.business_unit_id ?? null,
    business_unit_name_ar: businessUnit?.name_ar ?? null,
    business_unit_name_en: businessUnit?.name_en ?? null,
    grade_id: e.grade_id ?? null,
    grade_name_ar: grade?.name_ar ?? null,
    grade_name_en: grade?.name_en ?? null,
    area_id: area?.id ?? null,
    area_name_ar: area?.name_ar ?? null,
    area_name_en: area?.name_en ?? null,
    work_email: db.file.contacts.get(e.id)?.work_email ?? null,
    contract_type: contract?.contract_type ?? null,
    contract_end_date: contract?.end_date ?? null,
  };
}

/** The one filter of the list and of its file. */
export function matching(db: PeopleDb, params: URLSearchParams): Employee[] {
  const q = (params.get('q') ?? '').trim().toLowerCase();
  const unitId = params.get('org_unit_id');
  const units = unitId ? unitAndBelow(db.orgUnits, unitId) : null;
  const [from, to] = [params.get('contract_end_from'), params.get('contract_end_to')];
  const is = (key: string, value: string | null | undefined) => !params.get(key) || params.get(key) === value;
  return db.employees
    .filter((e) => {
      const end = (db.contracts.get(e.id) ?? []).at(-1)?.end_date ?? null;
      return (
        (!q ||
          e.full_name_ar.toLowerCase().includes(q) ||
          e.full_name_en.toLowerCase().includes(q) ||
          e.employee_code.toLowerCase().includes(q) ||
          e.national_id === q ||
          e.iqama_number === q) &&
        (!units || (e.org_unit_id !== null && units.has(e.org_unit_id))) &&
        is('legal_entity_id', e.legal_entity_id) &&
        is('status', e.status) &&
        is('position_id', e.position_id) &&
        is('manager_id', e.manager_id) &&
        is('work_location_id', db.job.places.get(e.id)) &&
        is('business_unit_id', e.business_unit_id) &&
        is('grade_id', e.grade_id) &&
        is('area_id', db.catalogues.placeAreas.get(db.job.places.get(e.id) ?? '')) &&
        is('nationality', e.nationality) &&
        (!from || (end !== null && end >= from)) &&
        (!to || (end !== null && end <= to)) &&
        meetsListFilters(db, e, params)
      );
    })
    .sort((a, b) => a.employee_code.localeCompare(b.employee_code));
}

function page<T>(items: T[], url: URL, defaultLimit = 50) {
  const limit = Math.min(Number(url.searchParams.get('limit') ?? defaultLimit) || defaultLimit, 200);
  const offset = Number(url.searchParams.get('cursor') ?? 0) || 0;
  const has_more = offset + limit < items.length;
  return { items: items.slice(offset, offset + limit), page: { has_more, next_cursor: has_more ? String(offset + limit) : null } };
}

/** The unit and every unit below it (the contract's `org_unit_id` filter includes sub-units). */
function unitAndBelow(units: readonly OrgUnit[], id: string): Set<string> {
  const ids = new Set([id]);
  let grew = true;
  while (grew) {
    grew = false;
    for (const u of units) {
      if (u.parent_id && ids.has(u.parent_id) && !ids.has(u.id)) {
        ids.add(u.id);
        grew = true;
      }
    }
  }
  return ids;
}

function applyInput(db: PeopleDb, input: EmployeeInput, base: Employee | null, id: string): Employee | Response {
  for (const field of ['employee_code', 'national_id', 'iqama_number'] as const) {
    const value = input[field];
    if (value && db.employees.some((e) => e[field] === value && e.id !== id)) {
      return errorBody(409, 'CONFLICT', [{ field, code: 'DUPLICATE' }]);
    }
  }
  if (!MOCK_LEGAL_ENTITIES.some((l) => l.id === input.legal_entity_id)) {
    return errorBody(400, 'VALIDATION_FAILED', [{ field: 'legal_entity_id', code: 'INVALID_VALUE' }]);
  }
  // T-0249 S1: a business unit and a grade are given at creation and then move only by a dated change.
  const catalogue = [
    ['business_unit_id', 'BUSINESS_UNIT'],
    ['grade_id', 'GRADE'],
  ] as const;
  if (base) {
    const moved = catalogue.filter(([key]) => input[key] !== undefined && (input[key] ?? null) !== (base[key] ?? null));
    if (moved.length > 0) return errorBody(409, 'CONFLICT', moved.map(([key]) => ({ field: key, code: 'USE_EMPLOYMENT_CHANGE' })));
  } else {
    const off = catalogue.filter(([key, field]) => isSwitchedOff(db, field, input[key]));
    if (off.length > 0) return errorBody(400, 'VALIDATION_FAILED', off.map(([key]) => ({ field: key, code: 'INACTIVE' })));
  }
  const join = (...parts: Array<string | null | undefined>) => parts.filter(Boolean).join(' ');
  const now = new Date().toISOString();
  return {
    id,
    employee_code: input.employee_code,
    full_name_ar: join(input.first_name_ar, input.second_name_ar, input.third_name_ar, input.family_name_ar),
    full_name_en: join(input.first_name_en, input.second_name_en, input.third_name_en, input.family_name_en),
    first_name_ar: input.first_name_ar,
    second_name_ar: input.second_name_ar ?? null,
    third_name_ar: input.third_name_ar ?? null,
    family_name_ar: input.family_name_ar,
    first_name_en: input.first_name_en,
    second_name_en: input.second_name_en ?? null,
    third_name_en: input.third_name_en ?? null,
    family_name_en: input.family_name_en,
    gender: input.gender,
    birth_date: input.birth_date ?? null,
    nationality: input.nationality,
    mobile: input.mobile ?? null,
    national_id: input.national_id ?? null,
    iqama_number: input.iqama_number ?? null,
    passport_number: input.passport_number ?? null,
    iban: input.iban ?? null,
    status: base?.status ?? 'ACTIVE',
    end_date: base?.end_date ?? null,
    hire_date: input.hire_date,
    legal_entity_id: input.legal_entity_id,
    org_unit_id: input.org_unit_id ?? null,
    position_id: input.position_id ?? null,
    manager_id: input.manager_id ?? null,
    business_unit_id: base ? (base.business_unit_id ?? null) : (input.business_unit_id ?? null),
    grade_id: base ? (base.grade_id ?? null) : (input.grade_id ?? null),
    created_at: base?.created_at ?? now,
    updated_at: now,
  };
}

let sequence = 0;

function toDocument(employeeId: string, id: string, input: IdentityDocumentInput, created?: string): IdentityDocument | Response {
  if (input.issue_date && input.expiry_date && input.expiry_date.gregorian < input.issue_date.gregorian) {
    return errorBody(400, 'VALIDATION_FAILED', [{ field: 'expiry_date', code: 'BEFORE_ISSUE_DATE' }]);
  }
  const now = new Date().toISOString();
  return {
    id,
    employee_id: employeeId,
    document_type: input.document_type,
    number: input.number.toUpperCase(),
    issue_date: input.issue_date ?? null,
    expiry_date: input.expiry_date ?? null,
    issue_place: input.issue_place ?? null,
    created_at: created ?? now,
    updated_at: now,
  };
}

/** The legal entity's usual day in the mock (the server's default, Art. 98). */
const MOCK_USUAL_DAILY_HOURS = 8;

/** `contracts::hours_warning` (T-0244 S8): the hours against half the usual day, a warning only. */
export function mockHoursWarning(kind: string, weeklyHours: number, workDays: number | null | undefined, usual = MOCK_USUAL_DAILY_HOURS) {
  if (!workDays) return kind === 'PART_TIME' ? ('WORK_DAYS_MISSING' as const) : null;
  const belowHalf = 2 * weeklyHours < usual * workDays;
  if (kind === 'PART_TIME' && !belowHalf) return 'PART_TIME_HOURS_NOT_BELOW_HALF' as const;
  if (kind === 'FULL_TIME' && belowHalf) return 'FULL_TIME_HOURS_BELOW_HALF' as const;
  return null;
}

function toContract(employeeId: string, id: string, input: ContractInput, created?: string, before?: Contract): Contract | Response {
  if (input.contract_type === 'FIXED' && !input.end_date) {
    return errorBody(400, 'VALIDATION_FAILED', [{ field: 'end_date', code: 'REQUIRED' }]);
  }
  // T-0244 S8, as `contracts.rs`: omitted kind = FULL_TIME on create, unchanged on update; part time only for a fixed term.
  const kind = input.employment_kind ?? before?.employment_kind ?? 'FULL_TIME';
  if (input.work_days_per_week != null && (input.work_days_per_week < 1 || input.work_days_per_week > 7)) {
    return errorBody(400, 'VALIDATION_FAILED', [{ field: 'work_days_per_week', code: 'OUT_OF_RANGE' }]);
  }
  if (kind === 'PART_TIME' && input.contract_type !== 'FIXED') {
    return errorBody(400, 'VALIDATION_FAILED', [{ field: 'contract_type', code: 'PART_TIME_FIXED_ONLY' }]);
  }
  // Coming server rule (orch decision on u822-21): the award can't be switched off for full time.
  if (kind === 'FULL_TIME' && input.eos_applies === false) {
    return errorBody(400, 'VALIDATION_FAILED', [{ field: 'eos_applies', code: 'EOS_REQUIRED_FULL_TIME' }]);
  }
  const eos = input.eos_applies ?? (before && kind === before.employment_kind ? before.eos_applies : kind === 'FULL_TIME');
  const workDays = input.work_days_per_week ?? null;
  const now = new Date().toISOString();
  return {
    employment_kind: kind,
    work_days_per_week: workDays,
    eos_applies: eos,
    hours_warning: mockHoursWarning(kind, input.weekly_hours, workDays),
    id,
    employee_id: employeeId,
    contract_type: input.contract_type,
    start_date: input.start_date,
    end_date: input.end_date ?? null,
    probation_end_date: input.probation_end_date ?? null,
    weekly_hours: input.weekly_hours,
    basic_salary: input.basic_salary,
    housing_allowance: input.housing_allowance,
    other_allowances: input.other_allowances,
    total_salary: input.basic_salary + input.housing_allowance + input.other_allowances,
    created_at: created ?? now,
    updated_at: now,
  };
}

function toOrgUnit(db: PeopleDb, base: OrgUnit | null, input: OrgUnitInput): OrgUnit | Response {
  if (input.code && db.orgUnits.some((u) => u.code === input.code && u.id !== base?.id)) {
    return errorBody(409, 'CONFLICT', [{ field: 'code', code: 'DUPLICATE' }]);
  }
  if (base && input.parent_id && unitAndBelow(db.orgUnits, base.id).has(input.parent_id)) {
    return errorBody(400, 'VALIDATION_FAILED', [{ field: 'parent_id', code: 'CYCLE' }]);
  }
  const now = new Date().toISOString();
  return {
    id: base?.id ?? `0a100000-0000-4000-8000-${String(++sequence).padStart(12, '0')}`,
    code: input.code ?? null,
    name_ar: input.name_ar,
    name_en: input.name_en,
    parent_id: input.parent_id ?? null,
    active_employee_count: base?.active_employee_count ?? 0,
    created_at: base?.created_at ?? now,
    updated_at: now,
  };
}

/** `PUT /v1/people/org-units/{id}/head`: the server's checks in the server's order. */
function setHead(db: PeopleDb, unitId: string, input: OrgUnitHeadInput): Response | null {
  const invalid = (field: string, code: string) => errorBody(400, 'VALIDATION_FAILED', [{ field, code }]);
  if (input.employee_id === null) {
    if (input.since) return invalid('since', 'NOT_ALLOWED');
    db.heads.delete(unitId);
    return null;
  }
  const employee = db.employees.find((candidate) => candidate.id === input.employee_id);
  if (!employee) return invalid('employee_id', 'NOT_FOUND');
  if (employee.status !== 'ACTIVE') return invalid('employee_id', 'INACTIVE');
  const recorded = db.heads.get(unitId);
  const since = input.since ?? (recorded?.employee_id === employee.id ? recorded.since : db.today);
  if (since > db.today) return invalid('since', 'IN_THE_FUTURE');
  if (since < employee.hire_date) return invalid('since', 'BEFORE_HIRE_DATE');
  db.heads.set(unitId, { employee_id: employee.id, since });
  return null;
}

function toPosition(base: Position | null, input: PositionInput): Position {
  const now = new Date().toISOString();
  return {
    id: base?.id ?? `0b100000-0000-4000-8000-${String(++sequence).padStart(12, '0')}`,
    title_ar: input.title_ar,
    title_en: input.title_en,
    ssco_code: input.ssco_code ?? null,
    active_employee_count: base?.active_employee_count ?? 0,
    created_at: base?.created_at ?? now,
    updated_at: now,
  };
}

/** The papers of moves and of raises: never in one's own file, and not on a move that was not made. */
export function linkDecisionPapers(db: PeopleDb, files: FilesDb): void {
  db.files = files;
  const change = (employeeId: string | undefined, action: string): FileDecision => {
    if (!employeeId) return { status: 404 };
    // The signed-in mock user is employee 0.
    return action !== 'open' && action !== 'check' && employeeId === db.employees[0]?.id ? { status: 409, field: 'employee_id', code: 'OWN_RECORD' } : null;
  };
  files.modules.employment_change_paper = (id, action) => {
    const found = db.job.changes.find((one) => one.id === id);
    const no = change(found?.employee.id, action);
    if (no || action === 'open' || action === 'check') return no;
    return found?.status === 'SCHEDULED' || found?.status === 'APPLIED' ? null : { status: 409, field: 'employment_change_id', code: 'CHANGE_CLOSED' };
  };
  files.modules.employment_event_paper = (id, action) => change([...db.events.values()].flat().find((one) => one.id === id)?.employee_id, action);
}

/**
 * Publishing a pre-hire file (T-0264 S2): the draft finished with the accepted values of the fields a draft holds (an
 * empty one keeps the draft's), then home data, emergency contacts, family and qualifications on the new employee.
 */
function prehireHire(db: PeopleDb, add: (input: EmployeeInput, contract: ContractInput | null) => Response | Employee): PrehireHire {
  const live = (id: string) => db.drafts.drafts.find((draft) => draft.id === id && Date.parse(draft.expires_at) > Date.now());
  return {
    draft: (id) => {
      const draft = live(id);
      return draft ? { version: draft.version, data: draft.data as Record<string, unknown> } : null;
    },
    employeeKnown: (id) => db.employees.some((employee) => employee.id === id),
    publish: (draftId, values) => {
      const draft = live(draftId);
      if (!draft) return errorBody(404, 'NOT_FOUND');
      const given = values as Record<string, unknown>;
      const merged: Record<string, unknown> = { ...draft.data };
      for (const code of DRAFT_CODES) if (given[code] !== undefined && given[code] !== null && given[code] !== '') merged[code] = given[code];
      const made = finishWith(db, draftId, merged as EmployeeDraftData, add);
      if (made instanceof Response) return made;
      if (values.personal_email || values.national_address || values.home_country_address) {
        db.file.homes.set(made.id, {
          ...NO_HOME,
          personal_email: values.personal_email ?? null,
          national_address: values.national_address ?? null,
          home_country_address: values.home_country_address ?? null,
        });
      }
      if (values.emergency_contacts?.length) db.file.emergency.set(made.id, values.emergency_contacts.map((one) => emergencyRecord(newRecordId(), one)));
      if (values.dependants?.length) db.file.dependants.set(made.id, values.dependants.map((one) => dependantRecord(newRecordId(), one)));
      if (values.qualifications?.length) db.file.qualifications.set(made.id, values.qualifications.map((one) => qualificationRecord(newRecordId(), one)));
      return made;
    },
  };
}

export function createPeopleHandlers(db: PeopleDb = createPeopleDb()): RequestHandler[] {
  const find = (id: unknown) => db.employees.find((e) => e.id === id);
  const notFound = () => errorBody(404, 'NOT_FOUND');
  const add = (input: EmployeeInput, contract: ContractInput | null): Response | Employee => {
    const created = applyInput(db, input, null, employeeId(db.employees.length + 1000));
    if (created instanceof Response) return created;
    const first = contract ? toContract(created.id, `0c100000-0000-4000-8000-${String(++sequence).padStart(12, '0')}`, contract) : null;
    if (first instanceof Response) return first;
    db.employees.push(created);
    if (first) db.contracts.set(created.id, [first]);
    return created;
  };
  const prehire = (db.prehire ??= createPrehireDb({ draftIds: () => db.drafts.drafts.map(({ id }) => id), files: db.files ?? null, today: db.today }));
  prehire.hire = prehireHire(db, add);
  const reviews = (db.reviews ??= createReviewDb());
  return [
    ...createPrehireHandlers(prehire),
    ...createContractReviewHandlers(db, reviews),
    ...createEmployeeFileHandlers(db),
    ...createJobHandlers(db),
    ...createStructureHandlers(db),
    ...createChartHandlers(db),
    ...createCatalogueHandlers(db),
    ...createAreaHandlers(db),
    ...createGroupsHandlers(db),
    ...createPayrollDetailsHandlers(db),
    ...createFileUpdateHandlers(db, (query) => matching(db, query)),
    ...createDraftHandlers(db, add),
    // T-0140: the caller's reporting line (the mock user is employee 0, everyone's manager): names + code only.
    http.get('*/v1/people/team', () =>
      HttpResponse.json({
        items: db.employees
          .filter((employee) => employee.manager_id === employeeId(0) && employee.status === 'ACTIVE')
          .sort((a, b) => a.employee_code.localeCompare(b.employee_code))
          .map(({ id, employee_code, full_name_ar, full_name_en }) => ({ id, employee_code, full_name_ar, full_name_en })),
      }),
    ),
    ...createCustomFieldsHandlers(db.customFields, (id) => Boolean(find(id))),
    http.get('*/v1/people/employees', ({ request }) => {
      const url = new URL(request.url);
      const refused = listProblem(db, url.searchParams);
      if (refused) return refused;
      const asked = readListFields(db.customFields, url.searchParams);
      if (asked instanceof Response) return asked;
      const columns = (url.searchParams.get('columns') ?? '').split(',');
      const found = matching(db, url.searchParams).filter((e) => meetsConditions(db.customFields, e.id, asked.conditions));
      const rows = found.map((e) => ({ ...summary(db, e), ...listCells(db, e, columns), custom_values: customValues(db.customFields, e.id, asked.columns) }));
      return HttpResponse.json({ ...page(sorted(rows, url.searchParams, (id) => gradeOrderText(db, id)), url), limited: !!db.list.limited });
    }),
    http.get('*/v1/people/employees/counts', ({ request }) => {
      const query = new URL(request.url).searchParams;
      const refused = listProblem(db, query, { counts: true });
      if (refused) return refused;
      const asked = readListFields(db.customFields, query);
      if (asked instanceof Response) return asked;
      return HttpResponse.json(countsFor(db, matching(db, query).filter((e) => meetsConditions(db.customFields, e.id, asked.conditions)), query));
    }),
    // Plain text instead of a workbook: the columns, then the codes of the people in the list's order.
    http.get('*/v1/people/employees/xlsx', ({ request }) => {
      const query = new URL(request.url).searchParams;
      const refused = listProblem(db, query);
      if (refused) return refused;
      const asked = readListFields(db.customFields, query);
      if (asked instanceof Response) return asked;
      const rows = matching(db, query)
        .filter((e) => meetsConditions(db.customFields, e.id, asked.conditions))
        .map((e) => ({ ...summary(db, e), ...listCells(db, e, []) }));
      const codes = sorted(rows, query, (id) => gradeOrderText(db, id)).map((row) => row.employee_code);
      return new HttpResponse(new Blob([[query.get('columns'), ...codes].join('\n')], { type: 'text/plain' }));
    }),
    ...employeeViewsHandlers(db),
    ...overviewHandlers(db),
    http.post('*/v1/people/employees', async ({ request }) => {
      const created = applyInput(db, (await request.json()) as EmployeeInput, null, employeeId(db.employees.length + 1000));
      if (created instanceof Response) return created;
      db.employees.push(created);
      return HttpResponse.json(created, { status: 201 });
    }),
    http.get('*/v1/people/employees/:id', ({ params }) => {
      const employee = find(params.id);
      return employee ? HttpResponse.json(employee) : notFound();
    }),
    http.put('*/v1/people/employees/:id', async ({ params, request }) => {
      const base = find(params.id);
      if (!base) return notFound();
      const updated = applyInput(db, (await request.json()) as EmployeeInput, base, base.id);
      if (updated instanceof Response) return updated;
      db.employees = db.employees.map((e) => (e.id === base.id ? updated : e));
      return HttpResponse.json(updated);
    }),
    http.post('*/v1/people/employees/:id/deactivate', async ({ params, request }) => {
      const base = find(params.id);
      if (!base) return notFound();
      const input = (await request.json()) as DeactivateInput;
      if (base.status === 'INACTIVE') return errorBody(409, 'CONFLICT', [{ field: 'status', code: 'ALREADY_INACTIVE' }]);
      if (input.end_date < base.hire_date) {
        return errorBody(400, 'VALIDATION_FAILED', [{ field: 'end_date', code: 'BEFORE_HIRE_DATE' }]);
      }
      const updated: Employee = { ...base, status: 'INACTIVE', end_date: input.end_date };
      db.employees = db.employees.map((e) => (e.id === base.id ? updated : e));
      return HttpResponse.json(updated);
    }),
    http.get('*/v1/people/employees/:id/documents', ({ params }) =>
      find(params.id) ? HttpResponse.json({ items: db.documents.get(String(params.id)) ?? [] }) : notFound(),
    ),
    http.post('*/v1/people/employees/:id/documents', async ({ params, request }) => {
      if (!find(params.id)) return notFound();
      const doc = toDocument(String(params.id), `0d100000-0000-4000-8000-${String(++sequence).padStart(12, '0')}`, (await request.json()) as IdentityDocumentInput);
      if (doc instanceof Response) return doc;
      db.documents.set(doc.employee_id, [...(db.documents.get(doc.employee_id) ?? []), doc]);
      return HttpResponse.json(doc, { status: 201 });
    }),
    http.put('*/v1/people/employees/:id/documents/:documentId', async ({ params, request }) => {
      const list = db.documents.get(String(params.id)) ?? [];
      const base = list.find((d) => d.id === params.documentId);
      if (!find(params.id) || !base) return notFound();
      const doc = toDocument(base.employee_id, base.id, (await request.json()) as IdentityDocumentInput, base.created_at);
      if (doc instanceof Response) return doc;
      db.documents.set(base.employee_id, list.map((d) => (d.id === base.id ? doc : d)));
      return HttpResponse.json(doc);
    }),
    http.delete('*/v1/people/employees/:id/documents/:documentId', ({ params }) => {
      const list = db.documents.get(String(params.id)) ?? [];
      if (!find(params.id) || !list.some((d) => d.id === params.documentId)) return notFound();
      db.documents.set(String(params.id), list.filter((d) => d.id !== params.documentId));
      return new HttpResponse(null, { status: 204 });
    }),
    http.get('*/v1/people/employees/:id/contracts', ({ params }) =>
      find(params.id) ? HttpResponse.json({ items: db.contracts.get(String(params.id)) ?? [] }) : notFound(),
    ),
    http.post('*/v1/people/employees/:id/contracts', async ({ params, request }) => {
      const employee = find(params.id);
      if (!employee) return notFound();
      const input = (await request.json()) as ContractInput;
      // R-CT-05 (Art. 37): a non-Saudi's contract is always fixed term (q747-9).
      if (input.contract_type === 'INDEFINITE' && employee.nationality !== 'SAU') return errorBody(400, 'VALIDATION_FAILED', [{ field: 'contract_type', code: 'NON_SAUDI_FIXED_ONLY' }]);
      const contract = toContract(String(params.id), `0f200000-0000-4000-8000-${String(++sequence).padStart(12, '0')}`, input);
      if (contract instanceof Response) return contract;
      db.contracts.set(contract.employee_id, [contract, ...(db.contracts.get(contract.employee_id) ?? [])]);
      return HttpResponse.json(contract, { status: 201 });
    }),
    http.put('*/v1/people/employees/:id/contracts/:contractId', async ({ params, request }) => {
      const list = db.contracts.get(String(params.id)) ?? [];
      const base = list.find((c) => c.id === params.contractId);
      const employee = find(params.id);
      if (!employee || !base) return notFound();
      const input = (await request.json()) as ContractInput;
      if (input.contract_type === 'INDEFINITE' && employee.nationality !== 'SAU') return errorBody(400, 'VALIDATION_FAILED', [{ field: 'contract_type', code: 'NON_SAUDI_FIXED_ONLY' }]);
      // `refuse_other_pay`: once the pay changes from a date, the amounts are not edited on the contract (T-0278 S0).
      const other = base.pay_is_dated ? (['basic_salary', 'housing_allowance', 'other_allowances'] as const).find((field) => input[field] !== base[field]) : undefined;
      if (other) return errorBody(409, 'CONFLICT', [{ field: other, code: 'PAY_CHANGED_FROM_DATE' }]);
      const contract = toContract(base.employee_id, base.id, input, base.created_at, base);
      if (contract instanceof Response) return contract;
      if (base.pay_is_dated) contract.pay_is_dated = true;
      db.contracts.set(base.employee_id, list.map((c) => (c.id === base.id ? contract : c)));
      // `contracts::update` forgets the named probation periods when the start or the probation end changes.
      const terms = reviews.terms.get(base.id);
      if (terms && (contract.start_date !== base.start_date || contract.probation_end_date !== base.probation_end_date)) {
        reviews.terms.set(base.id, { ...terms, probation_periods: null });
      }
      const raised = contract.total_salary !== base.total_salary;
      const changes = (['basic_salary', 'housing_allowance', 'other_allowances', 'end_date', 'weekly_hours'] as const)
        .filter((field) => contract[field] !== base[field])
        .map((field) => ({ field, before: base[field] === null ? null : String(base[field]), after: contract[field] === null ? null : String(contract[field]) }));
      if (changes.length === 0) return HttpResponse.json(contract);
      const event = {
        id: `0f400000-0000-4000-8000-${String(++sequence).padStart(12, '0')}`,
        employee_id: base.employee_id,
        event_type: raised ? ('SALARY_CHANGE' as const) : ('CONTRACT_CHANGE' as const),
        effective_date: db.today,
        changes,
        created_at: new Date().toISOString(),
      };
      db.events.set(base.employee_id, [event, ...(db.events.get(base.employee_id) ?? [])]);
      return HttpResponse.json({ ...contract, history_event_id: event.id });
    }),
    http.post('*/v1/people/employees/:id/events/:event/notify', async ({ params, request }) => {
      const { employee_ids: ids } = (await request.json()) as { employee_ids: string[] };
      const event = (db.events.get(String(params.id)) ?? []).find((one) => one.id === params.event && one.event_type === 'SALARY_CHANGE');
      if (!event) return notFound();
      const told = (db.told ??= new Set());
      const items = ids.flatMap((id) => find(id) ?? []).map((one, index) => {
        const key = `${event.id}:${one.id}`;
        const state = one.status !== 'ACTIVE' ? ('NO_USER' as const) : told.has(key) ? ('TOLD_BEFORE' as const) : ('TOLD' as const);
        if (state === 'TOLD') told.add(key);
        return { employee: { id: one.id, employee_code: one.employee_code, full_name_ar: one.full_name_ar, full_name_en: one.full_name_en }, state, opens_paper: index === 0 && one.id !== params.id };
      });
      return HttpResponse.json({ items });
    }),
    http.get('*/v1/people/employees/:id/events', ({ params }) =>
      find(params.id) ? HttpResponse.json({
            items: (db.events.get(String(params.id)) ?? []).map((event) => ({
              ...event,
              ...(event.employment_change_id
                ? fileCounts(db.files, 'employment_change_paper', event.employment_change_id)
                : fileCounts(db.files, 'employment_event_paper', event.id)),
            })),
          }) : notFound(),
    ),
    http.get('*/v1/people/org-units', ({ request }) => {
      // T-0191: the departments the entity's employees are (or were) in, and the ones above them.
      const entity = new URL(request.url).searchParams.get('legal_entity_id');
      const own = new Set(db.employees.filter((e) => e.legal_entity_id === entity).map((e) => e.org_unit_id));
      for (let size = -1; size !== own.size; ) {
        size = own.size;
        for (const unit of db.orgUnits) if (unit.parent_id && own.has(unit.id)) own.add(unit.parent_id);
      }
      const items = db.orgUnits.filter((unit) => !entity || own.has(unit.id)).map((unit) => withHead(db, unit));
      return HttpResponse.json({ items });
    }),
    http.get('*/v1/people/org-units/without-head', () => HttpResponse.json({ items: unitsWithoutHead(db) })),
    http.put('*/v1/people/org-units/:unitId/head', async ({ params, request }) => {
      const unit = db.orgUnits.find((u) => u.id === params.unitId);
      if (!unit) return notFound();
      return setHead(db, unit.id, (await request.json()) as OrgUnitHeadInput) ?? HttpResponse.json(withHead(db, unit));
    }),
    http.post('*/v1/people/org-units', async ({ request }) => {
      const unit = toOrgUnit(db, null, (await request.json()) as OrgUnitInput);
      if (unit instanceof Response) return unit;
      db.orgUnits.push(unit);
      return HttpResponse.json(withHead(db, unit), { status: 201 });
    }),
    http.put('*/v1/people/org-units/:unitId', async ({ params, request }) => {
      const base = db.orgUnits.find((u) => u.id === params.unitId);
      if (!base) return notFound();
      const unit = toOrgUnit(db, base, (await request.json()) as OrgUnitInput);
      if (unit instanceof Response) return unit;
      db.orgUnits = db.orgUnits.map((u) => (u.id === base.id ? unit : u));
      return HttpResponse.json(withHead(db, unit));
    }),
    http.get('*/v1/people/positions', () => HttpResponse.json({ items: db.positions })),
    http.post('*/v1/people/positions', async ({ request }) => {
      const position = toPosition(null, (await request.json()) as PositionInput);
      db.positions.push(position);
      return HttpResponse.json(position, { status: 201 });
    }),
    http.put('*/v1/people/positions/:positionId', async ({ params, request }) => {
      const base = db.positions.find((p) => p.id === params.positionId);
      if (!base) return notFound();
      const position = toPosition(base, (await request.json()) as PositionInput);
      db.positions = db.positions.map((p) => (p.id === base.id ? position : p));
      return HttpResponse.json(position);
    }),
    http.get('*/v1/people/documents/expiring', ({ request }) => {
      const url = new URL(request.url);
      const within = Number(url.searchParams.get('within_days') ?? 60);
      const items: ExpiringDocument[] = [];
      for (const employee of db.employees) {
        if (employee.status !== 'ACTIVE') continue;
        for (const document of db.documents.get(employee.id) ?? []) {
          if (!document.expiry_date) continue;
          const days_left = daysBetween(db.today, document.expiry_date.gregorian);
          if (days_left > within) continue;
          items.push({
            document_id: document.id,
            document_type: document.document_type,
            expiry_date: document.expiry_date,
            days_left,
            employee_id: employee.id,
            employee_code: employee.employee_code,
            employee_full_name_ar: employee.full_name_ar,
            employee_full_name_en: employee.full_name_en,
          });
        }
      }
      items.sort((a, b) => a.days_left - b.days_left);
      return HttpResponse.json(page(items, url));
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
