import { addDays, daysBetween, isCivilDate } from '@datropix/date-utils';
import type { Errors } from './leaveModel';
import type { Holiday, HolidayEdit, HolidayInput, HolidayScope, HolidayStatus } from './leaveTypes';

/**
 * Holidays as ranges with a scope (T-0254 S4): the form values, the checks the server makes, the full body of a
 * create or an edit (PUT replaces every field), the server's refusals, and the days a holiday covers.
 */

/** The longest range, in days, first and last included (server `MAX_RANGE_DAYS`). */
export const MAX_HOLIDAY_DAYS = 60;
/** The longest description, in characters (server `MAX_DESCRIPTION`). */
export const MAX_HOLIDAY_DESCRIPTION = 500;
/** The most places of one kind (server `MAX_PLACES`). */
export const MAX_HOLIDAY_PLACES = 200;
export const HOLIDAY_CODE = /^[A-Z][A-Z0-9_]{0,40}$/;

export type PlaceList = 'work_location_ids' | 'area_ids' | 'org_unit_ids';
export const PLACE_LISTS: readonly PlaceList[] = ['work_location_ids', 'area_ids', 'org_unit_ids'];

export interface HolidayValues {
  holiday_date: string;
  /** '' = a one-day holiday. */
  end_date: string;
  code: string;
  name_ar: string;
  name_en: string;
  description: string;
  applies_to: HolidayScope;
  work_location_ids: string[];
  area_ids: string[];
  org_unit_ids: string[];
  extends_probation: boolean;
}

export type HolidayField = keyof HolidayValues;

export const EMPTY_HOLIDAY: HolidayValues = {
  holiday_date: '',
  end_date: '',
  code: '',
  name_ar: '',
  name_en: '',
  description: '',
  applies_to: 'COMPANY',
  work_location_ids: [],
  area_ids: [],
  org_unit_ids: [],
  extends_probation: false,
};

/** A holiday as the server sends it; the fields an older server leaves out take their defaults. */
export function holidayValuesOf(holiday: Holiday): HolidayValues {
  const end = holiday.end_date ?? holiday.holiday_date;
  return {
    holiday_date: holiday.holiday_date,
    end_date: end === holiday.holiday_date ? '' : end,
    code: holiday.code,
    name_ar: holiday.name_ar,
    name_en: holiday.name_en,
    description: holiday.description ?? '',
    applies_to: holiday.applies_to ?? 'COMPANY',
    work_location_ids: [...(holiday.work_location_ids ?? [])],
    area_ids: [...(holiday.area_ids ?? [])],
    org_unit_ids: [...(holiday.org_unit_ids ?? [])],
    extends_probation: holiday.extends_probation ?? false,
  };
}

export const holidayEnd = (holiday: Pick<Holiday, 'holiday_date' | 'end_date'>) => holiday.end_date ?? holiday.holiday_date;
export const holidayStatus = (holiday: Pick<Holiday, 'status'>): HolidayStatus => holiday.status ?? 'CONFIRMED';
export const holidayScope = (holiday: Pick<Holiday, 'applies_to'>): HolidayScope => holiday.applies_to ?? 'COMPANY';

/** Days from the first to the last, both included. */
export function holidayLength(holiday: Pick<Holiday, 'holiday_date' | 'end_date'>): number {
  return daysBetween(holiday.holiday_date, holidayEnd(holiday)) + 1;
}

const REQUIRED = 'leave:form.required';
const chars = (text: string) => [...text.trim()].length;

/** The checks the server makes without a database (`Clean::of`), as field → i18n key. */
export function validateHoliday(values: HolidayValues): Errors<HolidayField> {
  const errors: Errors<HolidayField> = {};
  if (!values.holiday_date) errors.holiday_date = REQUIRED;
  else if (!isCivilDate(values.holiday_date)) errors.holiday_date = 'leave:form.dateInvalid';
  if (values.end_date) {
    if (!isCivilDate(values.end_date)) errors.end_date = 'leave:form.dateInvalid';
    else if (isCivilDate(values.holiday_date) && values.end_date < values.holiday_date) errors.end_date = 'leave:holidays.error.BEFORE_START_DATE';
    else if (isCivilDate(values.holiday_date) && daysBetween(values.holiday_date, values.end_date) >= MAX_HOLIDAY_DAYS) {
      errors.end_date = 'leave:holidays.error.SPAN_TOO_LONG';
    }
  }
  if (!values.code.trim()) errors.code = REQUIRED;
  else if (!HOLIDAY_CODE.test(values.code.trim())) errors.code = 'leave:holidays.codeInvalid';
  for (const field of ['name_ar', 'name_en'] as const) {
    const length = chars(values[field]);
    if (length === 0) errors[field] = REQUIRED;
    else if (length > 100) errors[field] = 'leave:holidays.error.NAME_LENGTH';
  }
  if (chars(values.description) > MAX_HOLIDAY_DESCRIPTION) errors.description = 'leave:holidays.error.DESCRIPTION_TOO_LONG';
  if (values.applies_to === 'CHOSEN' && PLACE_LISTS.every((list) => values[list].length === 0)) {
    errors.applies_to = 'leave:holidays.error.NOTHING_CHOSEN';
  }
  for (const list of PLACE_LISTS) if (values[list].length > MAX_HOLIDAY_PLACES) errors[list] = 'leave:holidays.error.TOO_MANY';
  return errors;
}

/**
 * The whole holiday, for a create or a PUT (a field left out of a PUT takes its default, so every field is sent).
 * The place lists are sent only with CHOSEN (COMPANY with places is refused). `confirm` confirms a proposed holiday;
 * otherwise an edit keeps the status it has.
 */
export function toHolidayInput(values: HolidayValues, { confirm = false }: { confirm?: boolean } = {}): HolidayInput {
  const chosen = values.applies_to === 'CHOSEN';
  const description = values.description.trim();
  return {
    holiday_date: values.holiday_date,
    ...(values.end_date && values.end_date !== values.holiday_date ? { end_date: values.end_date } : {}),
    code: values.code.trim(),
    name_ar: values.name_ar.trim(),
    name_en: values.name_en.trim(),
    ...(description ? { description } : {}),
    applies_to: values.applies_to,
    work_location_ids: chosen ? values.work_location_ids : [],
    area_ids: chosen ? values.area_ids : [],
    org_unit_ids: chosen ? values.org_unit_ids : [],
    extends_probation: values.extends_probation,
    ...(confirm ? { status: 'CONFIRMED' as const } : {}),
  };
}

/** Field codes the server answers with that have their own sentence (`leave:holidays.error.<CODE>`). */
const KNOWN: Partial<Record<HolidayField, readonly string[]>> = {
  holiday_date: ['DUPLICATE'],
  end_date: ['BEFORE_START_DATE', 'SPAN_TOO_LONG'],
  description: ['TOO_LONG'],
  applies_to: ['NOTHING_CHOSEN', 'PLACES_WITH_COMPANY'],
  work_location_ids: ['TOO_MANY'],
  area_ids: ['TOO_MANY'],
  org_unit_ids: ['TOO_MANY'],
};

/**
 * The server's refusals as field → i18n key. `work_location_ids[3]` NOT_FOUND (a place deleted meanwhile) is shown
 * under its list; `code` INVALID_FORMAT and the names' INVALID_VALUE under their boxes.
 */
export function holidayServerErrors(details: ReadonlyArray<{ field: string; code: string }>): Errors<HolidayField> {
  const errors: Errors<HolidayField> = {};
  for (const { field, code } of details) {
    const list = PLACE_LISTS.find((name) => field.startsWith(`${name}[`));
    if (list) {
      errors[list] = 'leave:holidays.error.PLACE_NOT_FOUND';
      continue;
    }
    if (field === 'code') errors.code = 'leave:holidays.codeInvalid';
    else if (field === 'name_ar' || field === 'name_en') errors[field] = 'leave:holidays.error.NAME_LENGTH';
    else if (field === 'description') errors.description = 'leave:holidays.error.DESCRIPTION_TOO_LONG';
    else if (field in KNOWN && KNOWN[field as HolidayField]!.includes(code)) errors[field as HolidayField] = `leave:holidays.error.${code}`;
    else if (field === 'holiday_date' || field === 'end_date') errors[field] = 'leave:form.dateInvalid';
  }
  return errors;
}

/** Holidays that apply to everybody on a day (confirmed, whole company) and the others, by day, inside `from..to`. */
export function holidaysByDay(holidays: readonly Holiday[], from: string, to: string) {
  const everyone = new Map<string, Holiday>();
  const some = new Map<string, Holiday[]>();
  for (const holiday of holidays) {
    if (holidayStatus(holiday) !== 'CONFIRMED') continue;
    const first = holiday.holiday_date < from ? from : holiday.holiday_date;
    const last = holidayEnd(holiday) > to ? to : holidayEnd(holiday);
    for (let day = first; day <= last; day = addDays(day, 1)) {
      if (holidayScope(holiday) === 'COMPANY') everyone.set(day, holiday);
      else some.set(day, [...(some.get(day) ?? []), holiday]);
    }
  }
  return { everyone, some };
}

/** A holiday whose range touches `from..to`. */
export const touches = (holiday: Holiday, from: string, to: string) => holiday.holiday_date <= to && holidayEnd(holiday) >= from;

/** The edit did nothing to any leave request. */
export const editTouchedNothing = (edit: HolidayEdit) =>
  edit.recounted.length === 0 && edit.approved.length === 0 && edit.pending_without_days.length === 0;

/** How many are only proposed (seeded dates HR has not confirmed: shown, never applied). */
export function proposedCount(holidays: readonly Holiday[]): number {
  return holidays.filter((holiday) => holidayStatus(holiday) === 'PROPOSED').length;
}
