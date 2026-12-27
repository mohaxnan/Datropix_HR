import { addDays, isCivilDate } from '@datropix/date-utils';
import { toLatinDigits } from '@/lib/digits';
import type { Contract, ContractInput, ContractType, EmploymentKind } from './peopleTypes';

/** Contract form (T-0117 `ContractInput`). Money is typed in riyals and sent as integer halalas. */

export const CONTRACT_FIELDS = [
  'contract_type',
  'start_date',
  'end_date',
  'probation_end_date',
  'weekly_hours',
  'basic_salary',
  'housing_allowance',
  'other_allowances',
] as const;

export type ContractField = (typeof CONTRACT_FIELDS)[number];
export type ContractValues = Record<ContractField, string>;
export type ContractErrors = Partial<Record<ContractField, string>>;

/** Contract: probation ends at most 180 days after the start. */
export const MAX_PROBATION_DAYS = 180;
export const DEFAULT_WEEKLY_HOURS = '48';
const MONEY_FIELDS = ['basic_salary', 'housing_allowance', 'other_allowances'] as const;

/** Riyals with up to 2 decimals → halalas (integer, no floating point): `8,000.5` → 800050. Null when not a amount. */
export function parseRiyals(raw: string): number | null {
  const value = toLatinDigits(raw)
    .replace(/[\s,٬]/g, '')
    .replace(/٫/g, '.');
  const match = /^([0-9]{1,10})(?:\.([0-9]{1,2}))?$/.exec(value);
  if (!match) return null;
  const whole = Number(match[1]);
  const fraction = Number((match[2] ?? '').padEnd(2, '0'));
  return whole * 100 + fraction;
}

/** Halalas → the riyal text the form shows (`800050` → `8000.50`, `800000` → `8000`). */
export function halalasToRiyals(halalas: number): string {
  const whole = Math.trunc(halalas / 100);
  const fraction = halalas % 100;
  return fraction === 0 ? String(whole) : `${whole}.${String(fraction).padStart(2, '0')}`;
}

export function emptyContractValues(startDate = ''): ContractValues {
  return {
    contract_type: 'INDEFINITE',
    start_date: startDate,
    end_date: '',
    probation_end_date: startDate && isCivilDate(startDate) ? addDays(startDate, 89) : '',
    weekly_hours: DEFAULT_WEEKLY_HOURS,
    basic_salary: '',
    housing_allowance: '0',
    other_allowances: '0',
  };
}

export function contractValues(contract: Contract): ContractValues {
  return {
    contract_type: contract.contract_type,
    start_date: contract.start_date,
    end_date: contract.end_date ?? '',
    probation_end_date: contract.probation_end_date ?? '',
    weekly_hours: String(contract.weekly_hours),
    basic_salary: halalasToRiyals(contract.basic_salary),
    housing_allowance: halalasToRiyals(contract.housing_allowance),
    other_allowances: halalasToRiyals(contract.other_allowances),
  };
}

/** Field → i18n key of the problem (checked like the server does). */
export function validateContract(values: ContractValues): ContractErrors {
  const errors: ContractErrors = {};
  const required = 'people:form.error.required';
  const start = values.start_date.trim();
  if (!start) errors.start_date = required;
  else if (!isCivilDate(start)) errors.start_date = 'people:form.error.date';

  const end = values.end_date.trim();
  if (values.contract_type === 'FIXED') {
    if (!end) errors.end_date = required;
    else if (!isCivilDate(end)) errors.end_date = 'people:form.error.date';
    else if (start && isCivilDate(start) && end < start) errors.end_date = 'people:contractForm.error.beforeStart';
  }

  const probation = values.probation_end_date.trim();
  if (probation) {
    if (!isCivilDate(probation)) errors.probation_end_date = 'people:form.error.date';
    else if (start && isCivilDate(start)) {
      if (probation < start) errors.probation_end_date = 'people:contractForm.error.beforeStart';
      else if (probation > addDays(start, MAX_PROBATION_DAYS)) errors.probation_end_date = 'people:contractForm.error.probationTooLong';
    }
  }

  const hours = toLatinDigits(values.weekly_hours.trim());
  if (!hours) errors.weekly_hours = required;
  else if (!/^[0-9]{1,2}$/.test(hours) || Number(hours) < 1 || Number(hours) > 72) {
    errors.weekly_hours = 'people:contractForm.error.hours';
  }

  for (const field of MONEY_FIELDS) {
    const raw = values[field].trim();
    if (!raw) errors[field] = required;
    else if (parseRiyals(raw) === null) errors[field] = 'people:contractForm.error.money';
  }
  return errors;
}

/** The request body; call only after `validateContract` found nothing. */
export function toContractInput(values: ContractValues): ContractInput {
  const fixed = values.contract_type === 'FIXED';
  return {
    contract_type: values.contract_type as ContractType,
    start_date: values.start_date.trim(),
    end_date: fixed ? values.end_date.trim() : null,
    probation_end_date: values.probation_end_date.trim() || null,
    weekly_hours: Number(toLatinDigits(values.weekly_hours.trim())),
    basic_salary: parseRiyals(values.basic_salary) ?? 0,
    housing_allowance: parseRiyals(values.housing_allowance) ?? 0,
    other_allowances: parseRiyals(values.other_allowances) ?? 0,
  };
}

/** Total of the three amounts in halalas, or null while one of them is not a valid amount. */
export function contractTotal(values: ContractValues): number | null {
  let total = 0;
  for (const field of MONEY_FIELDS) {
    const amount = parseRiyals(values[field]);
    if (amount === null) return null;
    total += amount;
  }
  return total;
}

/** Server `details` → contract field errors. */
export function contractServerErrors(details: ReadonlyArray<{ field: string; code: string }>): ContractErrors {
  const errors: ContractErrors = {};
  const known: ReadonlySet<string> = new Set(CONTRACT_FIELDS);
  for (const { field, code } of details) {
    if (!known.has(field)) continue;
    errors[field as ContractField] =
      code === 'REQUIRED'
        ? 'people:form.error.required'
        : code === 'BEFORE_START_DATE'
          ? 'people:contractForm.error.beforeStart'
          : code === 'TOO_LONG'
            ? 'people:contractForm.error.probationTooLong'
            : code === 'NON_SAUDI_FIXED_ONLY'
              ? 'people:contractForm.error.nonSaudiFixed'
              : code === 'PART_TIME_FIXED_ONLY'
                ? 'people:contractForm.error.partTimeFixed'
                : 'people:form.error.invalid';
  }
  return errors;
}

// --- the kind of employment (T-0244 S8, knowledge/payroll-exports-and-part-time.md §7) -----------------

export const EMPLOYMENT_KINDS: readonly EmploymentKind[] = ['FULL_TIME', 'PART_TIME'];

/**
 * Full or part time, the work days of a week and whether the end-of-service award applies. Kept apart from
 * `ContractValues`, which the new-hire draft shares (its contract has none of these yet).
 */
export interface KindValues {
  employment_kind: EmploymentKind;
  work_days_per_week: string;
  eos_applies: boolean;
  /** HR changed the end-of-service choice himself: a change of kind no longer resets it. */
  eosChosen: boolean;
}
export type KindField = 'employment_kind' | 'work_days_per_week';
export type KindErrors = Partial<Record<KindField | 'contract_type' | 'eos_applies', string>>;

/** The server's default on create: the award applies to full time, not to part time, unless HR says otherwise. */
export const eosDefault = (kind: EmploymentKind) => kind === 'FULL_TIME';

/**
 * Full time: the award is the worker's right under the Labor Law (Arts. 84 and 8) and a contract term can't remove it,
 * so the choice is fixed to "applies" (orch decision on u822-21; the server refuses false with EOS_REQUIRED_FULL_TIME).
 */
export const eosFixed = (kind: EmploymentKind) => kind === 'FULL_TIME';

export function emptyKindValues(): KindValues {
  return { employment_kind: 'FULL_TIME', work_days_per_week: '', eos_applies: true, eosChosen: false };
}

export function kindValues(contract: Contract): KindValues {
  const kind = contract.employment_kind ?? 'FULL_TIME';
  return {
    employment_kind: kind,
    work_days_per_week: contract.work_days_per_week == null ? '' : String(contract.work_days_per_week),
    eos_applies: eosFixed(kind) || (contract.eos_applies ?? eosDefault(kind)),
    eosChosen: false,
  };
}

/** A new kind; the end-of-service choice follows it until HR sets it himself (as the server does on a kind change). */
export function withKind(values: KindValues, kind: EmploymentKind): KindValues {
  if (eosFixed(kind)) return { ...values, employment_kind: kind, eos_applies: true };
  return { ...values, employment_kind: kind, eos_applies: values.eosChosen ? values.eos_applies : eosDefault(kind) };
}

/** Checked like the server: work days 1–7; part time only on a fixed-term contract (400 `contract_type` PART_TIME_FIXED_ONLY). */
export function validateKind(values: KindValues, contractType: string): KindErrors {
  const errors: KindErrors = {};
  const days = toLatinDigits(values.work_days_per_week.trim());
  if (days && (!/^[0-9]$/.test(days) || Number(days) < 1 || Number(days) > 7)) errors.work_days_per_week = 'people:contractForm.error.workDays';
  if (values.employment_kind === 'PART_TIME' && contractType !== 'FIXED') errors.contract_type = 'people:contractForm.error.partTimeFixed';
  return errors;
}

/** The kind fields of the request body; call only after `validateKind` found nothing. */
export function toKindInput(values: KindValues): Pick<ContractInput, 'employment_kind' | 'work_days_per_week' | 'eos_applies'> {
  const days = toLatinDigits(values.work_days_per_week.trim());
  return {
    employment_kind: values.employment_kind,
    work_days_per_week: days ? Number(days) : null,
    eos_applies: eosFixed(values.employment_kind) || values.eos_applies,
  };
}

/** Server `details` on the kind fields → field → i18n key. */
export function kindServerErrors(details: ReadonlyArray<{ field: string; code: string }>): KindErrors {
  const errors: KindErrors = {};
  for (const { field, code } of details) {
    if (field === 'work_days_per_week') errors.work_days_per_week = 'people:contractForm.error.workDays';
    else if (field === 'employment_kind') errors.employment_kind = 'people:form.error.invalid';
    else if (field === 'contract_type' && code === 'PART_TIME_FIXED_ONLY') errors.contract_type = 'people:contractForm.error.partTimeFixed';
    else if (code === 'EOS_REQUIRED_FULL_TIME') errors.eos_applies = 'people:contractForm.error.eosFullTime';
  }
  return errors;
}
