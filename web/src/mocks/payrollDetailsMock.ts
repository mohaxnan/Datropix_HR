import type { Schemas } from '@datropix/api-client';
import { todayCivilDate } from '@datropix/date-utils';
import { http, HttpResponse, type RequestHandler } from 'msw';
import { ibanChecksumOk } from '@/modules/people/employeeForm';
import { errorBody } from './employeeFileHandlers';
import type { PeopleDb } from './peopleData';

type Details = Schemas['PayrollDetails'];
type Input = Schemas['PayrollDetailsInput'];
type Destination = Schemas['SalaryDestination'];

type Dated = Omit<Schemas['GosiDatedFacts'], 'holds_today'>;

/** What the mock keeps of an employee beyond his record (T-0244 S8): in clear, as the mock never seals. */
export interface StoredPayrollDetails {
  salary_destination: Destination;
  payroll_card_number: string | null;
  foreign_account: string | null;
  foreign_bank_bic: string | null;
  foreign_bank_name: string | null;
  gosi_prior_periods: boolean | null;
  /** The parts registered at GOSI (#818); null on a row from before the split, where only the total is known. */
  gosi_registered_basic: number | null;
  gosi_registered_housing: number | null;
  gosi_registered_commission: number | null;
  gosi_registered_wage: number | null;
  gosi_registered_wage_on: string | null;
  /** The facts at the social insurance (T-0291); null = not recorded. */
  gosi_registered: boolean | null;
  gosi_number: string | null;
  gosi_registered_on: string | null;
  gosi_case: Schemas['GosiCase'] | null;
  gosi_change_reason: string | null;
  /** From when the two facts above hold, and what held before, oldest first. */
  gosi_applies_from: string | null;
  gosi_earlier: Dated[];
}

export interface PayrollDetailsMock {
  byEmployee: Map<string, StoredPayrollDetails>;
  /** The company recorded its exemption from paying wages through a bank (`payroll.cash_exemption_*`, Art. 90). */
  cashExempt: boolean;
  /** A run that pays him is being worked on: 409 PAYROLL_BUSY for a change that the shares follow. */
  payrollBusy: boolean;
  /** The closed months with a payslip of his, which a save that reads them otherwise names. */
  lockedMonths: Schemas['GosiLockedMonth'][];
}

const MOCKS = new WeakMap<PeopleDb, PayrollDetailsMock>();

/** The mock of one people db, made on first use (so the payroll mock and tests share it). */
export function payrollDetailsMock(db: PeopleDb): PayrollDetailsMock {
  let mock = MOCKS.get(db);
  if (!mock) {
    mock = { byEmployee: new Map(), cashExempt: false, payrollBusy: false, lockedMonths: [] };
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
  gosi_registered_basic: null,
  gosi_registered_housing: null,
  gosi_registered_commission: null,
  gosi_registered_wage: null,
  gosi_registered_wage_on: null,
  gosi_registered: null,
  gosi_number: null,
  gosi_registered_on: null,
  gosi_case: null,
  gosi_change_reason: null,
  gosi_applies_from: null,
  gosi_earlier: [],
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

/** `people::payroll_details::mask`: `*` for every character but the last 4 (all of them when 4 or fewer). */
export function mask(value: string): string {
  const hidden = value.length > 4 ? value.length - 4 : value.length;
  return '*'.repeat(hidden) + value.slice(hidden);
}

const START = '0000-00-00';
const dayOf = ({ applies_from }: Dated) => applies_from ?? START;
const allOf = (stored: StoredPayrollDetails): Dated[] => {
  const all = [...stored.gosi_earlier, { applies_from: stored.gosi_applies_from, gosi_registered: stored.gosi_registered, gosi_case: stored.gosi_case }];
  return all.filter((one) => one.applies_from !== null || one.gosi_registered !== null || one.gosi_case !== null);
};
const same = (one: Dated | undefined, other: Dated | undefined) => (one?.gosi_registered ?? null) === (other?.gosi_registered ?? null) && (one?.gosi_case ?? null) === (other?.gosi_case ?? null);
const heldOn = (all: readonly Dated[], day: string) => all.findLast((one) => dayOf(one) <= day);

/** `Timeline::record` of the server: the days of later facts come back while nothing says what becomes of them. */
function record(stored: StoredPayrollDetails, next: Dated, later: Input['gosi_later_facts']): Dated[] | { later: string[] } {
  const now: Dated = { applies_from: stored.gosi_applies_from, gosi_registered: stored.gosi_registered, gosi_case: stored.gosi_case };
  if (same(now, next) && now.applies_from === next.applies_from) return allOf(stored);
  const moved = same(now, next) && stored.gosi_earlier.every((one) => dayOf(one) <= dayOf(next));
  const all = moved ? stored.gosi_earlier : allOf(stored);
  const after = all.filter((one) => dayOf(one) > dayOf(next));
  if (!later && after.length > 0) return { later: after.map(dayOf) };
  return [...all.filter((one) => dayOf(one) < dayOf(next)), next, ...(later === 'KEEP' ? after : [])];
}

function view(db: PeopleDb, employeeId: string): Details {
  const { payroll_card_number, foreign_account, gosi_number, gosi_earlier, ...stored } = storedDetails(db, employeeId);
  const timeline = allOf({ ...storedDetails(db, employeeId), gosi_earlier });
  const today = heldOn(timeline, todayCivilDate());
  const employee = db.employees.find((one) => one.id === employeeId);
  return {
    employee_id: employeeId,
    ...stored,
    gosi_timeline: timeline.map((one) => ({ ...one, holds_today: one === today })),
    payroll_card_number_masked: payroll_card_number === null ? null : mask(payroll_card_number),
    foreign_account_masked: foreign_account === null ? null : mask(foreign_account),
    gosi_number_masked: gosi_number === null ? null : mask(gosi_number),
    iban_masked: employee?.iban ? mask(employee.iban) : null,
    has_iban: Boolean(employee?.iban),
    account_complete: accountComplete(db, employeeId),
  };
}

/** A sealed number of the write (#818): the masked echo of the stored one reads as omitted; omitted keeps it while the
 *  destination stays its own, else clears it; null clears it; anything else is the new number. */
function sealedChange(input: Input, field: 'payroll_card_number' | 'foreign_account', stored: string | null): Input[typeof field] | undefined {
  if (!(field in input)) return undefined;
  const given = input[field];
  if (typeof given === 'string' && stored !== null && given.trim() === mask(stored)) return undefined;
  return given;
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
  const basic = input.gosi_registered_basic ?? null;
  const housing = input.gosi_registered_housing ?? null;
  const commission = input.gosi_registered_commission ?? null;
  const wage = input.gosi_registered_wage ?? null;
  for (const [field, value] of [
    ['gosi_registered_basic', basic],
    ['gosi_registered_housing', housing],
    ['gosi_registered_commission', commission],
    ['gosi_registered_wage', wage],
  ] as const) {
    if (value !== null && value < 0) found.push({ field, code: 'NEGATIVE' });
  }
  if (basic !== null && housing === null) found.push({ field: 'gosi_registered_housing', code: 'BOTH_OR_NONE' });
  if (basic === null && housing !== null) found.push({ field: 'gosi_registered_basic', code: 'BOTH_OR_NONE' });
  if (commission !== null && (basic === null || housing === null)) found.push({ field: 'gosi_registered_commission', code: 'WITHOUT_BASIC' });
  if (basic !== null && housing !== null && wage !== null && wage !== basic + housing + (commission ?? 0)) {
    found.push({ field: 'gosi_registered_wage', code: 'TOTAL_MISMATCH' });
  }
  const wageGiven = [basic, housing, commission, wage].some((value) => value !== null);
  if (wageGiven !== Boolean(input.gosi_registered_wage_on)) found.push({ field: 'gosi_registered_wage_on', code: 'BOTH_OR_NONE' });
  return found;
}

/** `insurance_change` of the server (T-0291): what is left out stays, only what is new is judged, and a change needs its reason. */
function insuranceChange(input: Input, before: StoredPayrollDetails, saudi: boolean) {
  const refused: Array<{ field: string; code: string }> = [];
  const number = typeof input.gosi_number === 'string' ? compact(input.gosi_number) : input.gosi_number;
  const echoed = before.gosi_number !== null && number === mask(before.gosi_number);
  const after = {
    gosi_registered: input.gosi_registered === undefined ? before.gosi_registered : input.gosi_registered,
    gosi_number: number === undefined || echoed ? before.gosi_number : number,
    gosi_registered_on: input.gosi_registered_on === undefined ? before.gosi_registered_on : input.gosi_registered_on,
    gosi_case: input.gosi_case === undefined ? before.gosi_case : input.gosi_case,
    gosi_change_reason: before.gosi_change_reason,
    gosi_applies_from: input.gosi_applies_from === undefined ? before.gosi_applies_from : input.gosi_applies_from,
    gosi_earlier: before.gosi_earlier,
  };
  const isNew = (field: 'gosi_number' | 'gosi_registered_on' | 'gosi_case') => after[field] !== null && after[field] !== before[field];
  if (isNew('gosi_number') && !/^[0-9]{1,15}$/.test(after.gosi_number!)) refused.push({ field: 'gosi_number', code: 'INVALID_FORMAT' });
  for (const field of ['gosi_number', 'gosi_registered_on'] as const) if (after.gosi_registered !== true && isNew(field)) refused.push({ field, code: 'WITHOUT_REGISTRATION' });
  if (isNew('gosi_registered_on') && after.gosi_registered_on! > todayCivilDate()) refused.push({ field: 'gosi_registered_on', code: 'IN_FUTURE' });
  if (isNew('gosi_case') && !saudi) refused.push({ field: 'gosi_case', code: 'NOT_SAUDI' });
  const prior = (input.gosi_prior_periods ?? null) !== before.gosi_prior_periods;
  const facts = (['gosi_registered', 'gosi_number', 'gosi_registered_on', 'gosi_case', 'gosi_applies_from'] as const).filter((field) => after[field] !== before[field]);
  if (after.gosi_applies_from && !after.gosi_applies_from.endsWith('-01')) refused.push({ field: 'gosi_applies_from', code: 'NOT_MONTH_START' });
  if (input.gosi_applies_from === undefined && before.gosi_applies_from !== null && (facts.includes('gosi_registered') || facts.includes('gosi_case'))) refused.push({ field: 'gosi_applies_from', code: 'REQUIRED' });
  const recorded = record(before, { applies_from: after.gosi_applies_from, gosi_registered: after.gosi_registered, gosi_case: after.gosi_case }, input.gosi_later_facts);
  const later = 'later' in recorded ? recorded.later : [];
  if (!('later' in recorded)) {
    const latest = recorded.at(-1);
    Object.assign(after, { gosi_applies_from: latest?.applies_from ?? null, gosi_registered: latest?.gosi_registered ?? null, gosi_case: latest?.gosi_case ?? null, gosi_earlier: recorded.slice(0, -1) });
  }
  if (prior || facts.length > 0) {
    const reason = input.gosi_change_reason?.trim();
    if (!reason) refused.push({ field: 'gosi_change_reason', code: 'REQUIRED' });
    else if (reason.length > 500) refused.push({ field: 'gosi_change_reason', code: 'TOO_LONG' });
    else after.gosi_change_reason = reason;
  }
  return { after, refused, later, prior, shares: prior || (['gosi_registered', 'gosi_case', 'gosi_applies_from'] as const).some((field) => facts.includes(field)) };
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
    // One whole number (#818): the mock does not check `people.payroll_details.reveal` (the screen hides the button).
    http.post('*/v1/people/employees/:id/payroll-details/reveal', async ({ params, request }) => {
      const id = String(params.id);
      if (!known(id)) return errorBody(404, 'NOT_FOUND');
      const { field } = (await request.json()) as Schemas['PayrollNumberRevealInput'];
      const stored = storedDetails(db, id);
      const employee = db.employees.find((one) => one.id === id);
      const value =
        field === 'IBAN' ? (employee?.iban ?? null) : field === 'PAYROLL_CARD_NUMBER' ? stored.payroll_card_number : field === 'GOSI_NUMBER' ? stored.gosi_number : stored.foreign_account;
      const body: Schemas['PayrollNumberRevealed'] = { employee_id: id, field, value };
      return HttpResponse.json(body, noStore);
    }),
    http.put('*/v1/people/employees/:id/payroll-details', async ({ params, request }) => {
      const id = String(params.id);
      if (!known(id)) return errorBody(404, 'NOT_FOUND');
      const given = (await request.json()) as Input;
      const before = storedDetails(db, id);
      const card = sealedChange(given, 'payroll_card_number', before.payroll_card_number);
      const foreign = sealedChange(given, 'foreign_account', before.foreign_account);
      const input: Input = { ...given };
      delete input.payroll_card_number;
      delete input.foreign_account;
      if (card !== undefined) input.payroll_card_number = card;
      if (foreign !== undefined) input.foreign_account = foreign;
      const insurance = insuranceChange(input, before, db.employees.find((one) => one.id === id)?.nationality === 'SAU');
      const refused = [...refusals(input), ...insurance.refused];
      if (refused.length > 0) return errorBody(400, 'VALIDATION_FAILED', refused);
      if (input.salary_destination === 'CASH' && before.salary_destination !== 'CASH' && !payrollDetailsMock(db).cashExempt) {
        return errorBody(409, 'CONFLICT', [{ field: 'salary_destination', code: 'CASH_NOT_EXEMPT' }]);
      }
      if (insurance.later.length > 0) {
        return errorBody(409, 'CONFLICT', [{ field: 'gosi_later_facts', code: 'LATER_FACTS' }, ...insurance.later.map((day) => ({ field: `gosi_timeline:${day}`, code: 'LATER_FACTS' }))]);
      }
      if (payrollDetailsMock(db).payrollBusy && insurance.shares) return errorBody(409, 'CONFLICT', [{ field: 'month', code: 'PAYROLL_BUSY' }]);
      const text = (value: string | null | undefined) => (value ? compact(value) : null);
      const sealed = (field: 'payroll_card_number' | 'foreign_account', own: Destination) =>
        field in input ? text(input[field]) : input.salary_destination === own ? before[field] : null;
      const basic = input.gosi_registered_basic ?? null;
      const housing = input.gosi_registered_housing ?? null;
      const commission = input.gosi_registered_commission ?? null;
      payrollDetailsMock(db).byEmployee.set(id, {
        salary_destination: input.salary_destination,
        payroll_card_number: sealed('payroll_card_number', 'PAYROLL_CARD'),
        foreign_account: sealed('foreign_account', 'FOREIGN_BANK_ACCOUNT'),
        foreign_bank_bic: text(input.foreign_bank_bic),
        foreign_bank_name: input.foreign_bank_name?.trim() || null,
        gosi_prior_periods: input.gosi_prior_periods ?? null,
        gosi_registered_basic: basic,
        gosi_registered_housing: housing,
        gosi_registered_commission: commission,
        gosi_registered_wage: basic !== null && housing !== null ? basic + housing + (commission ?? 0) : (input.gosi_registered_wage ?? null),
        gosi_registered_wage_on: input.gosi_registered_wage_on ?? null,
        ...insurance.after,
      });
      // From the first month that reads otherwise on.
      const [was, is] = [allOf(before), allOf(storedDetails(db, id))];
      const first = insurance.prior ? START : [START, ...[...was, ...is].map(dayOf)].sort().find((day) => !same(heldOn(was, day), heldOn(is, day)));
      const locked = first === undefined ? [] : payrollDetailsMock(db).lockedMonths.filter(({ month }) => `${month}-01` >= first);
      return HttpResponse.json({ ...view(db, id), ...(locked.length > 0 ? { gosi_locked_months: locked } : {}) }, noStore);
    }),
  ];
}
