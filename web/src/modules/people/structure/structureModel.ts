import { addDays, isCivilDate } from '@datropix/date-utils';
import type { Errors } from '../file/fileForms';
import type { EmploymentField } from '../job/jobApi';
import { MAX_DAYS_AHEAD, REASON_MAX, REASON_MIN } from '../job/jobForm';
import type { StructureAssignInput, StructureAssignRow, StructureGap, StructureOverview } from './structureApi';

export const GAPS: readonly StructureGap[] = ['WITHOUT_MANAGER', 'WITHOUT_ORG_UNIT', 'WITHOUT_WORK_LOCATION'];

/** What each gap list assigns in place. */
export const GAP_FIELD: Readonly<Record<StructureGap, EmploymentField>> = {
  WITHOUT_MANAGER: 'MANAGER',
  WITHOUT_ORG_UNIT: 'ORG_UNIT',
  WITHOUT_WORK_LOCATION: 'WORK_LOCATION',
};

/** The server takes 1–100 employees in one assignment. */
export const MAX_CHOSEN = 100;
export const GAP_PAGE_SIZE = 50;

/** `?gap=` of the gap page → the gap, or null when it names none. */
export function readGap(search: string): StructureGap | null {
  const gap = new URLSearchParams(search).get('gap');
  return GAPS.find((known) => known === gap) ?? null;
}

export function gapCount(overview: StructureOverview, gap: StructureGap): number {
  if (gap === 'WITHOUT_MANAGER') return overview.without_manager;
  if (gap === 'WITHOUT_ORG_UNIT') return overview.without_org_unit;
  return overview.without_work_location;
}

/**
 * The people without a manager who still need one: the top of the company (heads of a unit with no parent unit)
 * has none by design (q667-4, u677-2). An older server without `without_manager_top` counts everybody.
 */
export function managerGapLeft(overview: StructureOverview): number {
  return Math.max(0, overview.without_manager - (overview.without_manager_top ?? 0));
}

/**
 * The gaps worth a tile. The work-location gap only while the company has an active work location: a
 * company-wide reader knows it from `work_locations`; for a narrow one the server answers 0 without one.
 */
export function shownGaps(overview: StructureOverview): StructureGap[] {
  const hasLocations = overview.work_locations === null ? overview.without_work_location > 0 : overview.work_locations > 0;
  return GAPS.filter((gap) => gap !== 'WITHOUT_WORK_LOCATION' || hasLocations);
}

/** The company-wide numbers; empty for a narrow reader (`limited`, the server sends null). */
export function companyNumbers(overview: StructureOverview) {
  if (overview.limited) return [];
  return (
    [
      ['org_units', overview.org_units],
      ['positions', overview.positions],
      ['work_locations', overview.work_locations],
    ] as const
  ).flatMap(([key, value]) => (value === null ? [] : [{ key, value }]));
}

// ---- The assignment -----------------------------------------------------------------------------

export interface AssignValues {
  value: string;
  effective_date: string;
  reason: string;
}

export const assignValues = (today: string): AssignValues => ({ value: '', effective_date: today, reason: '' });

export function validateAssign(values: AssignValues, today: string): Errors<AssignValues> {
  const errors: Errors<AssignValues> = {};
  if (!values.value) errors.value = 'people:structure.assign.error.value';
  const date = values.effective_date;
  if (!isCivilDate(date)) errors.effective_date = 'people:form.error.date';
  else if (date > addDays(today, MAX_DAYS_AHEAD)) errors.effective_date = 'people:job.error.TOO_FAR_AHEAD';
  const reason = values.reason.trim().length;
  if (reason === 0) errors.reason = 'people:form.error.required';
  else if (reason < REASON_MIN) errors.reason = 'people:job.error.shortReason';
  else if (reason > REASON_MAX) errors.reason = 'people:form.error.too_long';
  return errors;
}

export const toAssignInput = (values: AssignValues, field: EmploymentField, employeeIds: readonly string[]): StructureAssignInput => ({
  employee_ids: [...employeeIds],
  field,
  value: values.value,
  effective_date: values.effective_date,
  reason: values.reason.trim(),
});

type Details = ReadonlyArray<{ field: string; code: string }>;

/** A 400 for the whole request → the field of the dialog it is about. */
export function assignServerErrors(details: Details): Errors<AssignValues> {
  const errors: Errors<AssignValues> = {};
  for (const { field, code } of details) {
    if (field === 'value') errors.value = code === 'INVALID_REFERENCE' ? 'people:structure.assign.error.INVALID_REFERENCE' : 'people:form.error.invalid';
    else if (field === 'effective_date') errors.effective_date = code === 'TOO_FAR_AHEAD' ? 'people:job.error.TOO_FAR_AHEAD' : 'people:form.error.date';
    else if (field === 'reason') errors.reason = 'people:job.error.shortReason';
  }
  return errors;
}

/** Whole-request problems about the chosen people (none of them has a field in the dialog). */
export function chosenRefusal(details: Details): string | null {
  const code = details.find((detail) => detail.field === 'employee_ids')?.code;
  return code ? `people:structure.assign.error.employees.${code === 'TOO_MANY' || code === 'DUPLICATE' ? code : 'REQUIRED'}` : null;
}

/** Refusal codes of one row that have their own sentence (`people:structure.refusal.<code>`). */
const ROW_CODES = new Set([
  'NOT_FOUND',
  'INACTIVE',
  'EMPLOYEE_INACTIVE',
  'OWN_RECORD',
  'NO_CHANGE',
  'BEFORE_HIRE_DATE',
  'LATER_CHANGE',
  'ALREADY_WAITING',
  'MANAGER_CYCLE',
  'MANAGER_INACTIVE',
  'WORK_LOCATION_ARCHIVED',
  'VALUE_INACTIVE',
]);

/** The i18n key that says why one employee was refused; a manager who would be his own manager is said apart. */
export function refusalKey(row: StructureAssignRow, input: Pick<StructureAssignInput, 'field' | 'value'>): string {
  const code = row.error_code ?? '';
  if (code === 'MANAGER_CYCLE' && input.field === 'MANAGER' && input.value === row.employee_id) return 'structure.refusal.SELF';
  return ROW_CODES.has(code) ? `structure.refusal.${code}` : 'structure.refusal.other';
}

/** Done rows that wait for their day (a later date): they stay on the gap list until then. */
export function waitingIds(rows: readonly StructureAssignRow[]): string[] {
  return rows.filter((row) => row.outcome === 'DONE' && row.change_status === 'SCHEDULED').map((row) => row.employee_id);
}

/** After an assignment: the refused stay chosen (to try another value), the others are let go. */
export function keepChosen(chosen: ReadonlySet<string>, rows: readonly StructureAssignRow[]): Set<string> {
  const refused = new Set(rows.filter((row) => row.outcome === 'REFUSED').map((row) => row.employee_id));
  return new Set([...chosen].filter((id) => refused.has(id)));
}
