import { PREFERRED_TIME_ZONES } from '@/modules/settings/settingsModel';
import { type Errors, serverErrors } from '../file/fileForms';
import type { WorkLocationValues } from '../job/jobForm';
import { isNationalityCode } from '../nationalities';
import type { Area, AreaInput } from './cataloguesApi';
import { type NameValues, catalogueServerErrors, names, validateNames } from './cataloguesModel';

// The company's areas above its work locations (T-0249 S2): the area form, and the area and time zone
// of a work location.

/** The country of a new area: the company is Saudi, so most areas are in Saudi Arabia. */
export const HOME_COUNTRY = 'SAU';

/** Shown first in the country picker: Saudi Arabia, the Gulf, then the near countries companies open in. */
export const COMMON_COUNTRIES = ['SAU', 'ARE', 'KWT', 'BHR', 'QAT', 'OMN', 'EGY', 'JOR'] as const;

export interface AreaValues extends NameValues {
  /** ISO 3166-1 alpha-3, as nationality. */
  country: string;
  /** '' = no area manager. */
  manager_employee_id: string;
}

export const areaValues = (area: Area | null): AreaValues => ({
  name_ar: area?.name_ar ?? '',
  name_en: area?.name_en ?? '',
  code: area?.code ?? '',
  country: area?.country ?? HOME_COUNTRY,
  manager_employee_id: area?.manager?.id ?? '',
});

export function validateArea(values: AreaValues): Errors<AreaValues> {
  const errors: Errors<AreaValues> = validateNames(values);
  if (!values.country) errors.country = 'people:form.error.required';
  else if (!isNationalityCode(values.country)) errors.country = 'people:area.error.country';
  return errors;
}

/** The whole area (the PUT replaces it): `active` is the switch, kept as it is unless it is the change. */
export const toAreaInput = (values: AreaValues, active: boolean): AreaInput => ({
  ...names(values),
  country: values.country,
  manager_employee_id: values.manager_employee_id || null,
  active,
});

type Details = ReadonlyArray<{ field: string; code: string }>;

/** A refusal of an area save, field by field: 400 `country` INVALID_VALUE besides the shared ones. */
export function areaServerErrors(details: Details): Errors<AreaValues> {
  const { code, name_ar, name_en, manager_employee_id } = catalogueServerErrors(details);
  const errors: Errors<AreaValues> = { code, name_ar, name_en, manager_employee_id };
  if (details.some((detail) => detail.field === 'country')) errors.country = 'people:area.error.country';
  return Object.fromEntries(Object.entries(errors).filter(([, key]) => key)) as Errors<AreaValues>;
}

// ---- the area and the time zone of a work location ---------------------------------------------

/** Every IANA zone the browser knows, the common ones first; a stored zone it does not know stays choosable. */
export function locationTimeZones(current: string): string[] {
  const intl = Intl as typeof Intl & { supportedValuesOf?: (key: 'timeZone') => string[] };
  const known = intl.supportedValuesOf ? intl.supportedValuesOf('timeZone') : [];
  return [...new Set<string>([...PREFERRED_TIME_ZONES, ...known, current])].filter(Boolean);
}

/** A refusal of a work location save: 400 `area_id` INACTIVE / INVALID_REFERENCE, `time_zone` INVALID_FORMAT. */
export function workLocationRefusals(details: Details, values: WorkLocationValues): Errors<WorkLocationValues> {
  const errors = serverErrors(details, values);
  for (const { field, code } of details) {
    if (field === 'area_id') errors.area_id = code === 'INACTIVE' ? 'people:area.error.inactive' : 'people:area.error.gone';
    else if (field === 'time_zone') errors.time_zone = 'people:area.error.timeZone';
  }
  return errors;
}
