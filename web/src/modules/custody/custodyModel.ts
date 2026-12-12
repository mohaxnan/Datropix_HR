import { addDays } from '@datropix/date-utils';
import { formatSar, parseSar } from '@/modules/payroll/payrollModel';
import type { Asset, AssetCategory, AssetInput, AssignmentInput, Condition, ReturnInput } from './custodyTypes';

/** Contract limits (T-0124 `AssetInput`, `AssignmentInput`, `ReturnInput`). */
export const CODE_MAX = 40;
export const NAME_MAX = 200;
export const SERIAL_MAX = 100;
export const NOTE_MAX = 500;
/** An assignment may be dated up to a year back. */
export const ASSIGN_BACK_DAYS = 365;

/** Error = an i18n key of the `custody` namespace. */
export type Errors<K extends string> = Partial<Record<K, string>>;

const isCivil = (value: string) => /^\d{4}-\d{2}-\d{2}$/.test(value);
const trimmed = (value: string) => value.trim();
const optional = (value: string) => (value.trim() === '' ? null : value.trim());

// ---- asset -----------------------------------------------------------------------------------

export interface AssetFormValues {
  asset_code: string;
  category: AssetCategory | '';
  name: string;
  serial_number: string;
  value: string;
  note: string;
}

export const EMPTY_ASSET_FORM: AssetFormValues = { asset_code: '', category: '', name: '', serial_number: '', value: '', note: '' };

/** The form for an existing asset (the value back in SAR, without thousands separators). */
export function assetFormOf(asset: Asset): AssetFormValues {
  return {
    asset_code: asset.asset_code,
    category: asset.category,
    name: asset.name,
    serial_number: asset.serial_number ?? '',
    value: asset.value === null ? '' : formatSar(asset.value).replace(/,/g, ''),
    note: asset.note ?? '',
  };
}

export function validateAsset(values: AssetFormValues): { errors: Errors<keyof AssetFormValues>; body: AssetInput | null } {
  const errors: Errors<keyof AssetFormValues> = {};
  const code = trimmed(values.asset_code);
  if (!code) errors.asset_code = 'form.required';
  else if (code.length > CODE_MAX) errors.asset_code = 'form.tooLong';
  if (!values.category) errors.category = 'form.required';
  const name = trimmed(values.name);
  if (!name) errors.name = 'form.required';
  else if (name.length > NAME_MAX) errors.name = 'form.tooLong';
  if (trimmed(values.serial_number).length > SERIAL_MAX) errors.serial_number = 'form.tooLong';
  let value: number | null = null;
  if (trimmed(values.value)) {
    value = parseSar(values.value);
    if (value === null) errors.value = 'form.invalid';
  }
  if (trimmed(values.note).length > NOTE_MAX) errors.note = 'form.tooLong';
  if (Object.keys(errors).length > 0 || !values.category) return { errors, body: null };
  return {
    errors,
    body: {
      asset_code: code,
      category: values.category,
      name,
      serial_number: optional(values.serial_number),
      value,
      note: optional(values.note),
    },
  };
}

// ---- assign ----------------------------------------------------------------------------------

export interface AssignFormValues {
  employee_id: string;
  asset_id: string;
  assigned_on: string;
  condition: Condition;
  signed_form: boolean;
  note: string;
}

export function validateAssign(
  values: AssignFormValues,
  today: string,
): { errors: Errors<keyof AssignFormValues>; body: AssignmentInput | null } {
  const errors: Errors<keyof AssignFormValues> = {};
  if (!values.employee_id) errors.employee_id = 'form.required';
  if (!values.asset_id) errors.asset_id = 'form.required';
  if (!isCivil(values.assigned_on)) errors.assigned_on = 'form.required';
  else if (values.assigned_on > today) errors.assigned_on = 'error.future';
  else if (values.assigned_on < addDays(today, -ASSIGN_BACK_DAYS)) errors.assigned_on = 'error.tooOld';
  if (values.condition === 'LOST') errors.condition = 'form.invalid';
  if (trimmed(values.note).length > NOTE_MAX) errors.note = 'form.tooLong';
  if (Object.keys(errors).length > 0) return { errors, body: null };
  return {
    errors,
    body: {
      employee_id: values.employee_id,
      asset_id: values.asset_id,
      assigned_on: values.assigned_on,
      condition: values.condition,
      signed_form: values.signed_form,
      note: optional(values.note),
    },
  };
}

// ---- return ----------------------------------------------------------------------------------

export interface ReturnFormValues {
  returned_on: string;
  condition: Condition | '';
  note: string;
}

export function validateReturn(
  values: ReturnFormValues,
  { today, assignedOn }: { today: string; assignedOn: string },
): { errors: Errors<keyof ReturnFormValues>; body: ReturnInput | null } {
  const errors: Errors<keyof ReturnFormValues> = {};
  if (!isCivil(values.returned_on)) errors.returned_on = 'form.required';
  else if (values.returned_on > today) errors.returned_on = 'error.future';
  else if (values.returned_on < assignedOn) errors.returned_on = 'error.beforeAssigned';
  if (!values.condition) errors.condition = 'form.required';
  if (trimmed(values.note).length > NOTE_MAX) errors.note = 'form.tooLong';
  if (Object.keys(errors).length > 0 || !values.condition) return { errors, body: null };
  return { errors, body: { returned_on: values.returned_on, condition: values.condition, note: optional(values.note) } };
}

/** A server problem (field + code) → the form field and the message key. */
export function serverFieldError(detail: { field: string; code: string }): { field: string; key: string } | null {
  const KEYS: Record<string, string> = {
    DUPLICATE: 'error.duplicateCode',
    NOT_AVAILABLE: 'error.notAvailable',
    IN_THE_FUTURE: 'error.future',
    TOO_FAR_BACK: 'error.tooOld',
    BEFORE_ASSIGNED_ON: 'error.beforeAssigned',
    BEFORE_HIRE_DATE: 'error.beforeHire',
    TOO_LONG: 'form.tooLong',
    INVALID_LENGTH: 'form.tooLong',
    REQUIRED: 'form.required',
    INACTIVE: 'error.inactive',
  };
  if (!detail.field) return null;
  return { field: detail.field, key: KEYS[detail.code] ?? 'form.invalid' };
}
