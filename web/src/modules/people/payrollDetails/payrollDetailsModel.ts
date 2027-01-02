import type { Schemas } from '@datropix/api-client';
import { isCivilDate, todayCivilDate } from '@datropix/date-utils';
import { toLatinDigits } from '@/lib/digits';
import { halalasToRiyals, parseRiyals } from '../contractForm';
import { ibanChecksumOk, normalizeIban } from '../employeeForm';

// Where an employee's salary is paid and his GOSI facts (T-0244 S8, `GET/PUT …/employees/{id}/payroll-details`,
// knowledge/payroll-exports-and-part-time.md §4 and §7). The numbers are personal data: they live in this form's state
// only while it is open, are never logged and never stored in the browser.

export type PayrollDetails = Schemas['PayrollDetails'];
export type PayrollDetailsInput = Schemas['PayrollDetailsInput'];
export type SalaryDestination = Schemas['SalaryDestination'];
/** Which whole number a reveal asks for. */
export type RevealField = Schemas['PayrollNumberField'];

export const SALARY_DESTINATIONS: readonly SalaryDestination[] = ['BANK_ACCOUNT_KSA', 'PAYROLL_CARD', 'FOREIGN_BANK_ACCOUNT', 'CASH'];

export type DetailsField =
  | 'salary_destination'
  | 'payroll_card_number'
  | 'foreign_account'
  | 'foreign_bank_bic'
  | 'foreign_bank_name'
  | 'gosi_prior_periods'
  | 'gosi_registered_basic'
  | 'gosi_registered_housing'
  | 'gosi_registered_commission'
  | 'gosi_registered_wage'
  | 'gosi_registered_wage_on'
  | 'gosi_registered'
  | 'gosi_number'
  | 'gosi_registered_on'
  | 'gosi_case'
  | 'gosi_applies_from'
  | 'gosi_change_reason';

/** The account fields each destination has; the server refuses the others (NOT_FOR_DESTINATION). */
export const DESTINATION_FIELDS: Record<SalaryDestination, readonly DetailsField[]> = {
  BANK_ACCOUNT_KSA: [],
  PAYROLL_CARD: ['payroll_card_number'],
  FOREIGN_BANK_ACCOUNT: ['foreign_account', 'foreign_bank_bic', 'foreign_bank_name'],
  CASH: [],
};

/** `gosi_prior_periods` as a choice: true / false, or left to the hire date (null). */
export type PriorPeriods = 'DERIVE' | 'YES' | 'NO';

/** Is he registered: yes, no, or not recorded (null), which the payroll takes for yes (T-0291). */
export type Registered = 'UNKNOWN' | 'YES' | 'NO';
export const REGISTERED: readonly Registered[] = ['UNKNOWN', 'YES', 'NO'];
export const GOSI_CASES = ['ACTIVE', 'PENSIONER'] as const satisfies readonly Schemas['GosiCase'][];

/** As it is recorded (or not chosen yet, once the facts change), from the beginning, or from a month that is typed. */
export type FactsFrom = 'RECORDED' | 'BEGINNING' | 'MONTH';
export type DatedFacts = Schemas['GosiDatedFacts'];

/** The value is an error shown at the day the facts hold from, however it was typed. */
export const errorFieldOf = (field: ValueField): DetailsField => (field === 'gosi_from' || field === 'gosi_from_month' ? 'gosi_applies_from' : field);
/** Another answer to one of these may leave other later facts in the way. */
export const DATED_VALUES: readonly ValueField[] = ['gosi_registered', 'gosi_case', 'gosi_from', 'gosi_from_month'];

/** The two parts of the details, each with its own form; the server keeps them as one record. */
export type DetailsPart = 'destination' | 'insurance';

export interface DetailsValues {
  salary_destination: SalaryDestination;
  payroll_card_number: string;
  foreign_account: string;
  foreign_bank_bic: string;
  foreign_bank_name: string;
  gosi_prior_periods: PriorPeriods;
  /** The parts registered at GOSI, riyals as typed: the main input; the whole wage is their sum. */
  gosi_registered_basic: string;
  gosi_registered_housing: string;
  gosi_registered_commission: string;
  /** A whole wage on file from before the split (no parts), halalas: kept while HR enters no parts and keeps its date. */
  legacy_total: number | null;
  gosi_registered_wage_on: string;
  /** HR asked to remove the sealed number of the chosen destination (sent as null). */
  clear_number: boolean;
  gosi_registered: Registered;
  /** A new number; empty keeps the one on file. */
  gosi_number: string;
  clear_gosi_number: boolean;
  gosi_registered_on: string;
  /** '' = not recorded. */
  gosi_case: '' | Schemas['GosiCase'];
  /** From when the registration and the case hold. */
  gosi_from: FactsFrom;
  /** `YYYY-MM`, with MONTH. */
  gosi_from_month: string;
  /** What becomes of facts that begin later; null until the server asked. */
  gosi_later_facts: Schemas['GosiLaterFacts'] | null;
  gosi_change_reason: string;
}
export type DetailsErrors = Partial<Record<DetailsField, string>>;
/** The fields the form types into (the whole wage is worked out from the parts, never typed). */
export type ValueField = Exclude<DetailsField, 'gosi_registered_wage' | 'gosi_applies_from'> | 'gosi_from' | 'gosi_from_month';

export const registeredOf = (value: boolean | null | undefined): Registered => (value == null ? 'UNKNOWN' : value ? 'YES' : 'NO');
export const priorOf = (value: boolean | null): PriorPeriods => (value === null ? 'DERIVE' : value ? 'YES' : 'NO');

/** Whether he is registered and his case, month by month; what is read without it holds from the beginning. */
export function timelineOf({ gosi_timeline: timeline, gosi_registered, gosi_case, gosi_applies_from }: PayrollDetails): readonly DatedFacts[] {
  if (timeline) return timeline;
  return gosi_registered == null && gosi_case == null ? [] : [{ applies_from: gosi_applies_from ?? null, gosi_registered: gosi_registered ?? null, gosi_case: gosi_case ?? null, holds_today: true }];
}

/** What the month of today is counted with; the facts of the details themselves are the latest recorded, which may lie ahead. */
export const heldToday = (details: PayrollDetails): Pick<DatedFacts, 'gosi_registered' | 'gosi_case'> => timelineOf(details).find(({ holds_today }) => holds_today) ?? { gosi_registered: null, gosi_case: null };

/** The two sealed numbers: the read gives them masked only; an empty field keeps the one on file (a missing key). */
export type SealedField = 'payroll_card_number' | 'foreign_account';
export const SEALED_FIELDS: readonly SealedField[] = ['payroll_card_number', 'foreign_account'];

const MASKED = { payroll_card_number: 'payroll_card_number_masked', foreign_account: 'foreign_account_masked' } as const;

/** The masked number on file (`*` for all but the last 4), or null when there is none. */
export const maskedNumber = (details: PayrollDetails, field: SealedField): string | null => details[MASKED[field]];

/** The last 4 characters of a masked number; null when it shows none, as of one of 4 characters or fewer. */
export const lastFour = (masked: string): string | null => (masked.endsWith('*') ? null : masked.slice(-4));

/** The number the saved destination holds that a change to `next` would remove on save (u822-4). */
export function droppedNumber(details: PayrollDetails, next: SalaryDestination): SealedField | null {
  if (details.salary_destination === next) return null;
  if (details.salary_destination === 'PAYROLL_CARD' && details.payroll_card_number_masked) return 'payroll_card_number';
  if (details.salary_destination === 'FOREIGN_BANK_ACCOUNT' && details.foreign_account_masked) return 'foreign_account';
  return null;
}

const riyals = (halalas: number | null) => (halalas === null ? '' : halalasToRiyals(halalas));

const PARTS = ['gosi_registered_basic', 'gosi_registered_housing', 'gosi_registered_commission'] as const;

/** The parts as halalas (null = empty or not a sum of money), and the whole wage worked out from them. */
export function gosiParts(values: DetailsValues) {
  const read = (field: (typeof PARTS)[number]) => {
    const text = values[field].trim();
    return text ? parseRiyals(text) : null;
  };
  const basic = read('gosi_registered_basic');
  const housing = read('gosi_registered_housing');
  const commission = read('gosi_registered_commission');
  // No total while any typed part does not read as money (u840-15): the line never shows a sum HR did not type.
  const unreadable = PARTS.some((field) => values[field].trim() !== '' && parseRiyals(values[field].trim()) === null);
  const total = !unreadable && basic !== null && housing !== null ? basic + housing + (commission ?? 0) : null;
  return { basic, housing, commission, total };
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
    gosi_registered_basic: riyals(details.gosi_registered_basic),
    gosi_registered_housing: riyals(details.gosi_registered_housing),
    gosi_registered_commission: riyals(details.gosi_registered_commission),
    legacy_total: details.gosi_registered_basic === null ? details.gosi_registered_wage : null,
    gosi_registered_wage_on: details.gosi_registered_wage_on ?? '',
    clear_number: false,
    gosi_registered: registeredOf(details.gosi_registered),
    gosi_number: '',
    clear_gosi_number: false,
    gosi_registered_on: details.gosi_registered_on ?? '',
    gosi_case: details.gosi_case ?? '',
    gosi_from: 'RECORDED',
    gosi_from_month: '',
    gosi_later_facts: null,
    gosi_change_reason: '',
  };
}

/** Spaces out, Arabic-Indic digits to 0–9, upper case: as the server reads a number. */
export const compact = (value: string) => normalizeIban(value);

/** Two letters then two digits, at least 15 long: the shape of an IBAN (the server's `looks_like_iban`). */
const looksLikeIban = (value: string) => value.length >= 15 && /^[A-Z]{2}[0-9]{2}/.test(value);

const PART_OF = { gosi_registered_basic: 'basic', gosi_registered_housing: 'housing', gosi_registered_commission: 'commission' } as const;

const CARD = /^[0-9]{20}$/;
const FOREIGN_ACCOUNT = /^[0-9A-Z]{1,34}$/;
const BIC = /^[A-Z]{6}[A-Z0-9]{2}([A-Z0-9]{3})?$/;
const BANK_NAME_MAX = 140;
const GOSI_NUMBER = /^[0-9]{1,15}$/;
const REASON_MAX = 500;

const isSaudiCase = (details: PayrollDetails, saudi: boolean) => saudi || details.gosi_case != null;
/** Whether he draws a pension is asked of a Saudi; one recorded for somebody else can still be taken out. */
export const asksCase = (values: DetailsValues, details: PayrollDetails, saudi: boolean): boolean => values.gosi_registered !== 'NO' && isSaudiCase(details, saudi);

/**
 * What of his insurance facts the form changes (T-0291). A fact that is not shown, or not touched, is left out: the server
 * keeps it, and judges only what is new. The number and the date are asked only of who is registered.
 */
export function insuranceChange(values: DetailsValues, details: PayrollDetails): Pick<PayrollDetailsInput, 'gosi_registered' | 'gosi_number' | 'gosi_registered_on' | 'gosi_case' | 'gosi_applies_from'> {
  const change: ReturnType<typeof insuranceChange> = changedFacts(values, details);
  const from = factsFrom(values);
  const recorded = details.gosi_applies_from ?? null;
  const other = 'gosi_registered' in change || 'gosi_case' in change;
  // Without a date the server would take other facts for those of the day that is recorded: it wants it said again.
  if (from !== undefined && (other ? from !== null || recorded !== null : timelineOf(details).length > 0 && from !== recorded)) change.gosi_applies_from = from;
  if (values.gosi_registered === 'YES') {
    const number = compact(values.gosi_number);
    if (number) change.gosi_number = number;
    else if (values.clear_gosi_number && details.gosi_number_masked) change.gosi_number = null;
    const on = toLatinDigits(values.gosi_registered_on.trim()) || null;
    if (on !== (details.gosi_registered_on ?? null)) change.gosi_registered_on = on;
  }
  return change;
}

const MONTH = /^\d{4}-(0[1-9]|1[0-2])$/;
const typedMonth = (values: DetailsValues) => toLatinDigits(values.gosi_from_month.trim());
/** The first day the facts of the form hold from: null = from the beginning, undefined = not said. */
function factsFrom(values: DetailsValues): string | null | undefined {
  if (values.gosi_from === 'BEGINNING') return null;
  return values.gosi_from === 'MONTH' && MONTH.test(typedMonth(values)) ? `${typedMonth(values)}-01` : undefined;
}

function changedFacts(values: DetailsValues, details: PayrollDetails): Pick<PayrollDetailsInput, 'gosi_registered' | 'gosi_case'> {
  const change: ReturnType<typeof changedFacts> = {};
  if (values.gosi_registered !== registeredOf(details.gosi_registered)) change.gosi_registered = values.gosi_registered === 'UNKNOWN' ? null : values.gosi_registered === 'YES';
  if (values.gosi_registered !== 'NO' && values.gosi_case !== (details.gosi_case ?? '')) change.gosi_case = values.gosi_case || null;
  return change;
}
/** The registration or the case is another one than the latest recorded. */
export const changesFacts = (values: DetailsValues, details: PayrollDetails): boolean => Object.keys(changedFacts(values, details)).length > 0;
/**
 * What the choice of the day does, as the server records it: facts that stay the same are moved to the month, so the months between
 * the two dates go back to what was recorded before.
 */
export const fromHint = (values: DetailsValues, details: PayrollDetails): FactsFrom | 'MOVED' | 'CHOOSE' => {
  const changes = changesFacts(values, details);
  if (values.gosi_from === 'RECORDED') return changes ? 'CHOOSE' : 'RECORDED';
  return values.gosi_from === 'MONTH' && !changes ? 'MOVED' : values.gosi_from;
};
/** From when it holds is asked with every change of them, and can be corrected once something is recorded. */
export const asksFrom = (values: DetailsValues, details: PayrollDetails): boolean => changesFacts(values, details) || timelineOf(details).length > 0;

const priorChanged = (values: DetailsValues, details: PayrollDetails) => values.gosi_prior_periods !== priorOf(details.gosi_prior_periods);
/** The server asks for the reason of these changes. */
export const needsReason = (values: DetailsValues, details: PayrollDetails): boolean => priorChanged(values, details) || Object.keys(insuranceChange(values, details)).length > 0;
/** The shares follow these facts; the number and the date change no amount. */
export const changesShares = (values: DetailsValues, details: PayrollDetails): boolean => {
  const change = insuranceChange(values, details);
  return priorChanged(values, details) || 'gosi_registered' in change || 'gosi_case' in change || 'gosi_applies_from' in change;
};

function insuranceErrors(values: DetailsValues, details: PayrollDetails): DetailsErrors {
  const errors: DetailsErrors = {};
  const change = insuranceChange(values, details);
  if (change.gosi_number && !GOSI_NUMBER.test(change.gosi_number)) errors.gosi_number = 'people:payrollDetails.error.gosiNumber';
  if (change.gosi_registered_on) {
    if (!isCivilDate(change.gosi_registered_on)) errors.gosi_registered_on = 'people:form.error.date';
    else if (change.gosi_registered_on > todayCivilDate()) errors.gosi_registered_on = 'people:payrollDetails.error.IN_FUTURE';
  }
  if (values.gosi_from === 'MONTH' ? !MONTH.test(typedMonth(values)) : values.gosi_from === 'RECORDED' && changesFacts(values, details)) errors.gosi_applies_from = 'people:payrollDetails.error.fromMonth';
  if (needsReason(values, details)) {
    const reason = values.gosi_change_reason.trim();
    if (!reason) errors.gosi_change_reason = 'people:payrollDetails.error.reason';
    else if (reason.length > REASON_MAX) errors.gosi_change_reason = 'people:payrollDetails.error.reasonLong';
  }
  return errors;
}

/** Field → i18n key of the problem, checked like the server does (`people::payroll_details::validate`). */
export function validateDetails(values: DetailsValues, details: PayrollDetails): DetailsErrors {
  const errors: DetailsErrors = insuranceErrors(values, details);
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
  // The parts, as the server checks them (`gosi_wage`): basic and housing together, commission only with both.
  const typed = (field: (typeof PARTS)[number]) => values[field].trim() !== '';
  const parts = gosiParts(values);
  for (const field of PARTS) {
    if (typed(field) && parts[PART_OF[field]] === null) errors[field] = 'people:contractForm.error.money';
  }
  if (!errors.gosi_registered_basic && !errors.gosi_registered_housing) {
    if (typed('gosi_registered_basic') && !typed('gosi_registered_housing')) errors.gosi_registered_housing = 'people:payrollDetails.error.partsPair';
    if (!typed('gosi_registered_basic') && typed('gosi_registered_housing')) errors.gosi_registered_basic = 'people:payrollDetails.error.partsPair';
  }
  if (!errors.gosi_registered_commission && typed('gosi_registered_commission') && !(typed('gosi_registered_basic') && typed('gosi_registered_housing'))) {
    errors.gosi_registered_commission = 'people:payrollDetails.error.WITHOUT_BASIC';
  }
  const anyPart = PARTS.some(typed);
  const on = toLatinDigits(values.gosi_registered_wage_on.trim());
  if (on && !isCivilDate(on)) errors.gosi_registered_wage_on = 'people:form.error.date';
  else if (anyPart && !on) errors.gosi_registered_wage_on = 'people:payrollDetails.error.BOTH_OR_NONE';
  else if (on && !anyPart && values.legacy_total === null) errors.gosi_registered_basic = 'people:payrollDetails.error.BOTH_OR_NONE';
  return errors;
}

/**
 * The request body: only the account fields of the chosen destination. A sealed number is sent only when HR typed one,
 * or as null when HR asked to remove it; else the key is left out and the server keeps the number on file while the
 * destination stays its own (moving to another destination drops it on the server).
 *
 * GOSI: the parts are sent and the server works out the whole wage; without parts, a whole wage on file from before the
 * split is sent back while its date stays; with no parts and no date, everything is cleared.
 */
export function toDetailsInput(values: DetailsValues, details: PayrollDetails): PayrollDetailsInput {
  const destination = values.salary_destination;
  const on = toLatinDigits(values.gosi_registered_wage_on.trim());
  const parts = gosiParts(values);
  const input: PayrollDetailsInput = {
    salary_destination: destination,
    gosi_prior_periods: values.gosi_prior_periods === 'DERIVE' ? null : values.gosi_prior_periods === 'YES',
    gosi_registered_basic: parts.basic,
    gosi_registered_housing: parts.housing,
    gosi_registered_commission: parts.commission,
    gosi_registered_wage: parts.total === null && on ? values.legacy_total : null,
    gosi_registered_wage_on: on || null,
  };
  Object.assign(input, insuranceChange(values, details));
  if (values.gosi_later_facts && changesShares(values, details)) input.gosi_later_facts = values.gosi_later_facts;
  if (needsReason(values, details)) input.gosi_change_reason = values.gosi_change_reason.trim();
  if (parts.total !== null) delete input.gosi_registered_wage;
  for (const field of SEALED_FIELDS) {
    if (!DESTINATION_FIELDS[destination].includes(field)) continue;
    const typed = compact(values[field]);
    if (typed) input[field] = typed;
    else if (values.clear_number) input[field] = null;
  }
  if (destination === 'FOREIGN_BANK_ACCOUNT') {
    const bic = compact(values.foreign_bank_bic);
    if (bic) input.foreign_bank_bic = bic;
    const name = values.foreign_bank_name.trim();
    if (name) input.foreign_bank_name = name;
  }
  return input;
}

const WAGE_FIELDS = [...PARTS, 'legacy_total', 'gosi_registered_wage_on'] as const;

/** The registered wage is one fact: its parts mean nothing without each other and without the day they were confirmed. */
const wageFact = (total: number | null, parts: ReadonlyArray<number | null> | null, on: string | null) => (parts ? JSON.stringify([parts, on]) : on ? JSON.stringify([total, on]) : null);

/** As the server masks a number (`people::payroll_details::mask`): all of one of 4 characters or fewer. */
const maskOf = (value: string) => (value.length > 4 ? '*'.repeat(value.length - 4) + value.slice(-4) : '*'.repeat(value.length));

type Facts = Record<string, string | null>;

const datedText = (timeline: readonly DatedFacts[]) => JSON.stringify(timeline.map(({ applies_from, gosi_registered, gosi_case }) => [applies_from ?? null, gosi_registered ?? null, gosi_case ?? null]));

/** What is on file, each fact so that two readings can be compared. */
function factsOf(details: PayrollDetails): Facts {
  const basic = details.gosi_registered_basic;
  return {
    salary_destination: details.salary_destination,
    payroll_card_number: details.payroll_card_number_masked,
    foreign_account: details.foreign_account_masked,
    foreign_bank_bic: details.foreign_bank_bic,
    foreign_bank_name: details.foreign_bank_name,
    gosi_dated: datedText(timelineOf(details)),
    gosi_prior_periods: priorOf(details.gosi_prior_periods),
    gosi_number: details.gosi_number_masked ?? null,
    gosi_registered_on: details.gosi_registered_on ?? null,
    gosi_registered_wage: wageFact(details.gosi_registered_wage, basic === null ? null : [basic, details.gosi_registered_housing, details.gosi_registered_commission], details.gosi_registered_wage_on),
  };
}

const wageTyped = (values: DetailsValues) => {
  const { basic, housing, commission, total } = gosiParts(values);
  return wageFact(values.legacy_total, total === null ? null : [basic, housing, commission], toLatinDigits(values.gosi_registered_wage_on.trim()) || null);
};

const changesDated = (values: DetailsValues, opened: PayrollDetails) => changesFacts(values, opened) || 'gosi_applies_from' in insuranceChange(values, opened);

/** The dated facts that are asked for are recorded from their day; with later ones kept they are not the latest. */
function holdsAsked(values: DetailsValues, opened: PayrollDetails, now: PayrollDetails): boolean {
  if (!changesDated(values, opened)) return false;
  const { gosi_registered = opened.gosi_registered ?? null, gosi_case = opened.gosi_case ?? null, gosi_applies_from: from = null } = insuranceChange(values, opened);
  const timeline = timelineOf(now);
  // Nothing recorded from a day on is no entry when nothing else is.
  if (gosi_registered === null && gosi_case === null && from === null) return timeline.every(({ applies_from }) => applies_from !== null);
  const at = timeline.findIndex((one) => (one.applies_from ?? null) === from && (one.gosi_registered ?? null) === gosi_registered && (one.gosi_case ?? null) === gosi_case);
  return at >= 0 && (values.gosi_later_facts !== 'DROP' || at === timeline.length - 1);
}

/**
 * What the form asks for, fact by fact. The fact the whole part hangs on (the destination, the registration) is always in it:
 * everything else was typed for that one. `typed` = a new number, which its mask alone does not tell from the one before.
 */
function askedFor(values: DetailsValues, opened: PayrollDetails, now: PayrollDetails, part: DetailsPart): { asked: Facts; typed: readonly string[] } {
  const was = factsOf(opened);
  const asked: Facts = {};
  const typed: string[] = [];
  const ask = (field: string, value: string | null) => {
    if (value !== was[field]) asked[field] = value;
  };
  const number = (field: SealedField | 'gosi_number', cleared: boolean) => {
    const text = compact(values[field]);
    if (!text) return ask(field, cleared ? null : was[field]!);
    asked[field] = maskOf(text);
    typed.push(field);
  };
  if (part === 'destination') {
    const own = DESTINATION_FIELDS[values.salary_destination];
    asked.salary_destination = values.salary_destination;
    for (const field of SEALED_FIELDS) {
      if (own.includes(field)) number(field, values.clear_number);
      else ask(field, null);
    }
    const abroad = own.includes('foreign_bank_bic');
    ask('foreign_bank_bic', (abroad && compact(values.foreign_bank_bic)) || null);
    ask('foreign_bank_name', (abroad && values.foreign_bank_name.trim()) || null);
  } else {
    // As it stands after a save: with what was asked for when that is recorded, or as it was when nothing of it is asked for.
    asked.gosi_dated = holdsAsked(values, opened, now) ? datedText(timelineOf(now)) : was.gosi_dated!;
    ask('gosi_prior_periods', values.gosi_prior_periods);
    ask('gosi_registered_wage', wageTyped(values));
    if (values.gosi_registered === 'YES') {
      number('gosi_number', values.clear_gosi_number);
      ask('gosi_registered_on', toLatinDigits(values.gosi_registered_on.trim()) || null);
    }
  }
  return { asked, typed };
}

/** Somebody else changed a fact that this form changes too, to something else than it asks for (q1075-1 to q1075-3). */
export function isOvertaken(values: DetailsValues, opened: PayrollDetails, now: PayrollDetails, part: DetailsPart): boolean {
  const was = factsOf(opened);
  const is = factsOf(now);
  return Object.entries(askedFor(values, opened, now, part).asked).some(([field, value]) => is[field] !== was[field] && is[field] !== value);
}

/** After a lost answer: everything that was asked for is on file. A number that looks like the one before proves nothing by itself. */
export function isOnFile(values: DetailsValues, opened: PayrollDetails, now: PayrollDetails, part: DetailsPart): boolean {
  const was = factsOf(opened);
  const is = factsOf(now);
  const { asked, typed } = askedFor(values, opened, now, part);
  if (part === 'insurance' && changesDated(values, opened) && !holdsAsked(values, opened, now)) return false;
  const reason = part === 'insurance' && needsReason(values, opened) ? values.gosi_change_reason.trim() : null;
  if (reason !== null && now.gosi_change_reason !== reason) return false;
  const proven = reason !== null && opened.gosi_change_reason !== reason;
  return Object.entries(asked).every(([field, value]) => is[field] === value && (proven || !typed.includes(field) || value !== was[field]));
}

/**
 * A save replaces the whole record: what was typed here, over what is on file now. What another person changed meanwhile,
 * also in the other part, stays; the registered wage is taken whole from one of the two, never mixed.
 */
export function overFresh(values: DetailsValues, opened: PayrollDetails, now: PayrollDetails): DetailsValues {
  const before = detailsValues(opened);
  const ownWage = wageTyped(values) !== factsOf(opened).gosi_registered_wage;
  const typed = Object.entries(values).filter(([field, value]) => (WAGE_FIELDS.some((one) => one === field) ? ownWage : value !== before[field as keyof DetailsValues]));
  return { ...detailsValues(now), ...Object.fromEntries(typed) };
}

/** The fields each form shows; a refusal of another one is said above the form, not at a field nobody sees. */
export const FIELDS_OF: Record<DetailsPart, readonly DetailsField[]> = {
  destination: ['salary_destination', 'payroll_card_number', 'foreign_account', 'foreign_bank_bic', 'foreign_bank_name'],
  insurance: [
    'gosi_prior_periods',
    'gosi_registered_basic',
    'gosi_registered_housing',
    'gosi_registered_commission',
    'gosi_registered_wage',
    'gosi_registered_wage_on',
    'gosi_registered',
    'gosi_number',
    'gosi_registered_on',
    'gosi_case',
    'gosi_applies_from',
    'gosi_change_reason',
  ],
};

const SERVER_CODES: Record<string, string> = {
  CASH_NOT_EXEMPT: 'people:payrollDetails.error.CASH_NOT_EXEMPT',
  NOT_FOR_DESTINATION: 'people:payrollDetails.error.NOT_FOR_DESTINATION',
  SAUDI_IBAN: 'people:payrollDetails.error.SAUDI_IBAN',
  BOTH_OR_NONE: 'people:payrollDetails.error.BOTH_OR_NONE',
  WITHOUT_BASIC: 'people:payrollDetails.error.WITHOUT_BASIC',
  TOTAL_MISMATCH: 'people:payrollDetails.error.TOTAL_MISMATCH',
  OUT_OF_RANGE: 'people:contractForm.error.money',
  NEGATIVE: 'people:contractForm.error.money',
  TOO_LONG: 'people:payrollDetails.error.bankName',
  WITHOUT_REGISTRATION: 'people:payrollDetails.error.WITHOUT_REGISTRATION',
  IN_FUTURE: 'people:payrollDetails.error.IN_FUTURE',
  NOT_SAUDI: 'people:payrollDetails.error.NOT_SAUDI',
  NOT_MONTH_START: 'people:payrollDetails.error.fromMonth',
  REQUIRED: 'people:payrollDetails.error.fromMonth',
  TOO_MANY: 'people:payrollDetails.error.fromTooMany',
};

/** The words for a format refusal of each field (the server says only INVALID_FORMAT). */
const FORMAT_KEYS: Partial<Record<DetailsField, string>> = {
  payroll_card_number: 'people:payrollDetails.error.card',
  foreign_account: 'people:payrollDetails.error.foreignAccount',
  foreign_bank_bic: 'people:payrollDetails.error.bic',
  gosi_registered_wage_on: 'people:form.error.date',
  gosi_registered_on: 'people:form.error.date',
  gosi_number: 'people:payrollDetails.error.gosiNumber',
};

/** Server `details` (400 / 409) → field → i18n key. Unknown fields are left to the summary message. */
export function detailsServerErrors(details: ReadonlyArray<{ field: string; code: string }>, part: DetailsPart): DetailsErrors {
  const errors: DetailsErrors = {};
  for (const { field, code } of details) {
    if (!FIELDS_OF[part].some((one) => one === field)) continue;
    // The whole wage is worked out from the parts: its refusals belong to the basic, which the form shows.
    const name = (field === 'gosi_registered_wage' ? 'gosi_registered_basic' : field) as DetailsField;
    const reason = name === 'gosi_change_reason' ? `people:payrollDetails.error.${code === 'TOO_LONG' ? 'reasonLong' : 'reason'}` : undefined;
    const key = reason ?? (code === 'BOTH_OR_NONE' && PARTS.some((part) => part === name) ? 'people:payrollDetails.error.partsPair' : undefined);
    errors[name] = key ?? SERVER_CODES[code] ?? FORMAT_KEYS[name] ?? 'people:form.error.invalid';
  }
  return errors;
}

/** The first days of the facts the server found after the day of the new ones, and wants to be told what becomes of; null = it asked nothing. */
export function laterFacts(details: ReadonlyArray<{ field: string; code: string }>): string[] | null {
  if (!details.some(({ field, code }) => field === 'gosi_later_facts' && code === 'LATER_FACTS')) return null;
  return details.flatMap(({ field }) => (field.startsWith('gosi_timeline:') ? [field.slice('gosi_timeline:'.length)] : []));
}

/** What the account of the chosen destination still lacks, as the payroll reads it (`MISSING_ACCOUNT` / `NO_IBAN`). */
export function accountGap(details: PayrollDetails): 'noIban' | 'missingAccount' | 'cash' | null {
  if (details.salary_destination === 'CASH') return 'cash';
  if (details.account_complete) return null;
  return details.salary_destination === 'BANK_ACCOUNT_KSA' ? 'noIban' : 'missingAccount';
}

/** His insurance is counted on something nobody recorded: that he is registered, or which law a Saudi is under. */
export const isAssumed = (details: PayrollDetails, saudi: boolean): boolean => {
  const { gosi_registered: registered } = heldToday(details);
  return registered !== false && (registered === null || (saudi && details.gosi_prior_periods === null));
};
