import type { Schemas } from '@datropix/api-client';
import { http, HttpResponse } from 'msw';
import type { InsuranceIssue, InsurancePerson } from '@/modules/payroll/payrollTypes';
import { mask, storedDetails } from './payrollDetailsMock';
import { MOCK_LEGAL_ENTITIES, type PeopleDb } from './peopleData';

/** The list of the employees and their social insurance (T-0291 S-B), by the rules of `payroll::insurance_people`. */
export interface InsurancePeopleMock {
  /** What a row says instead of what the mock works out. */
  over: Map<string, Partial<InsurancePerson>>;
  /** Also of who has no right to read the identity of people. */
  idsShown: boolean;
  /** More than this many rows do not fit into one file. */
  maxRows: number;
}
export const createInsurancePeopleMock = (): InsurancePeopleMock => ({ over: new Map(), idsShown: true, maxRows: 20_000 });

/** For the demo of the mock: a file that says everything, and the remarks the made-up people do not have. */
export function showInsuranceCases({ over }: InsurancePeopleMock, [first, second, third, fourth, fifth]: readonly string[]): void {
  const said = { registered: true, basis: 'RECORDED', issues: [] } as const;
  if (first) over.set(first, { ...said, case: 'ACTIVE', issues: [] });
  if (second) over.set(second, { ...said, issues: ['WAGE_DIFFERS'] });
  if (third) over.set(third, { ...said, issues: ['NO_CONTRACT'], employee_rate_bp: null, employer_rate_bp: null, total_rate_bp: null, insurable_wage: null, employee_share: null, employer_share: null, gosi_rate_id: null, branches: [] });
  if (fourth) over.set(fourth, { ...said, nationality: 'BHR', nationality_group: 'GCC', regime: 'NON_SAUDI', employee_rate_bp: 0, employer_rate_bp: 200, total_rate_bp: 200, employee_share: 0, branches: SAUDI_BRANCHES.slice(2), basis: 'ASSUMED', issues: ['GCC_UNVERIFIED', 'WAGE_DIFFERS'] });
  if (fifth) over.set(fifth, { ...said, issues: [], insurable_commission: 150_000, from_payslip: true, gosi_rate_id: null });
}

const GCC = ['ARE', 'BHR', 'KWT', 'OMN', 'QAT'];
const CAP = 4_500_000;
/** They say that the shares rest on an assumption. */
const ASSUMED: readonly InsuranceIssue[] = ['REGISTRATION_ASSUMED', 'REGIME_ASSUMED', 'PENSION_AGE', 'PENSIONER_USUAL_SHARES', 'GCC_UNVERIFIED'];
const SAUDI_BRANCHES: Schemas['GosiBranchRate'][] = [
  { branch: 'ANNUITIES', employee_rate_bp: 900, employer_rate_bp: 900 },
  { branch: 'SANED', employee_rate_bp: 75, employer_rate_bp: 75 },
  { branch: 'HAZARDS', employee_rate_bp: 0, employer_rate_bp: 200 },
];

const refused = (status: 400 | 404, field: string, code: string) =>
  HttpResponse.json({ error: { code: status === 404 ? 'NOT_FOUND' : 'VALIDATION_FAILED', message: 'x', request_id: 'mock', details: [{ field, code }] } }, { status });

type Wage = { basic_salary: number; housing_allowance: number } | null;

function rowOf(people: PeopleDb, employee: PeopleDb['employees'][number], contract: Wage, month: string, groupId: string): InsurancePerson {
  const facts = storedDetails(people, employee.id);
  const saudi = employee.nationality === 'SAU';
  const group = saudi ? 'SAUDI' : GCC.includes(employee.nationality) ? 'GCC' : 'OTHER';
  const born = employee.birth_date?.gregorian ?? null;
  const age = born ? Number(month.slice(0, 4)) - Number(born.slice(0, 4)) - (born.slice(5, 7) > month.slice(5) ? 1 : 0) : null;
  const unregistered = facts.gosi_registered === false;
  const ofAge = age !== null && age >= 60;
  const pensioner = saudi && facts.gosi_case === 'PENSIONER';
  const issues: InsuranceIssue[] = [];
  if (!unregistered) {
    if (facts.gosi_registered === null) issues.push('REGISTRATION_ASSUMED');
    if (saudi && facts.gosi_prior_periods === null) issues.push('REGIME_ASSUMED');
    if (saudi && ofAge && facts.gosi_case === null) issues.push('PENSION_AGE');
    if (pensioner && !ofAge) issues.push('PENSIONER_USUAL_SHARES');
    if (group === 'GCC') issues.push('GCC_UNVERIFIED');
    if (saudi && age === null) issues.push('NO_BIRTH_DATE');
  }
  const wage = contract ? Math.min(contract.basic_salary + contract.housing_allowance, CAP) : null;
  if (wage === null) issues.push('NO_CONTRACT');
  else if (facts.gosi_registered_wage !== null && facts.gosi_registered_wage !== wage) issues.push('WAGE_DIFFERS');
  const reduction = unregistered ? 'NOT_REGISTERED' : pensioner && ofAge ? 'HAZARDS_ONLY' : null;
  const branches = wage === null || unregistered ? [] : saudi && !reduction ? SAUDI_BRANCHES : SAUDI_BRANCHES.slice(2);
  const rate = (of: 'employee_rate_bp' | 'employer_rate_bp') => (wage === null ? null : branches.reduce((sum, one) => sum + one[of], 0));
  const own = rate('employee_rate_bp');
  const employer = rate('employer_rate_bp');
  const counted = unregistered ? null : wage;
  const share = (bp: number | null) => (counted === null || bp === null ? null : Math.round((counted * bp) / 10_000));
  return {
    employee: { id: employee.id, employee_code: employee.employee_code, full_name_ar: employee.full_name_ar, full_name_en: employee.full_name_en },
    legal_entity_id: employee.legal_entity_id,
    month,
    pay_group_id: groupId,
    nationality: employee.nationality,
    nationality_group: group,
    age,
    regime: !saudi ? 'NON_SAUDI' : facts.gosi_prior_periods === false ? 'SAUDI_NEW' : 'SAUDI_LEGACY',
    basis: issues.some((one) => ASSUMED.includes(one)) ? 'ASSUMED' : 'RECORDED',
    registered: facts.gosi_registered,
    case: saudi ? facts.gosi_case : null,
    reduction,
    id_number: mask(employee.national_id ?? employee.iqama_number ?? ''),
    employee_rate_bp: own,
    employer_rate_bp: employer,
    total_rate_bp: own === null || employer === null ? null : own + employer,
    insurable_wage: counted,
    insurable_commission: null,
    employee_share: share(own),
    employer_share: share(employer),
    gosi_rate_id: counted === null ? null : '00000000-0000-4000-8000-000000000000',
    branches,
    issues,
    from_payslip: false,
  };
}

const ANSWER = (value: boolean | null) => (value === null ? 'NOT_RECORDED' : value ? 'YES' : 'NO');

export function insurancePeopleHandlers(people: PeopleDb, db: InsurancePeopleMock, { month, contractOf, groupOf }: { month: string; contractOf: (id: string) => Wage; groupOf: (id: string) => string }) {
  function found(query: URLSearchParams): InsurancePerson[] | Response {
    const entity = query.get('legal_entity_id');
    if (entity && !MOCK_LEGAL_ENTITIES.some(({ id }) => id === entity)) return refused(404, 'legal_entity_id', 'NOT_FOUND');
    const q = query.get('q')?.trim().toLowerCase() ?? '';
    if (q.length > 100) return refused(400, 'q', 'TOO_LONG');
    const is = (name: string, value: string | null) => !query.has(name) || query.get(name) === (value ?? 'NOT_RECORDED');
    return people.employees
      .filter(({ status }) => status === 'ACTIVE')
      .map((one) => ({ ...rowOf(people, one, contractOf(one.id), month, groupOf(one.id)), ...(db.idsShown ? {} : { id_number: null }), ...db.over.get(one.id) }))
      .filter(({ employee }) => [employee.employee_code, employee.full_name_ar, employee.full_name_en].some((text) => text.toLowerCase().includes(q)))
      .filter((row) => (!entity || row.legal_entity_id === entity) && is('nationality_group', row.nationality_group) && is('regime', row.regime) && is('registered', ANSWER(row.registered)) && is('basis', row.basis) && is('case', row.case) && (!query.has('issue') || row.issues.some((issue) => issue === query.get('issue'))))
      .toSorted((a, b) => a.employee.employee_code.localeCompare(b.employee.employee_code, 'en', { numeric: true }));
  }
  return [
    http.get('*/v1/payroll/insurance/people', ({ request }) => {
      const query = new URL(request.url).searchParams;
      const rows = found(query);
      if (rows instanceof Response) return rows;
      const after = query.get('cursor');
      const start = after ? rows.findIndex(({ employee }) => employee.id === after) + 1 : 0;
      if (after && start === 0) return refused(400, 'cursor', 'INVALID_VALUE');
      const items = rows.slice(start, start + Number(query.get('limit') ?? 50));
      const more = start + items.length < rows.length;
      return HttpResponse.json({ total: rows.length, items, page: { has_more: more, next_cursor: more ? items.at(-1)!.employee.id : null } });
    }),
    http.get('*/v1/payroll/insurance/people/export', ({ request }) => {
      const rows = found(new URL(request.url).searchParams);
      if (rows instanceof Response) return rows;
      if (rows.length > db.maxRows) return refused(400, 'legal_entity_id', 'TOO_MANY_ROWS');
      const type = 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet';
      return new HttpResponse(new Blob(['PK-mock'], { type }), { headers: { 'Content-Type': type } });
    }),
  ];
}
