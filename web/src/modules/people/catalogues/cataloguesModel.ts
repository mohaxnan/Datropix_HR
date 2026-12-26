import { toLatinDigits } from '@/lib/digits';
import type { Errors } from '../file/fileForms';
import type { EmploymentChange } from '../job/jobApi';
import type { BusinessUnit, BusinessUnitInput, Grade, GradeInput } from './cataloguesApi';

// The company's business units and grades (T-0249 S1): what a form holds, what is sent, what a refusal means.
// Areas (S2) reuse the names, the code and the switch: `areasModel.ts`.

/** The two catalogues, named as the dated change names their field. */
export type CatalogueKind = 'BUSINESS_UNIT' | 'GRADE';

export const NAME_MAX = 200;
/** A grade's place on the company's ladder (contract `sort_order`). */
export const GRADE_ORDER_MIN = 1;
export const GRADE_ORDER_MAX = 999;
const CODE = /^[0-9A-Za-z_-]{1,30}$/;

interface Value {
  id: string;
  active: boolean;
}

/**
 * The values a new choice may take: the switched-on ones. The value a person already has stays in the list
 * even when it is switched off (it stays on his file; choosing it again changes nothing).
 */
export function offeredValues<T extends Value>(items: readonly T[], current?: string | null): T[] {
  return items.filter((item) => item.active || item.id === current);
}

// ---- forms ------------------------------------------------------------------------------------

export interface NameValues {
  name_ar: string;
  name_en: string;
  code: string;
}
export interface UnitValues extends NameValues {
  /** '' = no manager. */
  manager_employee_id: string;
}
export interface GradeValues extends NameValues {
  /** 1–999 as typed. */
  sort_order: string;
}

export const unitValues = (unit: BusinessUnit | null): UnitValues => ({
  name_ar: unit?.name_ar ?? '',
  name_en: unit?.name_en ?? '',
  code: unit?.code ?? '',
  manager_employee_id: unit?.manager?.id ?? '',
});

/** A new grade goes below the lowest one so far. */
export function nextGradeOrder(grades: readonly Grade[]): number {
  const lowest = grades.reduce((most, grade) => Math.max(most, grade.sort_order), 0);
  return Math.min(GRADE_ORDER_MAX, lowest + 1);
}

export const gradeValues = (grade: Grade | null, grades: readonly Grade[]): GradeValues => ({
  name_ar: grade?.name_ar ?? '',
  name_en: grade?.name_en ?? '',
  code: grade?.code ?? '',
  sort_order: String(grade?.sort_order ?? nextGradeOrder(grades)),
});

export function validateNames(values: NameValues): Errors<NameValues> {
  const errors: Errors<NameValues> = {};
  for (const field of ['name_ar', 'name_en'] as const) {
    const length = values[field].trim().length;
    if (length === 0) errors[field] = 'people:form.error.required';
    else if (length > NAME_MAX) errors[field] = 'people:form.error.too_long';
  }
  const code = toLatinDigits(values.code.trim());
  if (code && !CODE.test(code)) errors.code = 'people:form.error.code';
  return errors;
}

export const validateUnit = (values: UnitValues): Errors<UnitValues> => validateNames(values);

const orderOf = (typed: string) => Number(toLatinDigits(typed.trim()));
export const isGradeOrder = (typed: string) => {
  const text = toLatinDigits(typed.trim());
  return /^\d{1,3}$/.test(text) && orderOf(text) >= GRADE_ORDER_MIN && orderOf(text) <= GRADE_ORDER_MAX;
};

export function validateGrade(values: GradeValues): Errors<GradeValues> {
  const errors: Errors<GradeValues> = validateNames(values);
  if (!isGradeOrder(values.sort_order)) errors.sort_order = 'people:catalogue.error.order';
  return errors;
}

/** The names and code as sent (trimmed; Arabic digits of the code in Latin). */
export const names = (values: NameValues) => ({
  name_ar: values.name_ar.trim(),
  name_en: values.name_en.trim(),
  code: toLatinDigits(values.code.trim()) || null,
});

/** The whole unit (the PUT replaces it): `active` is the switch, kept as it is unless it is the change. */
export const toUnitInput = (values: UnitValues, active: boolean): BusinessUnitInput => ({
  ...names(values),
  manager_employee_id: values.manager_employee_id || null,
  active,
});

export const toGradeInput = (values: GradeValues, active: boolean): GradeInput => ({
  ...names(values),
  sort_order: orderOf(values.sort_order),
  active,
});

type Details = ReadonlyArray<{ field: string; code: string }>;

/** A refusal of a save, field by field (409 `code` DUPLICATE, 400 manager INACTIVE, …). */
export function catalogueServerErrors(details: Details): Partial<Record<keyof UnitValues | keyof GradeValues, string>> {
  const errors: Partial<Record<keyof UnitValues | keyof GradeValues, string>> = {};
  for (const { field, code } of details) {
    if (field === 'code') errors.code = code === 'DUPLICATE' ? 'people:catalogue.error.codeTaken' : 'people:form.error.code';
    else if (field === 'name_ar' || field === 'name_en') errors[field] = code === 'TOO_LONG' ? 'people:form.error.too_long' : 'people:form.error.required';
    else if (field === 'manager_employee_id') errors.manager_employee_id = code === 'INACTIVE' ? 'people:catalogue.error.managerInactive' : 'people:form.error.invalid';
    else if (field === 'sort_order') errors.sort_order = 'people:catalogue.error.order';
  }
  return errors;
}

/** 409 `id` IN_USE: an employee or a dated change (also a past one) names the value. */
export const isInUse = (details: Details) => details.some((detail) => detail.field === 'id' && detail.code === 'IN_USE');

/**
 * q689-6: the waiting dated changes that would give this value. Switched off before their day, they are not
 * done on it (failure VALUE_INACTIVE).
 */
export function waitingNaming(changes: readonly EmploymentChange[], kind: CatalogueKind, id: string): number {
  return changes.filter((change) => change.status === 'SCHEDULED' && change.changes.some((moved) => moved.field === kind && moved.after === id)).length;
}
