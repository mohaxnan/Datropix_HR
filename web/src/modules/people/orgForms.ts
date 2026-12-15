import { toLatinDigits } from '@/lib/digits';
import type { OrgUnit, OrgUnitHeadInput, OrgUnitInput, Position, PositionInput } from './peopleTypes';

/** Org-unit and position forms (T-0117 `OrgUnitInput`, `PositionInput`). */

export const TITLE_MAX = 200;
const CODE_PATTERN = /^[0-9A-Za-z_-]{1,30}$/;
const SSCO_PATTERN = /^[0-9]{4,10}$/;

export interface OrgUnitValues {
  name_ar: string;
  name_en: string;
  code: string;
  parent_id: string;
}
export type OrgUnitErrors = Partial<Record<keyof OrgUnitValues, string>>;

/** The head part of the unit dialog (T-0171). Empty `employee_id` = no head. */
export interface OrgHeadValues {
  employee_id: string;
  since: string;
}
export type OrgHeadErrors = Partial<Record<keyof OrgHeadValues, string>>;

export interface PositionValues {
  title_ar: string;
  title_en: string;
  ssco_code: string;
}
export type PositionErrors = Partial<Record<keyof PositionValues, string>>;

const REQUIRED = 'people:form.error.required';
const TOO_LONG = 'people:form.error.too_long';

function nameError(value: string): string | undefined {
  const text = value.trim();
  if (!text) return REQUIRED;
  if (text.length > TITLE_MAX) return TOO_LONG;
  return undefined;
}

export function orgUnitValues(unit: OrgUnit | null, parentId = ''): OrgUnitValues {
  return unit
    ? { name_ar: unit.name_ar, name_en: unit.name_en, code: unit.code ?? '', parent_id: unit.parent_id ?? '' }
    : { name_ar: '', name_en: '', code: '', parent_id: parentId };
}

export function validateOrgUnit(values: OrgUnitValues): OrgUnitErrors {
  const errors: OrgUnitErrors = {};
  const ar = nameError(values.name_ar);
  if (ar) errors.name_ar = ar;
  const en = nameError(values.name_en);
  if (en) errors.name_en = en;
  const code = toLatinDigits(values.code.trim());
  if (code && !CODE_PATTERN.test(code)) errors.code = 'people:form.error.code';
  return errors;
}

export function toOrgUnitInput(values: OrgUnitValues): OrgUnitInput {
  const code = toLatinDigits(values.code.trim());
  return {
    name_ar: values.name_ar.trim(),
    name_en: values.name_en.trim(),
    code: code || null,
    parent_id: values.parent_id || null,
  };
}

/** True when saving `values` would change the unit itself (an unchanged unit is not sent again). */
export function orgUnitChanged(unit: OrgUnit | null, values: OrgUnitValues): boolean {
  return !unit || JSON.stringify(toOrgUnitInput(values)) !== JSON.stringify(toOrgUnitInput(orgUnitValues(unit)));
}

export function orgHeadValues(unit: OrgUnit | null): OrgHeadValues {
  return { employee_id: unit?.head?.employee.id ?? '', since: unit?.head?.since ?? '' };
}

/** A newly chosen head starts today; choosing the recorded one again brings his own date back. */
export function chooseHead(unit: OrgUnit | null, employeeId: string, today: string): OrgHeadValues {
  const recorded = orgHeadValues(unit);
  if (!employeeId) return { employee_id: '', since: '' };
  return employeeId === recorded.employee_id ? recorded : { employee_id: employeeId, since: today };
}

export function orgHeadChanged(unit: OrgUnit | null, values: OrgHeadValues): boolean {
  const recorded = orgHeadValues(unit);
  return values.employee_id !== recorded.employee_id || values.since !== recorded.since;
}

export function validateOrgHead(values: OrgHeadValues, today: string): OrgHeadErrors {
  if (!values.employee_id) return {};
  if (!values.since) return { since: REQUIRED };
  return values.since > today ? { since: 'people:orgForm.error.head_since_future' } : {};
}

export function toOrgHeadInput(values: OrgHeadValues): OrgUnitHeadInput {
  return values.employee_id ? { employee_id: values.employee_id, since: values.since } : { employee_id: null };
}

const HEAD_ERRORS: Record<string, string> = {
  'employee_id:NOT_FOUND': 'people:orgForm.error.head_not_found',
  'employee_id:INACTIVE': 'people:orgForm.error.head_inactive',
  'since:IN_THE_FUTURE': 'people:orgForm.error.head_since_future',
  'since:BEFORE_HIRE_DATE': 'people:orgForm.error.head_since_before_hire',
  'since:NOT_ALLOWED': 'people:orgForm.error.head_since_not_allowed',
};

/** Server `details` of `PUT …/head` → field errors. */
export function orgHeadServerErrors(details: ReadonlyArray<{ field: string; code: string }>): OrgHeadErrors {
  const errors: OrgHeadErrors = {};
  for (const { field, code } of details) {
    if (field === 'employee_id' || field === 'since') errors[field] = HEAD_ERRORS[`${field}:${code}`] ?? 'people:form.error.invalid';
  }
  return errors;
}

/**
 * Units that may be chosen as the parent of `unitId`: every unit except itself and those below it
 * (choosing one of them would make a loop — the server refuses it with `CYCLE` too).
 */
export function allowedParents(units: readonly OrgUnit[], unitId: string | null): OrgUnit[] {
  if (!unitId) return [...units];
  const blocked = new Set([unitId]);
  let grew = true;
  while (grew) {
    grew = false;
    for (const unit of units) {
      if (unit.parent_id && blocked.has(unit.parent_id) && !blocked.has(unit.id)) {
        blocked.add(unit.id);
        grew = true;
      }
    }
  }
  return units.filter((unit) => !blocked.has(unit.id));
}

export function positionValues(position: Position | null): PositionValues {
  return position
    ? { title_ar: position.title_ar, title_en: position.title_en, ssco_code: position.ssco_code ?? '' }
    : { title_ar: '', title_en: '', ssco_code: '' };
}

export function validatePosition(values: PositionValues): PositionErrors {
  const errors: PositionErrors = {};
  const ar = nameError(values.title_ar);
  if (ar) errors.title_ar = ar;
  const en = nameError(values.title_en);
  if (en) errors.title_en = en;
  const ssco = toLatinDigits(values.ssco_code.trim());
  if (ssco && !SSCO_PATTERN.test(ssco)) errors.ssco_code = 'people:orgForm.error.ssco';
  return errors;
}

export function toPositionInput(values: PositionValues): PositionInput {
  const ssco = toLatinDigits(values.ssco_code.trim());
  return { title_ar: values.title_ar.trim(), title_en: values.title_en.trim(), ssco_code: ssco || null };
}

/** Server `details` → field errors for either form (`CYCLE` on `parent_id`, `DUPLICATE` on `code`). */
export function orgServerErrors<F extends string>(
  details: ReadonlyArray<{ field: string; code: string }>,
  fields: readonly F[],
): Partial<Record<F, string>> {
  const errors: Partial<Record<F, string>> = {};
  for (const { field, code } of details) {
    if (!(fields as readonly string[]).includes(field)) continue;
    errors[field as F] =
      code === 'CYCLE'
        ? 'people:orgForm.error.cycle'
        : code === 'DUPLICATE'
          ? 'people:orgForm.error.duplicate'
          : code === 'REQUIRED' || code === 'EMPTY'
            ? REQUIRED
            : 'people:form.error.invalid';
  }
  return errors;
}
