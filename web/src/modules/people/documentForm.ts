import { civilDateToHijri, formatHijriParts, hijriToCivilDate, isCivilDate, isExistingHijriDate } from '@datropix/date-utils';
import { toLatinDigits } from '@/lib/digits';
import { idNumberError, isMaskedNumber } from './employeeForm';
import type { DocumentType, IdentityDocument, IdentityDocumentInput } from './peopleTypes';

/** Identity-document form (T-0117 `IdentityDocumentInput`). Dates are typed in the calendar printed on the document. */

export const DOCUMENT_TYPES: readonly DocumentType[] = [
  'NATIONAL_ID',
  'IQAMA',
  'PASSPORT',
  'BORDER_NUMBER',
  'WORK_PERMIT',
  'DRIVING_LICENSE',
  'HEALTH_CERTIFICATE',
  'OTHER',
];

export type Calendar = 'GREGORIAN' | 'HIJRI';
type RecordedDate = NonNullable<IdentityDocument['expiry_date']>;

export interface DocumentValues {
  document_type: DocumentType;
  number: string;
  /** Calendar of both dates as written on the document. */
  calendar: Calendar;
  issue_date: string;
  expiry_date: string;
  issue_place: string;
}
export type DocumentField = 'document_type' | 'number' | 'issue_date' | 'expiry_date' | 'issue_place';
export type DocumentErrors = Partial<Record<DocumentField, string>>;

/** Contract: 1–30 letters, digits or `-` (stored upper case). */
export const DOCUMENT_NUMBER = /^[0-9A-Z-]{1,30}$/;
export const ISSUE_PLACE_MAX = 100;

export function normalizeDocumentNumber(raw: string): string {
  return toLatinDigits(raw).replace(/\s+/g, '').toUpperCase();
}

export function emptyDocumentValues(): DocumentValues {
  return { document_type: 'PASSPORT', number: '', calendar: 'GREGORIAN', issue_date: '', expiry_date: '', issue_place: '' };
}

/** A stored document → form values. A Hijri-written document is edited in Hijri. */
export function documentValues(doc: IdentityDocument): DocumentValues {
  const hijri = doc.expiry_date?.calendar_source === 'HIJRI' || doc.issue_date?.calendar_source === 'HIJRI';
  const asTyped = (date: RecordedDate | null) =>
    !date ? '' : !hijri ? date.gregorian : (date.hijri ?? formatHijriParts(civilDateToHijri(date.gregorian)));
  return {
    document_type: doc.document_type,
    number: doc.number,
    calendar: hijri ? 'HIJRI' : 'GREGORIAN',
    issue_date: asTyped(doc.issue_date),
    expiry_date: asTyped(doc.expiry_date),
    issue_place: doc.issue_place ?? '',
  };
}

/** A typed date in the chosen calendar → the contract's recorded date (the Hijri value is kept as written). */
export function toRecordedDate(raw: string, calendar: Calendar): RecordedDate | null {
  const value = toLatinDigits(raw.trim());
  if (!value) return null;
  if (calendar === 'HIJRI') return { gregorian: hijriToCivilDate(value), hijri: value, calendar_source: 'HIJRI' };
  return { gregorian: value, hijri: null, calendar_source: 'GREGORIAN' };
}

/** Switches the typed dates to the other calendar (a date that is not valid yet is left as typed). */
export function switchCalendar(values: DocumentValues, to: Calendar): DocumentValues {
  if (values.calendar === to) return values;
  const convert = (raw: string) => {
    const value = toLatinDigits(raw.trim());
    if (to === 'HIJRI') {
      if (!isCivilDate(value)) return raw;
      try {
        return formatHijriParts(civilDateToHijri(value));
      } catch {
        return raw;
      }
    }
    return isExistingHijriDate(value) ? hijriToCivilDate(value) : raw;
  };
  return { ...values, calendar: to, issue_date: convert(values.issue_date), expiry_date: convert(values.expiry_date) };
}

/** Error key of a typed date in the chosen calendar, or null (an empty date is fine). */
export function dateError(raw: string, calendar: Calendar): string | null {
  const value = toLatinDigits(raw.trim());
  if (!value) return null;
  if (calendar === 'HIJRI') return isExistingHijriDate(value) ? null : 'people:docForm.error.hijri';
  return isCivilDate(value) ? null : 'people:form.error.date';
}

export function validateDocument(values: DocumentValues): DocumentErrors {
  const errors: DocumentErrors = {};
  const number = normalizeDocumentNumber(values.number);
  if (!number) errors.number = 'people:form.error.required';
  else if (values.document_type === 'NATIONAL_ID' || values.document_type === 'IQAMA') {
    const problem = idNumberError(values.document_type, number);
    if (problem) errors.number = `people:form.error.${problem}`;
  } else if (!isMaskedNumber(number) && !DOCUMENT_NUMBER.test(number)) errors.number = 'people:docForm.error.number';

  const issueProblem = dateError(values.issue_date, values.calendar);
  if (issueProblem) errors.issue_date = issueProblem;
  const expiryProblem = dateError(values.expiry_date, values.calendar);
  if (expiryProblem) errors.expiry_date = expiryProblem;
  if (!issueProblem && !expiryProblem && values.issue_date.trim() && values.expiry_date.trim()) {
    const issue = toRecordedDate(values.issue_date, values.calendar)!.gregorian;
    const expiry = toRecordedDate(values.expiry_date, values.calendar)!.gregorian;
    if (expiry < issue) errors.expiry_date = 'people:docForm.error.expiryBeforeIssue';
  }
  if (values.issue_place.trim().length > ISSUE_PLACE_MAX) errors.issue_place = 'people:form.error.too_long';
  return errors;
}

/**
 * The request body; call only after `validateDocument` found nothing. `original`: on edit, a date nobody touched goes
 * back as it was stored (its own calendar, and the day on the paper even where our calendar gives another one).
 */
export function toDocumentInput(values: DocumentValues, original: IdentityDocument | null = null): IdentityDocumentInput {
  const before = original ? documentValues(original) : null;
  const date = (field: 'issue_date' | 'expiry_date') =>
    original && before?.calendar === values.calendar && before[field] === values[field] ? original[field] : toRecordedDate(values[field], values.calendar);
  return {
    document_type: values.document_type,
    number: normalizeDocumentNumber(values.number),
    issue_date: date('issue_date'),
    expiry_date: date('expiry_date'),
    issue_place: values.issue_place.trim() || null,
  };
}

/** Server `details` → document field errors (`expiry_date.gregorian` → `expiry_date`). */
export function documentServerErrors(details: ReadonlyArray<{ field: string; code: string }>): DocumentErrors {
  const errors: DocumentErrors = {};
  for (const { field, code } of details) {
    const target = field.split('.')[0] as DocumentField;
    if (!['document_type', 'number', 'issue_date', 'expiry_date', 'issue_place'].includes(target)) continue;
    errors[target] =
      code === 'DUPLICATE'
        ? 'people:docForm.error.duplicate'
        : code === 'BEFORE_ISSUE_DATE'
          ? 'people:docForm.error.expiryBeforeIssue'
          : 'people:form.error.invalid';
  }
  return errors;
}
