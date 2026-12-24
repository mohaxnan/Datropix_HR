import { toLatinDigits } from '@/lib/digits';
import type { PunchLocationGroup, PunchLocationGroupInput, WorkLocationFenceInput } from './punchPlacesApi';

/**
 * Pure rules of the punch places screens (T-0242 W1): a fence form ↔ its body, a location group form ↔ its body, and
 * the server's refusals as i18n keys of the `time` namespace (`punchPlaces.*`). The server decides again on every call.
 */

/** Contract bounds (WorkLocationFenceInput). */
export const RADIUS = { min: 50, max: 5000, proposed: 150 } as const;
export const GROUP_NAME_MAX = 100;
export const GROUP_LOCATIONS_MAX = 500;

export type Errors = Partial<Record<string, string>>;

// --- fence ---------------------------------------------------------------------------------------

export interface FenceForm {
  latitude: string;
  longitude: string;
  radius: string;
}

export const fenceFormOf = (fence: { latitude: string; longitude: string; radius_m: number } | null | undefined): FenceForm => ({
  latitude: fence?.latitude ?? '',
  longitude: fence?.longitude ?? '',
  radius: String(fence?.radius_m ?? RADIUS.proposed),
});

/** Degrees as typed (Arabic-Indic digits, the Arabic decimal mark and a leading minus too) → canonical text; null = not a number. */
export function degreesText(typed: string): string | null {
  const text = toLatinDigits(typed).trim().replace('٫', '.').replace('−', '-');
  if (!/^-?\d{1,3}(\.\d{1,15})?$/.test(text)) return null;
  const value = Number(text);
  return Number.isFinite(value) ? text : null;
}

/** A whole number as typed; null when it is not one. */
export function wholeNumber(typed: string): number | null {
  const text = toLatinDigits(typed).trim();
  return /^\d{1,6}$/.test(text) ? Number(text) : null;
}

const FENCE_ERR = 'punchPlaces.fence.err';

export function validateFence(form: FenceForm): Errors {
  const errors: Errors = {};
  const latitude = degreesText(form.latitude);
  const longitude = degreesText(form.longitude);
  if (!form.latitude.trim()) errors.latitude = `${FENCE_ERR}.required`;
  else if (latitude === null || Math.abs(Number(latitude)) > 90) errors.latitude = `${FENCE_ERR}.latitude`;
  if (!form.longitude.trim()) errors.longitude = `${FENCE_ERR}.required`;
  else if (longitude === null || Math.abs(Number(longitude)) > 180) errors.longitude = `${FENCE_ERR}.longitude`;
  const radius = wholeNumber(form.radius);
  if (!form.radius.trim()) errors.radius_m = `${FENCE_ERR}.required`;
  else if (radius === null || radius < RADIUS.min || radius > RADIUS.max) errors.radius_m = `${FENCE_ERR}.radius`;
  return errors;
}

/** A valid form → the PUT body. */
export function toFenceInput(form: FenceForm, expectedVersion: number): WorkLocationFenceInput {
  return {
    latitude: degreesText(form.latitude) ?? form.latitude.trim(),
    longitude: degreesText(form.longitude) ?? form.longitude.trim(),
    radius_m: wholeNumber(form.radius) ?? Number.NaN,
    expected_version: expectedVersion,
  };
}

/** A browser position → the two fields (6 decimals, the precision the server keeps). */
export const positionText = (degrees: number): string => degrees.toFixed(6);

/** A fence refusal → errors on the fields, or one general sentence key. */
export function readFenceRefusal(details: ReadonlyArray<{ field: string; code: string }>): { errors: Errors; general: string | null } {
  const errors: Errors = {};
  let general: string | null = null;
  for (const { field, code } of details) {
    if (field === 'latitude' || field === 'longitude') errors[field] = `${FENCE_ERR}.${field}`;
    else if (field === 'radius_m') errors.radius_m = `${FENCE_ERR}.radius`;
    else if (code === 'STALE_VERSION') general = 'punchPlaces.refused.STALE_VERSION';
  }
  return { errors, general };
}

// --- location group ------------------------------------------------------------------------------

export interface GroupForm {
  name_ar: string;
  name_en: string;
  separate_in_out: boolean;
  location_ids: string[];
  check_in_location_ids: string[];
  check_out_location_ids: string[];
}

export const groupFormOf = (group: PunchLocationGroup | null): GroupForm => ({
  name_ar: group?.name_ar ?? '',
  name_en: group?.name_en ?? '',
  separate_in_out: group?.separate_in_out ?? false,
  location_ids: [...(group?.location_ids ?? [])],
  check_in_location_ids: [...(group?.check_in_location_ids ?? [])],
  check_out_location_ids: [...(group?.check_out_location_ids ?? [])],
});

/** The lists a form shows: one list, or check-in + check-out. */
export const groupLists = (separate: boolean) =>
  separate ? (['check_in_location_ids', 'check_out_location_ids'] as const) : (['location_ids'] as const);
export type GroupList = 'location_ids' | 'check_in_location_ids' | 'check_out_location_ids';

const GROUP_ERR = 'punchPlaces.groups.err';

export function validateGroup(form: GroupForm): Errors {
  const errors: Errors = {};
  for (const field of ['name_ar', 'name_en'] as const) {
    const name = form[field].trim();
    if (!name) errors[field] = `${GROUP_ERR}.required`;
    else if ([...name].length > GROUP_NAME_MAX) errors[field] = `${GROUP_ERR}.nameLong`;
  }
  for (const list of groupLists(form.separate_in_out)) {
    if (form[list].length === 0) errors[list] = `${GROUP_ERR}.noPlace`;
    else if (form[list].length > GROUP_LOCATIONS_MAX) errors[list] = `${GROUP_ERR}.TOO_MANY`;
  }
  return errors;
}

/** A valid form → the body; the lists the switch hides are sent empty. */
export function toGroupInput(form: GroupForm, expectedVersion?: number): PunchLocationGroupInput {
  return {
    name_ar: form.name_ar.trim(),
    name_en: form.name_en.trim(),
    separate_in_out: form.separate_in_out,
    location_ids: form.separate_in_out ? [] : form.location_ids,
    check_in_location_ids: form.separate_in_out ? form.check_in_location_ids : [],
    check_out_location_ids: form.separate_in_out ? form.check_out_location_ids : [],
    ...(expectedVersion === undefined ? {} : { expected_version: expectedVersion }),
  };
}

const GROUP_FIELDS = new Set(['name_ar', 'name_en', 'location_ids', 'check_in_location_ids', 'check_out_location_ids']);
const GROUP_CODES = new Set(['INVALID_LENGTH', 'NAME_TAKEN', 'REQUIRED', 'NOT_ALLOWED', 'TOO_MANY', 'UNKNOWN_ID']);

/** A group refusal → errors on the fields it names; STALE_VERSION / IN_USE / a field the form hides → one sentence. */
export function readGroupRefusal(details: ReadonlyArray<{ field: string; code: string }>): { errors: Errors; general: string | null } {
  const errors: Errors = {};
  let general: string | null = null;
  for (const { field, code } of details) {
    if (field === 'name_ar' && code === 'TOO_MANY') general = `${GROUP_ERR}.TOO_MANY_GROUPS`;
    else if (GROUP_FIELDS.has(field) && GROUP_CODES.has(code)) errors[field] = code === 'REQUIRED' ? `${GROUP_ERR}.noPlace` : `${GROUP_ERR}.${code}`;
    else if (code === 'STALE_VERSION' || code === 'IN_USE') general = `punchPlaces.refused.${code}`;
  }
  return { errors, general };
}

/** Toggle one id in a list. */
export const toggled = (ids: readonly string[], id: string, on: boolean): string[] => (on ? [...ids.filter((other) => other !== id), id] : ids.filter((other) => other !== id));
