import { toLatinDigits } from '@/lib/digits';
import type { OrgUnit, OrgUnitInput, Position, PositionInput } from './peopleTypes';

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
