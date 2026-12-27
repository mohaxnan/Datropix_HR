import type { Schemas } from '@datropix/api-client';
import { isCivilDate } from '@datropix/date-utils';
import { toLatinDigits } from '@/lib/digits';
import { halalasToRiyals, parseRiyals } from '../contractForm';
import { ibanChecksumOk, normalizeIban } from '../employeeForm';

// Where an employee's salary is paid and his GOSI facts (T-0244 S8, `GET/PUT …/employees/{id}/payroll-details`,
// knowledge/payroll-exports-and-part-time.md §4 and §7). The numbers are personal data: they live in this form's state
// only while it is open, are never logged and never stored in the browser.

export type PayrollDetails = Schemas['PayrollDetails'];
export type PayrollDetailsInput = Schemas['PayrollDetailsInput'];
export type SalaryDestination = Schemas['SalaryDestination'];

export const SALARY_DESTINATIONS: readonly SalaryDestination[] = ['BANK_ACCOUNT_KSA', 'PAYROLL_CARD', 'FOREIGN_BANK_ACCOUNT', 'CASH'];

export type DetailsField =
  | 'salary_destination'
  | 'payroll_card_number'
  | 'foreign_account'
  | 'foreign_bank_bic'
  | 'foreign_bank_name'
  | 'gosi_prior_periods'
  | 'gosi_registered_wage'
  | 'gosi_registered_wage_on';

/** The account fields each destination has; the server refuses the others (NOT_FOR_DESTINATION). */
export const DESTINATION_FIELDS: Record<SalaryDestination, readonly DetailsField[]> = {
  BANK_ACCOUNT_KSA: [],
  PAYROLL_CARD: ['payroll_card_number'],
  FOREIGN_BANK_ACCOUNT: ['foreign_account', 'foreign_bank_bic', 'foreign_bank_name'],
  CASH: [],
};

/** `gosi_prior_periods` as a choice: true / false, or left to the hire date (null). */
export type PriorPeriods = 'DERIVE' | 'YES' | 'NO';

export interface DetailsValues {
  salary_destination: SalaryDestination;
  payroll_card_number: string;
  foreign_account: string;
  foreign_bank_bic: string;
  foreign_bank_name: string;
  gosi_prior_periods: PriorPeriods;
  /** Riyals as typed. */
  gosi_registered_wage: string;
  gosi_registered_wage_on: string;
}
export type DetailsErrors = Partial<Record<DetailsField, string>>;

const priorOf = (value: boolean | null): PriorPeriods => (value === null ? 'DERIVE' : value ? 'YES' : 'NO');

/** The two sealed numbers: the read gives them masked only; an empty field keeps the one on file (a missing key). */
export type SealedField = 'payroll_card_number' | 'foreign_account';
export const SEALED_FIELDS: readonly SealedField[] = ['payroll_card_number', 'foreign_account'];

const MASKED = { payroll_card_number: 'payroll_card_number_masked', foreign_account: 'foreign_account_masked' } as const;

/** The masked number on file (`*` for all but the last 4), or null when there is none. */
export const maskedNumber = (details: PayrollDetails, field: SealedField): string | null => details[MASKED[field]];

/** The last 4 characters of a number on file, or null when there is none. */
export function lastFour(details: PayrollDetails, field: SealedField): string | null {
  const value = maskedNumber(details, field);
  return value ? value.slice(-4) : null;
}

/** The number the saved destination holds that a change to `next` would remove on save (u822-4). */
export function droppedNumber(details: PayrollDetails, next: SalaryDestination): SealedField | null {
  if (details.salary_destination === next) return null;
  if (details.salary_destination === 'PAYROLL_CARD' && details.payroll_card_number_masked) return 'payroll_card_number';
  if (details.salary_destination === 'FOREIGN_BANK_ACCOUNT' && details.foreign_account_masked) return 'foreign_account';
  return null;
}

export function detailsValues(details: PayrollDetails): DetailsValues {
  return {
    salary_destination: details.salary_destination,
    // Never prefilled: the form shows only the last 4 in a hint, and an empty field keeps the number on file.
    payroll_card_number: '',
    foreign_account: '',
    foreign_bank_bic: details.foreign_bank_bic ?? '',
    foreign_bank_name: details.foreign_bank_name ?? '',
    gosi_prior_periods: priorOf(details.gosi_prior_periods),
    gosi_registered_wage: details.gosi_registered_wage === null ? '' : halalasToRiyals(details.gosi_registered_wage),
    gosi_registered_wage_on: details.gosi_registered_wage_on ?? '',
  };
}

/** Spaces out, Arabic-Indic digits to 0–9, upper case: as the server reads a number. */
export const compact = (value: string) => normalizeIban(value);

/** Two letters then two digits, at least 15 long: the shape of an IBAN (the server's `looks_like_iban`). */
const looksLikeIban = (value: string) => value.length >= 15 && /^[A-Z]{2}[0-9]{2}/.test(value);

const CARD = /^[0-9]{20}$/;
const FOREIGN_ACCOUNT = /^[0-9A-Z]{1,34}$/;
const BIC = /^[A-Z]{6}[A-Z0-9]{2}([A-Z0-9]{3})?$/;
const BANK_NAME_MAX = 140;

/** Field → i18n key of the problem, checked like the server does (`people::payroll_details::validate`). */
export function validateDetails(values: DetailsValues): DetailsErrors {
  const errors: DetailsErrors = {};
  const destination = values.salary_destination;
  if (destination === 'PAYROLL_CARD') {
    const card = compact(values.payroll_card_number);
    if (card && !CARD.test(card)) errors.payroll_card_number = 'people:payrollDetails.error.card';
  }
  if (destination === 'FOREIGN_BANK_ACCOUNT') {
    const account = compact(values.foreign_account);
    if (account) {
      if (!FOREIGN_ACCOUNT.test(account) || (looksLikeIban(account) && !ibanChecksumOk(account))) {
        errors.foreign_account = 'people:payrollDetails.error.foreignAccount';
      } else if (account.startsWith('SA') && looksLikeIban(account)) {
        errors.foreign_account = 'people:payrollDetails.error.SAUDI_IBAN';
      }
    }
    const bic = compact(values.foreign_bank_bic);
    if (bic && !BIC.test(bic)) errors.foreign_bank_bic = 'people:payrollDetails.error.bic';
    if (values.foreign_bank_name.trim().length > BANK_NAME_MAX) errors.foreign_bank_name = 'people:payrollDetails.error.bankName';
  }
  const wageText = values.gosi_registered_wage.trim();
  const wage = wageText ? parseRiyals(wageText) : null;
  if (wageText && wage === null) errors.gosi_registered_wage = 'people:contractForm.error.money';
  const on = toLatinDigits(values.gosi_registered_wage_on.trim());
  if (on && !isCivilDate(on)) errors.gosi_registered_wage_on = 'people:form.error.date';
  else if (!errors.gosi_registered_wage && Boolean(wageText) !== Boolean(on)) {
    errors[wageText ? 'gosi_registered_wage_on' : 'gosi_registered_wage'] = 'people:payrollDetails.error.BOTH_OR_NONE';
  }
  return errors;
}

/**
 * The request body: only the account fields of the chosen destination. A sealed number is sent only when HR typed one:
 * a missing key keeps the number on file while the destination stays its own (#818); moving to another destination
 * drops it on the server. Never null.
 *
 * `stored` carries the GOSI wage parts this form does not edit yet: they go back unchanged while the total HR leaves is
 * their sum; a changed total is sent alone (the server then keeps the total without parts).
 */
export function toDetailsInput(values: DetailsValues, stored?: PayrollDetails): PayrollDetailsInput {
  const destination = values.salary_destination;
  const wageText = values.gosi_registered_wage.trim();
  const wage = wageText ? parseRiyals(wageText) : null;
  const on = toLatinDigits(values.gosi_registered_wage_on.trim());
  const input: PayrollDetailsInput = {
    salary_destination: destination,
    gosi_prior_periods: values.gosi_prior_periods === 'DERIVE' ? null : values.gosi_prior_periods === 'YES',
    gosi_registered_wage: wage,
    gosi_registered_wage_on: on || null,
  };
  const basic = stored?.gosi_registered_basic ?? null;
  const housing = stored?.gosi_registered_housing ?? null;
  if (stored && wage !== null && basic !== null && housing !== null && wage === stored.gosi_registered_wage) {
    input.gosi_registered_basic = basic;
    input.gosi_registered_housing = housing;
    if (stored.gosi_registered_commission !== null) input.gosi_registered_commission = stored.gosi_registered_commission;
  }
  for (const field of SEALED_FIELDS) {
    if (!DESTINATION_FIELDS[destination].includes(field)) continue;
    const typed = compact(values[field]);
    if (typed) input[field] = typed;
  }
  if (destination === 'FOREIGN_BANK_ACCOUNT') {
    const bic = compact(values.foreign_bank_bic);
    if (bic) input.foreign_bank_bic = bic;
    const name = values.foreign_bank_name.trim();
    if (name) input.foreign_bank_name = name;
  }
  return input;
}

const FIELDS: ReadonlySet<string> = new Set<DetailsField>([
  'salary_destination',
  'payroll_card_number',
  'foreign_account',
  'foreign_bank_bic',
  'foreign_bank_name',
  'gosi_prior_periods',
  'gosi_registered_wage',
  'gosi_registered_wage_on',
]);

const SERVER_CODES: Record<string, string> = {
  CASH_NOT_EXEMPT: 'people:payrollDetails.error.CASH_NOT_EXEMPT',
  NOT_FOR_DESTINATION: 'people:payrollDetails.error.NOT_FOR_DESTINATION',
  SAUDI_IBAN: 'people:payrollDetails.error.SAUDI_IBAN',
  BOTH_OR_NONE: 'people:payrollDetails.error.BOTH_OR_NONE',
  NEGATIVE: 'people:contractForm.error.money',
  TOO_LONG: 'people:payrollDetails.error.bankName',
};

/** The words for a format refusal of each field (the server says only INVALID_FORMAT). */
const FORMAT_KEYS: Partial<Record<DetailsField, string>> = {
  payroll_card_number: 'people:payrollDetails.error.card',
  foreign_account: 'people:payrollDetails.error.foreignAccount',
  foreign_bank_bic: 'people:payrollDetails.error.bic',
  gosi_registered_wage_on: 'people:form.error.date',
};

/** Server `details` (400 / 409) → field → i18n key. Unknown fields are left to the summary message. */
export function detailsServerErrors(details: ReadonlyArray<{ field: string; code: string }>): DetailsErrors {
  const errors: DetailsErrors = {};
  for (const { field, code } of details) {
    if (!FIELDS.has(field)) continue;
    const name = field as DetailsField;
    errors[name] = SERVER_CODES[code] ?? FORMAT_KEYS[name] ?? 'people:form.error.invalid';
  }
  return errors;
}

/** What the account of the chosen destination still lacks, as the payroll reads it (`MISSING_ACCOUNT` / `NO_IBAN`). */
export function accountGap(details: PayrollDetails): 'noIban' | 'missingAccount' | 'cash' | null {
  if (details.salary_destination === 'CASH') return 'cash';
  if (details.account_complete) return null;
  return details.salary_destination === 'BANK_ACCOUNT_KSA' ? 'noIban' : 'missingAccount';
}
