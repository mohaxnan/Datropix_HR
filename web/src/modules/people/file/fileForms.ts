import { isCivilDate } from '@datropix/date-utils';
import { toLatinDigits } from '@/lib/digits';
import { type Calendar, DOCUMENT_NUMBER, dateError, normalizeDocumentNumber, toRecordedDate } from '../documentForm';
import { MOBILE_PATTERN } from '../employeeForm';
import type {
  DependantInput,
  DependantPurpose,
  DependantRelationship,
  EmergencyContact,
  EmergencyContactInput,
  EmergencyRelationship,
  EmployeeContact,
  HomeCountryAddress,
  NationalAddress,
  QualificationInput,
  QualificationLevel,
} from './fileApi';

/**
 * The short forms of the employee file (T-0200): typed values → checked → request body. The checks
 * repeat the server's (`people` crate) so a mistake is said before saving; errors are i18n keys.
 */
export type Errors<V> = Partial<Record<keyof V & string, string>>;

export const EMERGENCY_RELATIONSHIPS: readonly EmergencyRelationship[] = ['SPOUSE', 'PARENT', 'SIBLING', 'CHILD', 'RELATIVE', 'FRIEND', 'OTHER'];
export const DEPENDANT_RELATIONSHIPS: readonly DependantRelationship[] = ['WIFE', 'HUSBAND', 'SON', 'DAUGHTER', 'FATHER', 'MOTHER', 'OTHER'];
export const DEPENDANT_PURPOSES: readonly DependantPurpose[] = ['MEDICAL_INSURANCE', 'TRAVEL_TICKET', 'RESIDENCE_FEES'];
export const QUALIFICATION_LEVELS: readonly QualificationLevel[] = [
  'SECONDARY',
  'DIPLOMA',
  'BACHELOR',
  'HIGHER_DIPLOMA',
  'MASTER',
  'DOCTORATE',
  'PROFESSIONAL_LICENSE',
  'TRAINING',
  'OTHER',
];

const REQUIRED = 'people:form.error.required';
const TOO_LONG = 'people:form.error.too_long';
const orNull = (value: string) => value.trim() || null;
/** Phones and codes: digits in either script, no spaces, upper case (the server stores them this way). */
const compact = (value: string) => toLatinDigits(value).replace(/\s+/g, '').toUpperCase();

/** One `@`, a dot in the domain, no spaces, at most 254 characters (the server's rule). */
export function isEmail(value: string): boolean {
  return value.length <= 254 && /^[^\s@]+@[^\s@.]+(\.[^\s@.]+)+$/.test(value);
}

// ---- Work contact ----------------------------------------------------------------------------

export interface ContactValues {
  work_email: string;
  work_phone: string;
  work_phone_extension: string;
}
export const contactValues = (contact: EmployeeContact): ContactValues => ({
  work_email: contact.work_email ?? '',
  work_phone: contact.work_phone ?? '',
  work_phone_extension: contact.work_phone_extension ?? '',
});
export function validateContact(values: ContactValues): Errors<ContactValues> {
  const errors: Errors<ContactValues> = {};
  const email = values.work_email.trim();
  if (email && !isEmail(email)) errors.work_email = 'people:file.error.email';
  const phone = compact(values.work_phone);
  const extension = compact(values.work_phone_extension);
  if (phone && !MOBILE_PATTERN.test(phone)) errors.work_phone = 'people:file.error.phone';
  if (extension && !/^[0-9]{1,6}$/.test(extension)) errors.work_phone_extension = 'people:file.error.extension';
  if (extension && !phone) errors.work_phone = 'people:file.error.extensionAlone';
  return errors;
}
export const toContact = (values: ContactValues): EmployeeContact => ({
  work_email: orNull(values.work_email.toLowerCase()),
  work_phone: compact(values.work_phone) || null,
  work_phone_extension: compact(values.work_phone_extension) || null,
});

// ---- Home ------------------------------------------------------------------------------------

export interface PersonalEmailValues {
  personal_email: string;
}
export function validatePersonalEmail(values: PersonalEmailValues): Errors<PersonalEmailValues> {
  const email = values.personal_email.trim();
  return email && !isEmail(email) ? { personal_email: 'people:file.error.email' } : {};
}

export const NATIONAL_ADDRESS_FIELDS = [
  'short_address',
  'building_no',
  'street',
  'district',
  'city',
  'postal_code',
  'additional_no',
] as const;
export type NationalAddressField = (typeof NATIONAL_ADDRESS_FIELDS)[number];
export type NationalAddressValues = Record<NationalAddressField, string>;

export const nationalAddressValues = (address: NationalAddress | null) =>
  Object.fromEntries(NATIONAL_ADDRESS_FIELDS.map((field) => [field, address?.[field] ?? ''])) as NationalAddressValues;

const ADDRESS_FORMAT: Partial<Record<NationalAddressField, { pattern: RegExp; error: string }>> = {
  short_address: { pattern: /^[A-Z]{4}[0-9]{4}$/, error: 'people:file.error.shortAddress' },
  building_no: { pattern: /^[0-9]{4}$/, error: 'people:file.error.fourDigits' },
  additional_no: { pattern: /^[0-9]{4}$/, error: 'people:file.error.fourDigits' },
  postal_code: { pattern: /^[0-9]{5}$/, error: 'people:file.error.fiveDigits' },
};
const ADDRESS_MAX: Partial<Record<NationalAddressField, number>> = { street: 200, district: 100, city: 100 };

export function validateNationalAddress(values: NationalAddressValues): Errors<NationalAddressValues> {
  const errors: Errors<NationalAddressValues> = {};
  for (const field of NATIONAL_ADDRESS_FIELDS) {
    const format = ADDRESS_FORMAT[field];
    if (format) {
      const value = compact(values[field]);
      if (value && !format.pattern.test(value)) errors[field] = format.error;
    } else if (values[field].trim().length > ADDRESS_MAX[field]!) errors[field] = TOO_LONG;
  }
  return errors;
}

/** null when nothing is filled in: the address is then removed. */
export function toNationalAddress(values: NationalAddressValues): NationalAddress | null {
  const address = Object.fromEntries(
    NATIONAL_ADDRESS_FIELDS.map((field) => [field, ADDRESS_FORMAT[field] ? compact(values[field]) || null : orNull(values[field])]),
  ) as NationalAddress;
  return Object.values(address).some(Boolean) ? address : null;
}

export interface HomeCountryValues {
  country: string;
  city: string;
  address: string;
}
export const homeCountryValues = (address: HomeCountryAddress | null): HomeCountryValues => ({
  country: address?.country ?? '',
  city: address?.city ?? '',
  address: address?.address ?? '',
});
const homeCountryEmpty = (values: HomeCountryValues) => !values.country && !values.city.trim() && !values.address.trim();
export function validateHomeCountry(values: HomeCountryValues): Errors<HomeCountryValues> {
  if (homeCountryEmpty(values)) return {};
  const errors: Errors<HomeCountryValues> = {};
  if (!values.country) errors.country = REQUIRED;
  if (!values.address.trim()) errors.address = REQUIRED;
  else if (values.address.trim().length > 500) errors.address = TOO_LONG;
  if (values.city.trim().length > 100) errors.city = TOO_LONG;
  return errors;
}
export const toHomeCountry = (values: HomeCountryValues): HomeCountryAddress | null =>
  homeCountryEmpty(values) ? null : { country: values.country, city: orNull(values.city), address: values.address.trim() };

// ---- Emergency contact -----------------------------------------------------------------------

export interface EmergencyValues {
  name: string;
  relationship: EmergencyRelationship | '';
  phone: string;
  second_phone: string;
  call_order: string;
}
/** `existing` null = a new one, called after those already there. */
export function emergencyValues(existing: EmergencyContactInput | null, others: ReadonlyArray<Pick<EmergencyContact, 'call_order'>>): EmergencyValues {
  const last = Math.max(0, ...others.map((contact) => contact.call_order));
  return {
    name: existing?.name ?? '',
    relationship: existing?.relationship ?? '',
    phone: existing?.phone ?? '',
    second_phone: existing?.second_phone ?? '',
    call_order: String(existing?.call_order ?? Math.min(last + 1, 5)),
  };
}
export function validateEmergency(values: EmergencyValues): Errors<EmergencyValues> {
  const errors: Errors<EmergencyValues> = {};
  if (!values.name.trim()) errors.name = REQUIRED;
  else if (values.name.trim().length > 200) errors.name = TOO_LONG;
  if (!values.relationship) errors.relationship = REQUIRED;
  const phone = compact(values.phone);
  if (!phone) errors.phone = REQUIRED;
  else if (!MOBILE_PATTERN.test(phone)) errors.phone = 'people:file.error.phone';
  const second = compact(values.second_phone);
  if (second && !MOBILE_PATTERN.test(second)) errors.second_phone = 'people:file.error.phone';
  return errors;
}
export const toEmergency = (values: EmergencyValues): EmergencyContactInput => ({
  name: values.name.trim(),
  relationship: values.relationship as EmergencyRelationship,
  phone: compact(values.phone),
  second_phone: compact(values.second_phone) || null,
  call_order: Number(values.call_order),
});

// ---- Family ----------------------------------------------------------------------------------

export interface DependantValues {
  name: string;
  relationship: DependantRelationship | '';
  purposes: readonly DependantPurpose[];
  calendar: Calendar;
  birth_date: string;
  identity_number: string;
}
export const dependantValues = (existing: DependantInput | null): DependantValues => {
  const hijri = existing?.birth_date?.calendar_source === 'HIJRI';
  return {
    name: existing?.name ?? '',
    relationship: existing?.relationship ?? '',
    purposes: existing?.purposes ?? [],
    calendar: hijri ? 'HIJRI' : 'GREGORIAN',
    birth_date: (hijri ? existing?.birth_date?.hijri : existing?.birth_date?.gregorian) ?? '',
    identity_number: existing?.identity_number ?? '',
  };
};
export function validateDependant(values: DependantValues, today: string): Errors<DependantValues> {
  const errors: Errors<DependantValues> = {};
  if (!values.name.trim()) errors.name = REQUIRED;
  else if (values.name.trim().length > 200) errors.name = TOO_LONG;
  if (!values.relationship) errors.relationship = REQUIRED;
  if (values.purposes.length === 0) errors.purposes = 'people:file.error.purpose';
  const problem = dateError(values.birth_date, values.calendar);
  if (problem) errors.birth_date = problem;
  else if ((toRecordedDate(values.birth_date, values.calendar)?.gregorian ?? '') > today) errors.birth_date = 'people:file.error.future';
  const number = normalizeDocumentNumber(values.identity_number);
  if (number && !DOCUMENT_NUMBER.test(number)) errors.identity_number = 'people:docForm.error.number';
  return errors;
}
const sameBirth = (values: DependantValues, original: DependantInput | null) => {
  const before = original ? dependantValues(original) : null;
  return before !== null && before.calendar === values.calendar && before.birth_date === values.birth_date;
};
/** `original`: a birth date nobody touched goes back as it was stored, never recomputed. */
export const toDependant = (values: DependantValues, original: DependantInput | null = null): DependantInput => ({
  name: values.name.trim(),
  relationship: values.relationship as DependantRelationship,
  purposes: DEPENDANT_PURPOSES.filter((purpose) => values.purposes.includes(purpose)),
  birth_date: sameBirth(values, original) ? original!.birth_date : toRecordedDate(values.birth_date, values.calendar),
  identity_number: normalizeDocumentNumber(values.identity_number) || null,
});

// ---- Qualification ---------------------------------------------------------------------------

export interface QualificationValues {
  level: QualificationLevel | '';
  subject: string;
  institution: string;
  country: string;
  obtained_on: string;
  expires_on: string;
}
export const qualificationValues = (existing: QualificationInput | null): QualificationValues => ({
  level: existing?.level ?? '',
  subject: existing?.subject ?? '',
  institution: existing?.institution ?? '',
  country: existing?.country ?? '',
  obtained_on: existing?.obtained_on ?? '',
  expires_on: existing?.expires_on ?? '',
});
/** School and university degrees do not end; a licence or a course certificate can. */
export const canExpire = (level: QualificationLevel | '') => level === 'PROFESSIONAL_LICENSE' || level === 'TRAINING' || level === 'OTHER';

export function validateQualification(values: QualificationValues, today: string): Errors<QualificationValues> {
  const errors: Errors<QualificationValues> = {};
  if (!values.level) errors.level = REQUIRED;
  if (!values.subject.trim()) errors.subject = REQUIRED;
  else if (values.subject.trim().length > 200) errors.subject = TOO_LONG;
  if (values.institution.trim().length > 200) errors.institution = TOO_LONG;
  if (values.obtained_on && !isCivilDate(values.obtained_on)) errors.obtained_on = 'people:form.error.date';
  else if (values.obtained_on > today) errors.obtained_on = 'people:file.error.future';
  if (canExpire(values.level) && values.expires_on) {
    if (!isCivilDate(values.expires_on)) errors.expires_on = 'people:form.error.date';
    else if (values.obtained_on && values.expires_on < values.obtained_on) errors.expires_on = 'people:file.error.beforeObtained';
  }
  return errors;
}
export const toQualification = (values: QualificationValues): QualificationInput => ({
  level: values.level as QualificationLevel,
  subject: values.subject.trim(),
  institution: orNull(values.institution),
  country: values.country || null,
  obtained_on: values.obtained_on || null,
  expires_on: canExpire(values.level) ? values.expires_on || null : null,
});

// ---- Server refusals ---------------------------------------------------------------------------

const SERVER_CODE: Record<string, string> = {
  REQUIRED,
  IN_FUTURE: 'people:file.error.future',
  BEFORE_OBTAINED_ON: 'people:file.error.beforeObtained',
};

/** Server `details` → field errors; `national_address.city` belongs to the field `city`. */
export function serverErrors<V extends object>(details: ReadonlyArray<{ field: string; code: string }>, values: V): Errors<V> {
  const errors: Errors<V> = {};
  for (const { field, code } of details) {
    const target = field.split('.').find((part) => part in values) as (keyof V & string) | undefined;
    if (!target) continue;
    if (code === 'DUPLICATE') errors[target] = target === 'work_email' ? 'people:file.error.emailTaken' : 'people:workLocation.codeTaken';
    else errors[target] = SERVER_CODE[code] ?? 'people:form.error.invalid';
  }
  return errors;
}
