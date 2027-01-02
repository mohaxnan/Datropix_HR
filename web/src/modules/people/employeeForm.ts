import { isCivilDate } from '@datropix/date-utils';
import { toLatinDigits } from '@/lib/digits';
import type { Employee, EmployeeInput, Gender, IdType } from './peopleTypes';

export const FORM_FIELDS = [
  'employee_code',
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
  'id_type',
  'id_number',
  'passport_number',
  'iban',
  'hire_date',
  'legal_entity_id',
  'org_unit_id',
  'position_id',
  'manager_id',
  // The company's own catalogues (T-0249 S1): set at creation, moved later by a dated change.
  'business_unit_id',
  'grade_id',
] as const;

export type FormField = (typeof FORM_FIELDS)[number];
export type FormValues = Record<FormField, string>;
export type FormErrors = Partial<Record<FormField, string>>;

const REQUIRED: readonly FormField[] = [
  'employee_code',
  'first_name_ar',
  'family_name_ar',
  'first_name_en',
  'family_name_en',
  'gender',
  'nationality',
  'id_type',
  'id_number',
  'hire_date',
  'legal_entity_id',
];

const NAME_FIELDS: readonly FormField[] = [
  'first_name_ar',
  'second_name_ar',
  'third_name_ar',
  'family_name_ar',
  'first_name_en',
  'second_name_en',
  'third_name_en',
  'family_name_en',
];

export const NAME_MAX = 100;

/** Saudi national ID: 10 digits starting with 1. */
export const NATIONAL_ID_PATTERN = /^1[0-9]{9}$/;
/** Iqama (resident ID): 10 digits starting with 2. */
export const IQAMA_PATTERN = /^2[0-9]{9}$/;
/** Saudi IBAN: `SA` + 22 digits (contract). */
export const SAUDI_IBAN_PATTERN = /^SA[0-9]{22}$/;
/** Contract: 8–15 digits, optional leading `+`. */
export const MOBILE_PATTERN = /^\+?[0-9]{8,15}$/;
/** Contract: letters, digits, `_`, `-` (1–30). */
const CODE_PATTERN = /^[0-9A-Za-z_-]{1,30}$/;
/** ISO 3166-1 alpha-3, e.g. SAU. */
const COUNTRY_PATTERN = /^[A-Z]{3}$/;
const PASSPORT_PATTERN = /^[0-9A-Z]{5,20}$/;

/** Removes spaces, converts Arabic-Indic digits, upper-cases: `sa03 8000 …` → `SA038000…`. */
export function normalizeIban(value: string): string {
  return toLatinDigits(value).replace(/\s+/g, '').toUpperCase();
}

/** ISO 13616 mod-97 check (catches a mistyped digit before the server does). */
export function ibanChecksumOk(iban: string): boolean {
  const rearranged = iban.slice(4) + iban.slice(0, 4);
  let remainder = 0;
  for (const char of rearranged) {
    const value = /[A-Z]/.test(char) ? String(char.charCodeAt(0) - 55) : char;
    for (const digit of value) remainder = (remainder * 10 + Number(digit)) % 97;
  }
  return remainder === 1;
}

/**
 * The masked number the server sends on every read (T-0116 s818-1 IBAN, q818-1 national ID, iqama, passport and
 * document numbers): `*` for all but the last 4 characters. Sent back unchanged, it keeps the stored number.
 */
export const MASKED_NUMBER_PATTERN = /^\*+[0-9A-Z-]{0,4}$/;

export function isMaskedNumber(raw: string): boolean {
  return MASKED_NUMBER_PATTERN.test(toLatinDigits(raw).replace(/\s+/g, '').toUpperCase());
}

/** Error key (under `people:form.error.`) for an ID number of the chosen type, or null when valid. */
export function idNumberError(idType: string, raw: string): string | null {
  if (isMaskedNumber(raw)) return null;
  const value = toLatinDigits(raw.trim());
  if (!/^[0-9]{10}$/.test(value)) return 'id_length';
  if (idType === 'NATIONAL_ID' && !NATIONAL_ID_PATTERN.test(value)) return 'national_id_prefix';
  if (idType === 'IQAMA' && !IQAMA_PATTERN.test(value)) return 'iqama_prefix';
  return null;
}

/** The masked IBAN the server sends on every read (T-0116 s818-1): `*` for all but the last 4 characters. */
export const MASKED_IBAN_PATTERN = /^\*+[0-9A-Z]{0,4}$/;

export function ibanError(raw: string): string | null {
  const value = normalizeIban(raw);
  // Sent back unchanged, the mask keeps the stored IBAN on the server.
  if (MASKED_IBAN_PATTERN.test(value)) return null;
  if (!SAUDI_IBAN_PATTERN.test(value)) return 'iban_format';
  if (!ibanChecksumOk(value)) return 'iban_checksum';
  return null;
}

export function emptyValues(): FormValues {
  const values = Object.fromEntries(FORM_FIELDS.map((field) => [field, ''])) as FormValues;
  values.nationality = 'SAU';
  values.id_type = 'NATIONAL_ID';
  return values;
}

export function valuesFromEmployee(employee: Employee): FormValues {
  const iqama = !employee.national_id && !!employee.iqama_number;
  return {
    employee_code: employee.employee_code,
    first_name_ar: employee.first_name_ar,
    second_name_ar: employee.second_name_ar ?? '',
    third_name_ar: employee.third_name_ar ?? '',
    family_name_ar: employee.family_name_ar,
    first_name_en: employee.first_name_en,
    second_name_en: employee.second_name_en ?? '',
    third_name_en: employee.third_name_en ?? '',
    family_name_en: employee.family_name_en,
    gender: employee.gender,
    birth_date: employee.birth_date?.gregorian ?? '',
    nationality: employee.nationality,
    mobile: employee.mobile ?? '',
    id_type: iqama ? 'IQAMA' : 'NATIONAL_ID',
    id_number: (iqama ? employee.iqama_number : employee.national_id) ?? '',
    passport_number: employee.passport_number ?? '',
    iban: employee.iban ?? '',
    hire_date: employee.hire_date,
    legal_entity_id: employee.legal_entity_id,
    org_unit_id: employee.org_unit_id ?? '',
    position_id: employee.position_id ?? '',
    manager_id: employee.manager_id ?? '',
    business_unit_id: employee.business_unit_id ?? '',
    grade_id: employee.grade_id ?? '',
  };
}

const orNull = (value: string) => (value.trim() === '' ? null : value.trim());

/** What a save must know of the stored person (or of his draft). */
export type StoredPerson = Partial<Pick<Employee, 'birth_date' | 'national_id' | 'iqama_number'>>;

/**
 * The request body. `original`: on edit, an unchanged birth date keeps its stored value (so a Hijri
 * date written on the document stays Hijri); a changed one is sent as a Gregorian date. A person with
 * both numbers shows the national ID alone: the save replaces the record, so his iqama number goes along.
 */
export function toInput(values: FormValues, original?: StoredPerson | null): EmployeeInput {
  const idNumber = toLatinDigits(values.id_number.trim());
  const idType = values.id_type as IdType;
  const birth = values.birth_date.trim();
  const birth_date = !birth
    ? null
    : original?.birth_date && original.birth_date.gregorian === birth
      ? original.birth_date
      : { gregorian: birth, hijri: null, calendar_source: 'GREGORIAN' as const };
  const hiddenIqama = original?.national_id && original.iqama_number ? original.iqama_number : null;
  return {
    employee_code: toLatinDigits(values.employee_code.trim()),
    first_name_ar: values.first_name_ar.trim(),
    second_name_ar: orNull(values.second_name_ar),
    third_name_ar: orNull(values.third_name_ar),
    family_name_ar: values.family_name_ar.trim(),
    first_name_en: values.first_name_en.trim(),
    second_name_en: orNull(values.second_name_en),
    third_name_en: orNull(values.third_name_en),
    family_name_en: values.family_name_en.trim(),
    gender: values.gender as Gender,
    birth_date,
    nationality: values.nationality.trim().toUpperCase(),
    mobile: orNull(toLatinDigits(values.mobile).replace(/\s+/g, '')),
    national_id: idType === 'NATIONAL_ID' && idNumber ? idNumber : null,
    iqama_number: idType === 'IQAMA' && idNumber ? idNumber : idType === 'NATIONAL_ID' ? hiddenIqama : null,
    passport_number: orNull(toLatinDigits(values.passport_number).toUpperCase()),
    iban: values.iban.trim() === '' ? null : normalizeIban(values.iban),
    hire_date: values.hire_date.trim(),
    legal_entity_id: values.legal_entity_id,
    org_unit_id: orNull(values.org_unit_id),
    position_id: orNull(values.position_id),
    manager_id: orNull(values.manager_id),
    business_unit_id: orNull(values.business_unit_id),
    grade_id: orNull(values.grade_id),
  };
}

/** Field → i18n key of the problem, checked like the server does. `today` (YYYY-MM-DD) bounds the birth date. */
export function validate(values: FormValues, { today }: { today: string }): FormErrors {
  const errors: FormErrors = {};
  for (const field of REQUIRED) {
    if (values[field].trim() === '') errors[field] = 'people:form.error.required';
  }
  for (const field of NAME_FIELDS) {
    if (values[field].trim().length > NAME_MAX) errors[field] = 'people:form.error.too_long';
  }
  const code = toLatinDigits(values.employee_code.trim());
  if (code && !CODE_PATTERN.test(code)) errors.employee_code = 'people:form.error.code';

  const nationality = values.nationality.trim().toUpperCase();
  if (nationality && !COUNTRY_PATTERN.test(nationality)) errors.nationality = 'people:form.error.country';

  if (values.id_number.trim() !== '') {
    const problem = idNumberError(values.id_type, values.id_number);
    if (problem) errors.id_number = `people:form.error.${problem}`;
  }
  const passport = toLatinDigits(values.passport_number.trim()).toUpperCase();
  if (passport && !isMaskedNumber(passport) && !PASSPORT_PATTERN.test(passport)) errors.passport_number = 'people:form.error.passport';
  if (values.iban.trim() !== '') {
    const problem = ibanError(values.iban);
    if (problem) errors.iban = `people:form.error.${problem}`;
  }

  const mobile = toLatinDigits(values.mobile).replace(/\s+/g, '');
  if (mobile && !MOBILE_PATTERN.test(mobile)) errors.mobile = 'people:form.error.mobile';

  const hire = values.hire_date.trim();
  if (hire && !isCivilDate(hire)) errors.hire_date = 'people:form.error.date';
  const birth = values.birth_date.trim();
  if (birth) {
    if (!isCivilDate(birth)) errors.birth_date = 'people:form.error.date';
    else if (birth >= today) errors.birth_date = 'people:form.error.birth_future';
    else if (!errors.hire_date && hire && birth >= hire) errors.birth_date = 'people:form.error.birth_after_hire';
  }
  return errors;
}

/** Server field path → form field (the ID number is one field in the form, two in the contract). */
const SERVER_FIELD: Record<string, FormField> = {
  national_id: 'id_number',
  iqama_number: 'id_number',
  birth_date: 'birth_date',
  'birth_date.gregorian': 'birth_date',
};

/** Server `details` (400 / 409) → field errors. Unknown fields are left to the summary message. */
export function serverFieldErrors(details: ReadonlyArray<{ field: string; code: string }>): FormErrors {
  const errors: FormErrors = {};
  const known: ReadonlySet<string> = new Set(FORM_FIELDS);
  for (const { field, code } of details) {
    const target = SERVER_FIELD[field] ?? (known.has(field) ? (field as FormField) : null);
    if (!target) continue;
    errors[target] =
      code === 'DUPLICATE' || code === 'TAKEN'
        ? 'people:form.error.duplicate'
        : code === 'EMPTY' || code === 'REQUIRED'
          ? 'people:form.error.required'
          : code === 'AFTER_HIRE_DATE'
            ? 'people:form.error.birth_after_hire'
            : code === 'INACTIVE' && (target === 'business_unit_id' || target === 'grade_id')
              ? 'people:form.error.catalogueInactive'
              : 'people:form.error.invalid';
  }
  return errors;
}
