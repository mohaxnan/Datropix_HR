import { addDays, isCivilDate } from '@datropix/date-utils';
import { toLatinDigits } from '@/lib/digits';
import type { Errors } from '../file/fileForms';
import type { EmploymentChangeInput, EmploymentField, EmploymentPlacement, WorkLocation, WorkLocationHeadInput, WorkLocationInput } from './jobApi';

/** What a dated change may move, in the order of the form. */
export const JOB_FIELDS = [
  { field: 'ORG_UNIT', key: 'org_unit_id' },
  { field: 'POSITION', key: 'position_id' },
  { field: 'MANAGER', key: 'manager_id' },
  { field: 'WORK_LOCATION', key: 'work_location_id' },
  // The company's own catalogues (T-0249 S1).
  { field: 'BUSINESS_UNIT', key: 'business_unit_id' },
  { field: 'GRADE', key: 'grade_id' },
] as const satisfies ReadonlyArray<{ field: EmploymentField; key: keyof EmploymentPlacement }>;
export type JobKey = (typeof JOB_FIELDS)[number]['key'];

/** His present value of one field; an older server leaves the catalogue fields out (= none). */
export const placed = (current: EmploymentPlacement, key: JobKey): string | null => current[key] ?? null;

/** The server takes a change at most this many days ahead. */
export const MAX_DAYS_AHEAD = 366;
export const REASON_MIN = 3;
export const REASON_MAX = 500;

export type JobChangeValues = Record<JobKey, string> & { effective_date: string; reason: string };

export const jobChangeValues = (current: EmploymentPlacement, today: string): JobChangeValues => ({
  org_unit_id: current.org_unit_id ?? '',
  position_id: current.position_id ?? '',
  manager_id: current.manager_id ?? '',
  work_location_id: current.work_location_id ?? '',
  business_unit_id: current.business_unit_id ?? '',
  grade_id: current.grade_id ?? '',
  effective_date: today,
  reason: '',
});

/** Only what differs from his present place is sent. */
export function changedFields(values: JobChangeValues, current: EmploymentPlacement): EmploymentChangeInput['changes'] {
  return JOB_FIELDS.filter(({ key }) => (values[key] || null) !== placed(current, key)).map(({ field, key }) => ({ field, value: values[key] || null }));
}

export const toJobChange = (values: JobChangeValues, current: EmploymentPlacement): EmploymentChangeInput => ({
  changes: changedFields(values, current),
  effective_date: values.effective_date,
  reason: values.reason.trim(),
});

export function validateJobChange(
  values: JobChangeValues,
  { current, today, hireDate }: { current: EmploymentPlacement; today: string; hireDate: string },
): Errors<JobChangeValues> {
  const errors: Errors<JobChangeValues> = {};
  // Nothing was chosen: said on the first field, so the focus has somewhere to go.
  if (changedFields(values, current).length === 0) errors.org_unit_id = 'people:job.error.nothing';
  const date = values.effective_date;
  if (!isCivilDate(date)) errors.effective_date = 'people:form.error.date';
  else if (date < hireDate) errors.effective_date = 'people:job.error.BEFORE_HIRE_DATE';
  else if (date > addDays(today, MAX_DAYS_AHEAD)) errors.effective_date = 'people:job.error.TOO_FAR_AHEAD';
  const reason = values.reason.trim().length;
  if (reason === 0) errors.reason = 'people:form.error.required';
  else if (reason < REASON_MIN) errors.reason = 'people:job.error.shortReason';
  else if (reason > REASON_MAX) errors.reason = 'people:form.error.too_long';
  return errors;
}

/** Refusals about one field or the date; `people:job.error.<code>` says each in words. */
const FIELD_CODES = new Set([
  'LATER_CHANGE',
  'ALREADY_WAITING',
  'NO_CHANGE',
  'BEFORE_HIRE_DATE',
  'TOO_FAR_AHEAD',
  'MANAGER_INACTIVE',
  'MANAGER_CYCLE',
  'WORK_LOCATION_ARCHIVED',
  'VALUE_INACTIVE',
]);
/** Refusals about the person or the state of the change, not about a field. */
const WHOLE_CODES = new Set(['OWN_RECORD', 'INACTIVE', 'NOT_SCHEDULED']);

type Details = ReadonlyArray<{ field: string; code: string }>;

/** `changes[1].value` names the second change that was SENT → the field of the form. */
export function jobServerErrors(details: Details, values: JobChangeValues, current: EmploymentPlacement): Errors<JobChangeValues> {
  const sent = changedFields(values, current);
  const errors: Errors<JobChangeValues> = {};
  for (const { field, code } of details) {
    const index = /^changes\[(\d+)\]/.exec(field)?.[1];
    const key = index === undefined ? field : JOB_FIELDS.find((entry) => entry.field === sent[Number(index)]?.field)?.key;
    if (key && key in values) {
      errors[key as keyof JobChangeValues] = FIELD_CODES.has(code) ? `people:job.error.${code}` : 'people:form.error.invalid';
    }
  }
  return errors;
}

/** i18n key of a refusal that belongs to no field, or null. */
export function wholeRefusal(details: Details): string | null {
  const code = details.find((detail) => WHOLE_CODES.has(detail.code))?.code;
  return code ? `people:job.error.${code}` : null;
}

/** The first day of the month after `today`. */
export function firstOfNextMonth(today: string): string {
  const [year, month] = today.split('-').map(Number) as [number, number];
  return month === 12 ? `${year + 1}-01-01` : `${year}-${String(month + 1).padStart(2, '0')}-01`;
}

// ---- Work locations ----------------------------------------------------------------------------

export interface WorkLocationValues {
  name_ar: string;
  name_en: string;
  city: string;
  code: string;
  /** T-0249 S2: '' = no area. */
  area_id: string;
  /** T-0249 S2: an IANA id; '' = the company's time. */
  time_zone: string;
}
export const workLocationValues = (location: WorkLocation | null): WorkLocationValues => ({
  name_ar: location?.name_ar ?? '',
  name_en: location?.name_en ?? '',
  city: location?.city ?? '',
  code: location?.code ?? '',
  area_id: location?.area?.id ?? '',
  time_zone: location?.time_zone ?? '',
});
export function validateWorkLocation(values: WorkLocationValues): Errors<WorkLocationValues> {
  const errors: Errors<WorkLocationValues> = {};
  for (const field of ['name_ar', 'name_en'] as const) {
    if (!values[field].trim()) errors[field] = 'people:form.error.required';
    else if (values[field].trim().length > 200) errors[field] = 'people:form.error.too_long';
  }
  if (values.city.trim().length > 100) errors.city = 'people:form.error.too_long';
  const code = toLatinDigits(values.code.trim());
  if (code && !/^[0-9A-Za-z_-]{1,30}$/.test(code)) errors.code = 'people:form.error.code';
  return errors;
}
export const toWorkLocation = (values: WorkLocationValues, status: WorkLocation['status']): WorkLocationInput => ({
  name_ar: values.name_ar.trim(),
  name_en: values.name_en.trim(),
  city: values.city.trim() || null,
  code: toLatinDigits(values.code.trim()) || null,
  status,
  // The whole place is sent (full replace): the server checks the area only when it changes.
  area_id: values.area_id || null,
  time_zone: values.time_zone || null,
});

/** The manager part of a place (T-0236, step «branch manager»). Empty `employee_id` = no manager. */
export interface LocationHeadValues {
  employee_id: string;
  since: string;
}
export const locationHeadValues = (location: WorkLocation): LocationHeadValues => ({
  employee_id: location.head?.employee.id ?? '',
  since: location.head?.since ?? '',
});
/** A newly chosen manager starts today; choosing the recorded one again brings his own date back. */
export function chooseLocationHead(location: WorkLocation, employeeId: string, today: string): LocationHeadValues {
  const recorded = locationHeadValues(location);
  if (!employeeId) return { employee_id: '', since: '' };
  return employeeId === recorded.employee_id ? recorded : { employee_id: employeeId, since: today };
}
export function locationHeadChanged(location: WorkLocation, values: LocationHeadValues): boolean {
  const recorded = locationHeadValues(location);
  return values.employee_id !== recorded.employee_id || values.since !== recorded.since;
}
/** The body of `PUT …/head`: always the version the person saw (409 STALE_VERSION when it moved on). */
export const toLocationHeadInput = (values: LocationHeadValues, location: WorkLocation): WorkLocationHeadInput =>
  values.employee_id
    ? { employee_id: values.employee_id, since: values.since, expected_version: location.version ?? 0 }
    : { employee_id: null, expected_version: location.version ?? 0 };
/** 409 `expected_version` STALE_VERSION: someone changed the place after it was read. */
export const isStaleVersion = (details: ReadonlyArray<{ field: string; code: string }>): boolean =>
  details.some((detail) => detail.field === 'expected_version' && detail.code === 'STALE_VERSION');
