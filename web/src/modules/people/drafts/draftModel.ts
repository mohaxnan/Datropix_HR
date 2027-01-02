import { isCivilDate } from '@datropix/date-utils';
import { toLatinDigits } from '@/lib/digits';
import {
  CONTRACT_FIELDS,
  type ContractField,
  type ContractValues,
  contractServerErrors,
  emptyContractValues,
  halalasToRiyals,
  parseRiyals,
  validateContract,
} from '../contractForm';
import { FORM_FIELDS, type FormValues, emptyValues, serverFieldErrors, toInput, validate } from '../employeeForm';
import type { PersonField } from '../EmployeeSections';
import type { ContractType } from '../peopleTypes';
import type { EmployeeDraftData } from './draftsApi';

/**
 * A person entered in steps (T-0210). The form holds one flat record of texts; `contract.*` are the
 * fields of the first contract, which count only while `with_contract` is `yes`.
 */
export const DRAFT_STEPS = ['person', 'job', 'identity', 'contract', 'check'] as const;
export type DraftStep = (typeof DRAFT_STEPS)[number];

export type DraftField = PersonField | 'with_contract';
export type DraftValues = Record<DraftField, string>;
/** Field → i18n key of the problem. */
export type DraftErrors = Partial<Record<DraftField, string>>;

const contractField = (field: ContractField) => `contract.${field}` as const;
const CONTRACT_KEYS = CONTRACT_FIELDS.map(contractField);

const STEP_FIELDS: Record<Exclude<DraftStep, 'check'>, readonly DraftField[]> = {
  person: [
    'first_name_ar',
    'second_name_ar',
    'third_name_ar',
    'family_name_ar',
    'first_name_en',
    'second_name_en',
    'third_name_en',
    'family_name_en',
    'gender',
    'birth_date',
    'nationality',
    'mobile',
  ],
  job: ['employee_code', 'hire_date', 'legal_entity_id', 'org_unit_id', 'position_id', 'manager_id', 'business_unit_id', 'grade_id'],
  identity: ['id_type', 'id_number', 'passport_number', 'iban'],
  contract: ['with_contract', ...CONTRACT_KEYS],
};

/** Every field in the order of the steps. */
export const DRAFT_FIELDS: readonly DraftField[] = Object.values(STEP_FIELDS).flat();

export function stepOf(field: DraftField): DraftStep {
  return DRAFT_STEPS.find((step) => step !== 'check' && STEP_FIELDS[step].includes(field)) ?? 'check';
}

/** The step a draft was left at; one this version does not know opens at the beginning. */
export function knownStep(step: string | null | undefined): DraftStep {
  return DRAFT_STEPS.find((one) => one === step) ?? 'person';
}

export function problemsOf(step: DraftStep, errors: DraftErrors): DraftField[] {
  return DRAFT_FIELDS.filter((field) => errors[field] && (step === 'check' || stepOf(field) === step));
}

function withContractValues(values: DraftValues, contract: ContractValues): DraftValues {
  return { ...values, ...Object.fromEntries(CONTRACT_FIELDS.map((field) => [contractField(field), contract[field]])) };
}

export function contractOf(values: DraftValues): ContractValues {
  return Object.fromEntries(CONTRACT_FIELDS.map((field) => [field, values[contractField(field)]])) as ContractValues;
}

/** What was typed in the form in one go, as the beginning of the steps. */
export function fromForm(values: FormValues): DraftValues {
  const none = Object.fromEntries(CONTRACT_KEYS.map((field) => [field, ''])) as Record<(typeof CONTRACT_KEYS)[number], string>;
  return { ...values, ...none, with_contract: '' };
}

export const emptyDraft = () => fromForm(emptyValues());

/** Numbers a read shows only in part (`*` for the rest). The server knows them again in the same draft only. */
const MASKED_FIELDS = ['id_number', 'passport_number', 'iban'] as const satisfies readonly DraftField[];

/** What can be saved as a new person, and the numbers that have to be typed again for it. */
export function asNewPerson(values: DraftValues, stored: EmployeeDraftData | null): { values: DraftValues; stored: EmployeeDraftData | null; again: DraftField[] } {
  const again = MASKED_FIELDS.filter((field) => values[field].includes('*'));
  return {
    values: { ...values, ...Object.fromEntries(again.map((field) => [field, ''])) },
    stored: stored && { ...stored, national_id: null, iqama_number: null },
    again,
  };
}

/** Switching the contract on proposes its usual values once; switching it off keeps what was typed until saving. */
export function switchContract(values: DraftValues, on: boolean): DraftValues {
  const next = { ...values, with_contract: on ? 'yes' : '' };
  const untouched = CONTRACT_KEYS.every((field) => values[field] === '');
  return on && untouched ? withContractValues(next, emptyContractValues(values.hire_date)) : next;
}

const orNull = <T extends string>(value: T) => (value.trim() === '' ? null : value);

/**
 * What the server keeps. Call it only when `unsavable` found nothing. `stored`: the draft as it was read; the save
 * replaces it, so a Hijri birth date and a second number the form does not show go back from there.
 */
export function toDraftData(values: DraftValues, step: DraftStep, stored: EmployeeDraftData | null = null): EmployeeDraftData {
  const input = toInput(values, stored);
  const iqama = values.id_type === 'IQAMA';
  return {
    step,
    employee_code: orNull(input.employee_code),
    first_name_ar: orNull(input.first_name_ar),
    second_name_ar: input.second_name_ar,
    third_name_ar: input.third_name_ar,
    family_name_ar: orNull(input.family_name_ar),
    first_name_en: orNull(input.first_name_en),
    second_name_en: input.second_name_en,
    third_name_en: input.third_name_en,
    family_name_en: orNull(input.family_name_en),
    gender: orNull(input.gender),
    birth_date: input.birth_date,
    nationality: orNull(input.nationality),
    mobile: input.mobile,
    national_id: input.national_id,
    // An empty text keeps the choice "iqama" while its number is missing; the server reads it as missing.
    iqama_number: iqama ? (input.iqama_number ?? '') : input.iqama_number,
    passport_number: input.passport_number,
    iban: input.iban,
    hire_date: orNull(input.hire_date),
    legal_entity_id: orNull(input.legal_entity_id),
    org_unit_id: input.org_unit_id,
    position_id: input.position_id,
    manager_id: input.manager_id,
    business_unit_id: input.business_unit_id,
    grade_id: input.grade_id,
    contract: values.with_contract ? toDraftContract(contractOf(values)) : null,
  };
}

function toDraftContract(values: ContractValues): EmployeeDraftData['contract'] {
  const hours = toLatinDigits(values.weekly_hours.trim());
  return {
    contract_type: (values.contract_type || null) as ContractType | null,
    start_date: orNull(values.start_date),
    end_date: values.contract_type === 'FIXED' ? orNull(values.end_date) : null,
    probation_end_date: orNull(values.probation_end_date),
    weekly_hours: hours ? Number(hours) : null,
    basic_salary: parseRiyals(values.basic_salary),
    housing_allowance: parseRiyals(values.housing_allowance),
    other_allowances: parseRiyals(values.other_allowances),
  };
}

export function valuesFromDraft(data: EmployeeDraftData): DraftValues {
  const iqama = typeof data.iqama_number === 'string' && !data.national_id;
  const plain = Object.fromEntries(
    FORM_FIELDS.map((field) => [field, field in data ? ((data as Record<string, unknown>)[field] ?? '') : '']),
  ) as FormValues;
  const values = fromForm({
    ...plain,
    birth_date: data.birth_date?.gregorian ?? '',
    id_type: iqama ? 'IQAMA' : 'NATIONAL_ID',
    id_number: (iqama ? data.iqama_number : data.national_id) ?? '',
  });
  const contract = data.contract;
  if (!contract) return values;
  const money = (halalas: number | null | undefined) => (typeof halalas === 'number' ? halalasToRiyals(halalas) : '');
  return withContractValues(
    { ...values, with_contract: 'yes' },
    {
      contract_type: contract.contract_type ?? '',
      start_date: contract.start_date ?? '',
      end_date: contract.end_date ?? '',
      probation_end_date: contract.probation_end_date ?? '',
      weekly_hours: contract.weekly_hours == null ? '' : String(contract.weekly_hours),
      basic_salary: money(contract.basic_salary),
      housing_allowance: money(contract.housing_allowance),
      other_allowances: money(contract.other_allowances),
    },
  );
}

const DATE_FIELDS = ['birth_date', 'hire_date', 'contract.start_date', 'contract.end_date', 'contract.probation_end_date'] as const;
const MONEY_FIELDS = ['contract.basic_salary', 'contract.housing_allowance', 'contract.other_allowances'] as const;

/** The few values that cannot even be kept (a date, an amount or a number that is none): they stop the saving. */
export function unsavable(values: DraftValues): DraftErrors {
  const errors: DraftErrors = {};
  const counts = (field: DraftField) => !field.startsWith('contract.') || values.with_contract === 'yes';
  for (const field of DATE_FIELDS) {
    if (counts(field) && values[field].trim() && !isCivilDate(values[field].trim())) errors[field] = 'people:form.error.date';
  }
  if (!values.with_contract) return errors;
  for (const field of MONEY_FIELDS) {
    if (values[field].trim() && parseRiyals(values[field]) === null) errors[field] = 'people:contractForm.error.money';
  }
  const hours = toLatinDigits(values['contract.weekly_hours'].trim());
  if (hours && !/^[0-9]{1,4}$/.test(hours)) errors['contract.weekly_hours'] = 'people:contractForm.error.hours';
  return errors;
}

/** Everything that is missing or wrong before the person can become an employee, checked like the server does. */
export function draftProblems(values: DraftValues, limits: { today: string }): DraftErrors {
  const errors: DraftErrors = validate(values, limits);
  if (!values.with_contract) return errors;
  const contract = contractOf(values);
  if (!contract.contract_type) errors['contract.contract_type'] = 'people:form.error.required';
  for (const [field, problem] of Object.entries(validateContract(contract))) errors[contractField(field as ContractField)] = problem;
  return errors;
}

/** The server's refusal, field by field; those of the contract begin with `contract.`. */
export function draftServerErrors(details: ReadonlyArray<{ field: string; code: string }>): DraftErrors {
  const errors: DraftErrors = serverFieldErrors(details);
  const ofContract = details
    // Housing that is switched off is refused as on a contract that is there already.
    .filter(({ field }) => field.startsWith('contract.') || field === 'housing_allowance')
    .map(({ field, code }) => ({ field: field.replace(/^contract\./, ''), code }));
  for (const [field, problem] of Object.entries(contractServerErrors(ofContract))) errors[contractField(field as ContractField)] = problem;
  return errors;
}

/** Whether something was typed since it was last saved (where the form stands does not count). */
export function isDirty(values: DraftValues, saved: DraftValues): boolean {
  if (Object.keys(unsavable(values)).length > 0) return true;
  return JSON.stringify(toDraftData(values, 'person')) !== JSON.stringify(toDraftData(saved, 'person'));
}

// --- two people on the same draft -----------------------------------------------------------------

/** Fields that only make sense together: the kind of identity and its number, the contract and its fields. */
function companions(field: DraftField): readonly DraftField[] {
  if (field === 'id_number') return ['id_number', 'id_type'];
  if (field === 'with_contract') return ['with_contract', ...CONTRACT_KEYS];
  return [field];
}

export interface Merged {
  values: DraftValues;
  /** Fields both changed, differently: what was typed here stays until somebody takes the saved value. */
  both: DraftField[];
}

/**
 * Brings what a colleague saved (`theirs`) together with what is typed here (`typed`). `base` = what both
 * started from. Nothing typed here is ever lost.
 */
export function bringTogether(base: DraftValues, typed: DraftValues, theirs: DraftValues): Merged {
  const mine = valuesFromDraft(toDraftData(typed, 'person'));
  const values = { ...typed };
  const both: DraftField[] = [];
  const unit = (fields: readonly DraftField[]) => {
    const differs = (a: DraftValues, b: DraftValues) => fields.some((field) => a[field] !== b[field]);
    if (!differs(theirs, base) || !differs(theirs, mine)) return;
    if (differs(mine, base)) both.push(fields[0]!);
    else for (const field of fields) values[field] = theirs[field];
  };
  // A contract that one side took away or began is one thing; inside the same contract each field is its own.
  const wholeContract = mine.with_contract !== theirs.with_contract;
  for (const field of DRAFT_FIELDS) {
    if (field === 'id_type') continue;
    if (field === 'with_contract' || field.startsWith('contract.')) {
      if (!wholeContract) unit([field]);
      else if (field === 'with_contract') unit(companions(field));
    } else unit(companions(field));
  }
  return { values, both };
}

export function takeSaved(values: DraftValues, theirs: DraftValues, field: DraftField): DraftValues {
  const next = { ...values };
  for (const one of companions(field)) next[one] = theirs[one];
  return next;
}

// --- the 30 days ----------------------------------------------------------------------------------

const HOUR_MS = 3_600_000;
/** From here on the list warns. */
export const ENDS_SOON_DAYS = 7;

/** Days until the draft is deleted; 0 = within the next 24 hours. */
export function daysLeft(expiresAt: string, now: number = Date.now()): number {
  const hours = (Date.parse(expiresAt) - now) / HOUR_MS;
  return hours < 24 ? 0 : Math.ceil(hours / 24);
}
