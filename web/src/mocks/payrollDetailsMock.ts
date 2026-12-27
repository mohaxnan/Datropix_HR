import type { Schemas } from '@datropix/api-client';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { ibanChecksumOk } from '@/modules/people/employeeForm';
import { errorBody } from './employeeFileHandlers';
import type { PeopleDb } from './peopleData';

type Details = Schemas['PayrollDetails'];
type Input = Schemas['PayrollDetailsInput'];
type Destination = Schemas['SalaryDestination'];

/** What the mock keeps of an employee beyond his record (T-0244 S8): in clear, as the mock never seals. */
export interface StoredPayrollDetails {
  salary_destination: Destination;
  payroll_card_number: string | null;
  foreign_account: string | null;
  foreign_bank_bic: string | null;
  foreign_bank_name: string | null;
  gosi_prior_periods: boolean | null;
  gosi_registered_wage: number | null;
  gosi_registered_wage_on: string | null;
}

export interface PayrollDetailsMock {
  byEmployee: Map<string, StoredPayrollDetails>;
  /** The company recorded its exemption from paying wages through a bank (`payroll.cash_exemption_*`, Art. 90). */
  cashExempt: boolean;
}

const MOCKS = new WeakMap<PeopleDb, PayrollDetailsMock>();

/** The mock of one people db, made on first use (so the payroll mock and tests share it). */
export function payrollDetailsMock(db: PeopleDb): PayrollDetailsMock {
  let mock = MOCKS.get(db);
  if (!mock) {
    mock = { byEmployee: new Map(), cashExempt: false };
    MOCKS.set(db, mock);
  }
  return mock;
}

const DEFAULTS: StoredPayrollDetails = {
  salary_destination: 'BANK_ACCOUNT_KSA',
  payroll_card_number: null,
  foreign_account: null,
  foreign_bank_bic: null,
  foreign_bank_name: null,
  gosi_prior_periods: null,
  gosi_registered_wage: null,
  gosi_registered_wage_on: null,
};

/** The stored details of an employee; a new employee starts with the column defaults (bank account in the Kingdom). */
export function storedDetails(db: PeopleDb, employeeId: string): StoredPayrollDetails {
  return payrollDetailsMock(db).byEmployee.get(employeeId) ?? DEFAULTS;
}

export function setDetails(db: PeopleDb, employeeId: string, details: Partial<StoredPayrollDetails>): void {
  payrollDetailsMock(db).byEmployee.set(employeeId, { ...storedDetails(db, employeeId), ...details });
}

/** `people::payroll_details::account_complete`: the account of the destination is on file. CASH is never complete. */
export function accountComplete(db: PeopleDb, employeeId: string): boolean {
  const stored = storedDetails(db, employeeId);
  const employee = db.employees.find((one) => one.id === employeeId);
  switch (stored.salary_destination) {
    case 'BANK_ACCOUNT_KSA':
      return Boolean(employee?.iban);
    case 'PAYROLL_CARD':
      return stored.payroll_card_number !== null;
    case 'FOREIGN_BANK_ACCOUNT':
      return stored.foreign_account !== null;
    default:
      return false;
  }
}

function view(db: PeopleDb, employeeId: string): Details {
  const stored = storedDetails(db, employeeId);
  const employee = db.employees.find((one) => one.id === employeeId);
  return { employee_id: employeeId, ...stored, has_iban: Boolean(employee?.iban), account_complete: accountComplete(db, employeeId) };
}

const compact = (value: string) => value.replace(/\s+/g, '').toUpperCase();
const looksLikeIban = (value: string) => value.length >= 15 && /^[A-Z]{2}[0-9]{2}/.test(value);

/** `validate` of the server, in its order: wrong destination, then formats, then the GOSI pair. */
function refusals(input: Input): Array<{ field: string; code: string }> {
  const found: Array<{ field: string; code: string }> = [];
  const given = (value: string | null | undefined) => value !== null && value !== undefined;
  if (given(input.payroll_card_number) && input.salary_destination !== 'PAYROLL_CARD') found.push({ field: 'payroll_card_number', code: 'NOT_FOR_DESTINATION' });
  for (const field of ['foreign_account', 'foreign_bank_bic', 'foreign_bank_name'] as const) {
    if (given(input[field]) && input.salary_destination !== 'FOREIGN_BANK_ACCOUNT') found.push({ field, code: 'NOT_FOR_DESTINATION' });
  }
  if (given(input.payroll_card_number) && !/^[0-9]{20}$/.test(compact(input.payroll_card_number!))) found.push({ field: 'payroll_card_number', code: 'INVALID_FORMAT' });
  if (given(input.foreign_account)) {
    const account = compact(input.foreign_account!);
    if (!/^[0-9A-Z]{1,34}$/.test(account) || (looksLikeIban(account) && !ibanChecksumOk(account))) found.push({ field: 'foreign_account', code: 'INVALID_FORMAT' });
    else if (account.startsWith('SA') && looksLikeIban(account)) found.push({ field: 'foreign_account', code: 'SAUDI_IBAN' });
  }
  if (given(input.foreign_bank_bic) && !/^[A-Z]{6}[A-Z0-9]{2}([A-Z0-9]{3})?$/.test(compact(input.foreign_bank_bic!))) found.push({ field: 'foreign_bank_bic', code: 'INVALID_FORMAT' });
  if (given(input.foreign_bank_name) && input.foreign_bank_name!.trim().length > 140) found.push({ field: 'foreign_bank_name', code: 'TOO_LONG' });
  const wage = input.gosi_registered_wage ?? null;
  if (wage !== null && wage < 0) found.push({ field: 'gosi_registered_wage', code: 'NEGATIVE' });
  if ((wage !== null) !== Boolean(input.gosi_registered_wage_on)) found.push({ field: 'gosi_registered_wage_on', code: 'BOTH_OR_NONE' });
  return found;
}

/** `GET/PUT /v1/people/employees/{id}/payroll-details` (T-0244 S8, `people::payroll_details`). */
export function createPayrollDetailsHandlers(db: PeopleDb): RequestHandler[] {
  const known = (id: unknown) => db.employees.some((employee) => employee.id === id);
  const noStore = { headers: { 'Cache-Control': 'no-store' } };
  return [
    http.get('*/v1/people/employees/:id/payroll-details', ({ params }) => {
      const id = String(params.id);
      return known(id) ? HttpResponse.json(view(db, id), noStore) : errorBody(404, 'NOT_FOUND');
    }),
    http.put('*/v1/people/employees/:id/payroll-details', async ({ params, request }) => {
      const id = String(params.id);
      if (!known(id)) return errorBody(404, 'NOT_FOUND');
      const input = (await request.json()) as Input;
      const refused = refusals(input);
      if (refused.length > 0) return errorBody(400, 'VALIDATION_FAILED', refused);
      const before = storedDetails(db, id);
      if (input.salary_destination === 'CASH' && before.salary_destination !== 'CASH' && !payrollDetailsMock(db).cashExempt) {
        return errorBody(409, 'CONFLICT', [{ field: 'salary_destination', code: 'CASH_NOT_EXEMPT' }]);
      }
      const text = (value: string | null | undefined) => (value ? compact(value) : null);
      payrollDetailsMock(db).byEmployee.set(id, {
        salary_destination: input.salary_destination,
        payroll_card_number: text(input.payroll_card_number),
        foreign_account: text(input.foreign_account),
        foreign_bank_bic: text(input.foreign_bank_bic),
        foreign_bank_name: input.foreign_bank_name?.trim() || null,
        gosi_prior_periods: input.gosi_prior_periods ?? null,
        gosi_registered_wage: input.gosi_registered_wage ?? null,
        gosi_registered_wage_on: input.gosi_registered_wage_on ?? null,
      });
      return HttpResponse.json(view(db, id), noStore);
    }),
  ];
}
