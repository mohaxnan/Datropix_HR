import type { Schemas } from '@datropix/api-client';
import { toLatinDigits } from '@/lib/digits';

export type LegalEntity = Schemas['LegalEntity'];
export type LegalEntityInput = Schemas['LegalEntityInput'];
export type LegalEntityStatus = Schemas['LegalEntityStatus'];

/** Optional identifier/address fields of `LegalEntityInput` (contract T-0092), in form order. */
export const OPTIONAL_FIELDS = [
  'unified_number',
  'cr_number',
  'cr_confirmed_on',
  'mhrsd_office_code',
  'mhrsd_sequence',
  'gosi_registration_no',
  'muqeem_establishment_no',
  'payroll_bank_sarie_id',
  'bank_establishment_id',
  'address_building_no',
  'address_street',
  'address_district',
  'address_city',
  'address_postal_code',
  'address_additional_no',
  'address_short',
] as const;

export type OptionalField = (typeof OPTIONAL_FIELDS)[number];
export type FormField = 'name_ar' | 'name_en' | 'status' | 'usual_daily_hours' | OptionalField;

/** The usual working day of the establishment (Art. 98: at most 8 hours); part time is judged against it (T-0244 S8). */
export const DEFAULT_DAILY_HOURS = 8;
export type FormValues = Record<FormField, string>;

/** Field groups shown as sections of the drawer. */
export const SECTIONS: ReadonlyArray<{ key: string; fields: readonly OptionalField[] }> = [
  {
    key: 'government',
    fields: [
      'unified_number',
      'cr_number',
      'cr_confirmed_on',
      'mhrsd_office_code',
      'mhrsd_sequence',
      'gosi_registration_no',
      'muqeem_establishment_no',
    ],
  },
  { key: 'bank', fields: ['payroll_bank_sarie_id', 'bank_establishment_id'] },
  {
    key: 'address',
    fields: [
      'address_building_no',
      'address_street',
      'address_district',
      'address_city',
      'address_postal_code',
      'address_additional_no',
      'address_short',
    ],
  },
];

/** Codes, numbers and dates are Latin-script values: always shown left-to-right. */
export const LTR_FIELDS: ReadonlySet<FormField> = new Set<FormField>([
  'unified_number',
  'cr_number',
  'cr_confirmed_on',
  'mhrsd_office_code',
  'mhrsd_sequence',
  'gosi_registration_no',
  'muqeem_establishment_no',
  'payroll_bank_sarie_id',
  'bank_establishment_id',
  'usual_daily_hours',
  'address_building_no',
  'address_postal_code',
  'address_additional_no',
  'address_short',
]);

/** Contract patterns; each maps to the i18n key (under `entities.error.`) of its message. */
const PATTERNS: Partial<Record<OptionalField, { pattern: RegExp; message: string }>> = {
  unified_number: { pattern: /^7[0-9]{9}$/, message: 'unified_number' },
  cr_number: { pattern: /^[0-9]{1,20}$/, message: 'digits' },
  mhrsd_office_code: { pattern: /^[0-9]{1,10}$/, message: 'digits' },
  mhrsd_sequence: { pattern: /^[0-9]{1,20}$/, message: 'digits' },
  gosi_registration_no: { pattern: /^[0-9A-Za-z-]{1,30}$/, message: 'code' },
  muqeem_establishment_no: { pattern: /^[0-9A-Za-z-]{1,30}$/, message: 'code' },
  payroll_bank_sarie_id: { pattern: /^[0-9A-Z]{1,12}$/, message: 'sarie' },
  bank_establishment_id: { pattern: /^[0-9A-Za-z]{1,24}$/, message: 'bank_establishment_id' },
  address_building_no: { pattern: /^[0-9]{4}$/, message: 'building' },
  address_postal_code: { pattern: /^[0-9]{5}$/, message: 'postal' },
  address_additional_no: { pattern: /^[0-9]{4}$/, message: 'building' },
  address_short: { pattern: /^[A-Z]{4}[0-9]{4}$/, message: 'short' },
};

/** Longest allowed text per field (the `tooLong` message states it). */
export const MAX_LENGTH: Partial<Record<FormField, number>> = {
  name_ar: 200,
  name_en: 200,
  address_street: 200,
  address_district: 200,
  address_city: 100,
};

const CIVIL_DATE = /^\d{4}-\d{2}-\d{2}$/;

export function emptyValues(): FormValues {
  const values = { name_ar: '', name_en: '', status: 'ACTIVE', usual_daily_hours: String(DEFAULT_DAILY_HOURS) } as FormValues;
  for (const field of OPTIONAL_FIELDS) values[field] = '';
  return values;
}

export function valuesFromEntity(entity: LegalEntity): FormValues {
  const values = {
    name_ar: entity.name_ar,
    name_en: entity.name_en,
    status: entity.status,
    usual_daily_hours: String(entity.usual_daily_hours ?? DEFAULT_DAILY_HOURS),
  } as FormValues;
  for (const field of OPTIONAL_FIELDS) values[field] = entity[field] ?? '';
  return values;
}

/** A field's value as sent: trimmed; code/number fields get Arabic-Indic digits converted to 0–9. */
export function normalized(field: FormField, value: string): string {
  const trimmed = value.trim();
  return LTR_FIELDS.has(field) ? toLatinDigits(trimmed) : trimmed;
}

/** The request body: trimmed text, and an empty optional field becomes `null` (the contract rejects ""). */
export function toInput(values: FormValues): LegalEntityInput {
  const input: LegalEntityInput = {
    name_ar: values.name_ar.trim(),
    name_en: values.name_en.trim(),
    status: values.status as LegalEntityStatus,
    usual_daily_hours: Number(normalized('usual_daily_hours', values.usual_daily_hours)),
  };
  for (const field of OPTIONAL_FIELDS) {
    const value = normalized(field, values[field]);
    input[field] = value === '' ? null : value;
  }
  return input;
}

/**
 * Field → i18n key of the problem, checked like the server does (contract patterns and lengths).
 * The server stays the authority; its `details` are merged in by `serverFieldErrors`.
 */
export function validate(values: FormValues): Partial<Record<FormField, string>> {
  const errors: Partial<Record<FormField, string>> = {};
  for (const field of ['name_ar', 'name_en'] as const) {
    const value = values[field].trim();
    if (value.length === 0) errors[field] = 'admin:common.required';
    else if (value.length > (MAX_LENGTH[field] ?? Infinity)) errors[field] = 'admin:common.tooLong';
  }
  for (const field of OPTIONAL_FIELDS) {
    const value = normalized(field, values[field]);
    if (value === '') continue;
    const rule = PATTERNS[field];
    if (rule && !rule.pattern.test(value)) errors[field] = `admin:entities.error.${rule.message}`;
    const max = MAX_LENGTH[field];
    if (max && value.length > max) errors[field] = 'admin:common.tooLong';
    if (field === 'cr_confirmed_on' && !CIVIL_DATE.test(value)) errors[field] = 'admin:common.invalidFormat';
  }
  const hours = normalized('usual_daily_hours', values.usual_daily_hours);
  if (!/^[1-8]$/.test(hours)) errors.usual_daily_hours = 'admin:entities.error.daily_hours';
  const hasOffice = values.mhrsd_office_code.trim() !== '';
  const hasSequence = values.mhrsd_sequence.trim() !== '';
  if (hasOffice !== hasSequence && !errors.mhrsd_sequence && !errors.mhrsd_office_code) {
    errors[hasOffice ? 'mhrsd_sequence' : 'mhrsd_office_code'] = 'admin:entities.error.both_or_none';
  }
  return errors;
}

const FORM_FIELDS: ReadonlySet<string> = new Set<string>(['name_ar', 'name_en', 'status', 'usual_daily_hours', ...OPTIONAL_FIELDS]);

/** Server `details` (400 / 409) → field → i18n key. Unknown fields are left to the summary message. */
export function serverFieldErrors(
  details: ReadonlyArray<{ field: string; code: string }>,
): Partial<Record<FormField, string>> {
  const errors: Partial<Record<FormField, string>> = {};
  for (const { field, code } of details) {
    if (!FORM_FIELDS.has(field)) continue;
    errors[field as FormField] =
      code === 'DUPLICATE'
        ? 'admin:entities.error.duplicate'
        : code === 'BOTH_OR_NONE'
          ? 'admin:entities.error.both_or_none'
          : code === 'EMPTY'
            ? 'admin:common.required'
            : field === 'usual_daily_hours'
              ? 'admin:entities.error.daily_hours'
              : 'admin:common.invalidFormat';
  }
  return errors;
}

/** The payroll IBAN as the server reads it: spaces out, Arabic-Indic digits to 0–9, upper case. */
export const compactIban = (value: string) => toLatinDigits(value).replace(/\s+/g, '').toUpperCase();

/**
 * A Saudi IBAN (`SA` + 22 digits) with valid ISO 13616 check digits, as `PUT …/payroll-iban` checks it
 * (400 `payroll_iban` INVALID_FORMAT). Empty is valid: it means "keep the one on file".
 */
export function payrollIbanError(value: string): string | null {
  const iban = compactIban(value);
  if (iban === '') return null;
  if (!/^SA[0-9]{22}$/.test(iban)) return 'admin:entities.error.payroll_iban';
  // The right shape but the check digits fail: most likely one digit typed wrong (u840-12).
  const moved = iban.slice(4) + iban.slice(0, 4);
  const digits = moved.replace(/[A-Z]/g, (letter) => String(letter.charCodeAt(0) - 55));
  let remainder = 0;
  for (const digit of digits) remainder = (remainder * 10 + Number(digit)) % 97;
  return remainder === 1 ? null : 'admin:entities.error.payroll_iban_check';
}
