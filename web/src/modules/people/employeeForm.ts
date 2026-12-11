import { isCivilDate } from '@datropix/date-utils';
import { toLatinDigits } from '@/lib/digits';
import type { Employee, EmployeeInput, EmployeeStatus, Gender, IdType, MaritalStatus } from './peopleTypes';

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
  'marital_status',
  'mobile',
  'work_email',
  'id_type',
  'id_number',
  'iban',
  'status',
  'hire_date',
  'legal_entity_id',
  'org_unit_id',
  'position_id',
  'manager_id',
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
  'status',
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
/** Saudi IBAN: `SA` + 22 characters (2 check digits, 2-digit bank code, 18-character account). */
export const SAUDI_IBAN_PATTERN = /^SA[0-9]{4}[0-9A-Z]{18}$/;
const MOBILE_PATTERN = /^(05[0-9]{8}|\+9665[0-9]{8})$/;
const EMAIL_PATTERN = /^[^\s@]+@[^\s@]+\.[^\s@]+$/;
const CODE_PATTERN = /^[0-9A-Za-z-]{1,30}$/;
const COUNTRY_PATTERN = /^[A-Z]{2}$/;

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

/** Error key (under `people:form.error.`) for an ID number of the chosen type, or null when valid. */
export function idNumberError(idType: string, raw: string): string | null {
  const value = toLatinDigits(raw.trim());
  if (!/^[0-9]{10}$/.test(value)) return 'id_length';
  if (idType === 'NATIONAL_ID' && !NATIONAL_ID_PATTERN.test(value)) return 'national_id_prefix';
  if (idType === 'IQAMA' && !IQAMA_PATTERN.test(value)) return 'iqama_prefix';
  return null;
}

export function ibanError(raw: string): string | null {
  const value = normalizeIban(raw);
  if (!SAUDI_IBAN_PATTERN.test(value)) return 'iban_format';
  if (!ibanChecksumOk(value)) return 'iban_checksum';
  return null;
}

export function emptyValues(): FormValues {
  const values = Object.fromEntries(FORM_FIELDS.map((field) => [field, ''])) as FormValues;
  values.status = 'ACTIVE';
  values.nationality = 'SA';
  values.id_type = 'NATIONAL_ID';
  return values;
}

/** An existing employee as form values. The ID number and IBAN stay empty: blank = keep the stored one. */
export function valuesFromEmployee(employee: Employee): FormValues {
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
    marital_status: employee.marital_status ?? '',
    mobile: employee.mobile ?? '',
    work_email: employee.work_email ?? '',
    id_type: employee.id_type,
    id_number: '',
    iban: '',
    status: employee.status,
    hire_date: employee.hire_date,
    legal_entity_id: employee.legal_entity.id,
    org_unit_id: employee.org_unit?.id ?? '',
    position_id: employee.position?.id ?? '',
    manager_id: employee.manager?.id ?? '',
  };
}

const orNull = (value: string) => (value.trim() === '' ? null : value.trim());

export function toInput(values: FormValues): EmployeeInput {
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
    birth_date: orNull(values.birth_date),
    nationality: values.nationality.trim().toUpperCase(),
    marital_status: (orNull(values.marital_status) as MaritalStatus | null) ?? null,
    mobile: orNull(toLatinDigits(values.mobile).replace(/\s+/g, '')),
    work_email: orNull(values.work_email),
    id_type: values.id_type as IdType,
    id_number: orNull(toLatinDigits(values.id_number)),
    iban: values.iban.trim() === '' ? null : normalizeIban(values.iban),
    status: values.status as EmployeeStatus,
    hire_date: values.hire_date.trim(),
    legal_entity_id: values.legal_entity_id,
    org_unit_id: orNull(values.org_unit_id),
    position_id: orNull(values.position_id),
    manager_id: orNull(values.manager_id),
  };
}

/**
 * Field → i18n key of the problem. `creating`: the ID number is required on create; on edit a blank
 * ID number / IBAN keeps the stored (encrypted) value. `today` (YYYY-MM-DD) bounds the birth date.
 */
export function validate(values: FormValues, { creating, today }: { creating: boolean; today: string }): FormErrors {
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

  if (values.id_number.trim() === '') {
    if (creating) errors.id_number = 'people:form.error.required';
  } else {
    const problem = idNumberError(values.id_type, values.id_number);
    if (problem) errors.id_number = `people:form.error.${problem}`;
  }
  if (values.iban.trim() !== '') {
    const problem = ibanError(values.iban);
    if (problem) errors.iban = `people:form.error.${problem}`;
  }

  const mobile = toLatinDigits(values.mobile).replace(/\s+/g, '');
  if (mobile && !MOBILE_PATTERN.test(mobile)) errors.mobile = 'people:form.error.mobile';
  if (values.work_email.trim() && !EMAIL_PATTERN.test(values.work_email.trim())) {
    errors.work_email = 'people:form.error.email';
  }

  const hire = values.hire_date.trim();
  if (hire && !isCivilDate(hire)) errors.hire_date = 'people:form.error.date';
  const birth = values.birth_date.trim();
  if (birth) {
    if (!isCivilDate(birth)) errors.birth_date = 'people:form.error.date';
    else if (birth >= today) errors.birth_date = 'people:form.error.birth_future';
  }
  return errors;
}

const KNOWN_FIELDS: ReadonlySet<string> = new Set(FORM_FIELDS);

/** Server `details` (400 / 409) → field errors. Unknown fields are left to the summary message. */
export function serverFieldErrors(details: ReadonlyArray<{ field: string; code: string }>): FormErrors {
  const errors: FormErrors = {};
  for (const { field, code } of details) {
    if (!KNOWN_FIELDS.has(field)) continue;
    errors[field as FormField] =
      code === 'DUPLICATE'
        ? 'people:form.error.duplicate'
        : code === 'EMPTY' || code === 'REQUIRED'
          ? 'people:form.error.required'
          : 'people:form.error.invalid';
  }
  return errors;
}
