import { toLatinDigits } from '@/lib/digits';
import type { Group, GroupCondition, GroupConditionField, GroupInput, GroupKind, GroupMembershipInput } from './groupsApi';

/**
 * THE rules of the group form (T-0172): form values ↔ contract, the checks the server makes, and where a
 * refusal of the server is shown. Every problem is keyed by the contract's field path
 * (`rules.include[0].conditions[1].ids`, `people[2].employee_id`), so a local check and the server's answer
 * land on the same field.
 */

export const MAX_SETS = 20;
export const MAX_CONDITIONS = 10;
export const MAX_IDS = 50;
export const MAX_MONTHS = 600;
export const MAX_PEOPLE = 500;
export const NAME_MAX = 200;
export const DESCRIPTION_MAX = 1000;
export const CONTRACT_TYPES = ['INDEFINITE', 'FIXED'] as const;

/** The fields a condition can look at, in the order the picker offers them. */
export const CONDITION_FIELDS: readonly GroupConditionField[] = [
  'LEGAL_ENTITY',
  'ORG_UNIT',
  'WORK_LOCATION',
  'POSITION',
  'MANAGER',
  'CONTRACT_TYPE',
  'SERVICE_MONTHS',
  'PROBATION',
];

/** Fields whose condition is a list of ids. */
export const ID_FIELDS: ReadonlySet<GroupConditionField> = new Set(['LEGAL_ENTITY', 'ORG_UNIT', 'WORK_LOCATION', 'POSITION', 'MANAGER']);

export type Side = 'include' | 'exclude';

export interface ConditionValues {
  field: GroupConditionField;
  ids: string[];
  values: string[];
  min: string;
  max: string;
  in_probation: 'true' | 'false';
}

export interface RuleSetValues {
  conditions: ConditionValues[];
}

export interface GroupValues {
  name_ar: string;
  name_en: string;
  description: string;
  kind: GroupKind;
  include: RuleSetValues[];
  exclude: RuleSetValues[];
  /** Added by name. In a STATIC group these are all its members. */
  added: string[];
  /** Left out by name (DYNAMIC only): never a member, whatever else holds. */
  excluded: string[];
  manager_employee_id: string;
  /** Managers beside the main one (only with a main one). */
  extra_manager_ids: string[];
}

/** Problems by contract field path → i18n key (people namespace). */
export type GroupErrors = Record<string, string>;

export const newCondition = (field: GroupConditionField = 'ORG_UNIT'): ConditionValues => ({
  field,
  ids: [],
  values: [],
  min: '',
  max: '',
  in_probation: 'false',
});

export const newRuleSet = (): RuleSetValues => ({ conditions: [newCondition()] });

function conditionValues(condition: GroupCondition): ConditionValues {
  return {
    field: condition.field,
    ids: [...(condition.ids ?? [])],
    values: [...(condition.values ?? [])],
    min: condition.min === null || condition.min === undefined ? '' : String(condition.min),
    max: condition.max === null || condition.max === undefined ? '' : String(condition.max),
    in_probation: condition.in_probation ? 'true' : 'false',
  };
}

/** A saved group (or none) → form values. */
export function groupValues(group: Group | null): GroupValues {
  const sets = (side: Side) => (group?.rules?.[side] ?? []).map((set) => ({ conditions: set.conditions.map(conditionValues) }));
  return {
    name_ar: group?.name_ar ?? '',
    name_en: group?.name_en ?? '',
    description: group?.description ?? '',
    kind: group?.kind ?? 'DYNAMIC',
    include: group ? sets('include') : [newRuleSet()],
    exclude: sets('exclude'),
    added: (group?.people ?? []).filter((person) => person.mode === 'INCLUDE').map((person) => person.employee.id),
    excluded: (group?.people ?? []).filter((person) => person.mode === 'EXCLUDE').map((person) => person.employee.id),
    manager_employee_id: group?.manager?.id ?? '',
    extra_manager_ids: (group?.extra_managers ?? []).map((person) => person.id),
  };
}

/** Whole months typed as digits (Arabic digits too); undefined when empty, NaN when not a whole number. */
function months(text: string): number | undefined {
  const value = toLatinDigits(text.trim());
  if (!value) return undefined;
  return /^\d{1,4}$/.test(value) ? Number(value) : Number.NaN;
}

function conditionInput(condition: ConditionValues): GroupCondition {
  const { field } = condition;
  if (ID_FIELDS.has(field)) return { field, ids: condition.ids };
  if (field === 'CONTRACT_TYPE') return { field, values: condition.values };
  if (field === 'PROBATION') return { field, in_probation: condition.in_probation === 'true' };
  const min = months(condition.min);
  const max = months(condition.max);
  return { field, ...(min === undefined ? {} : { min }), ...(max === undefined ? {} : { max }) };
}

/** The named people in the order the contract numbers them: added first, then those left out. */
export function namedPeople(values: GroupValues): Array<{ employee_id: string; mode: 'INCLUDE' | 'EXCLUDE' }> {
  const added = values.added.map((employee_id) => ({ employee_id, mode: 'INCLUDE' as const }));
  if (values.kind === 'STATIC') return added;
  return [...added, ...values.excluded.map((employee_id) => ({ employee_id, mode: 'EXCLUDE' as const }))];
}

/** Whom the group holds, as the preview and the save send it. A STATIC group sends no rule sets. */
export function membershipInput(values: GroupValues): GroupMembershipInput {
  const people = namedPeople(values);
  if (values.kind === 'STATIC') return { kind: 'STATIC', people };
  const sets = (side: Side) => values[side].map((set) => ({ conditions: set.conditions.map(conditionInput) }));
  return { kind: 'DYNAMIC', rules: { include: sets('include'), exclude: sets('exclude') }, people };
}

export function groupInput(values: GroupValues): GroupInput {
  const description = values.description.trim();
  return {
    name_ar: values.name_ar.trim(),
    name_en: values.name_en.trim(),
    description: description || null,
    manager_employee_id: values.manager_employee_id || null,
    // The save replaces the group: what is left out here is deleted there.
    extra_manager_ids: values.extra_manager_ids,
    ...membershipInput(values),
  };
}

export const conditionPath = (side: Side, set: number, condition: number) => `rules.${side}[${set}].conditions[${condition}]`;
export const setPath = (side: Side, set: number) => `rules.${side}[${set}].conditions`;
/** `people[i]` of the contract for a person of the form. */
export const personPath = (values: GroupValues, list: 'added' | 'excluded', index: number) =>
  `people[${list === 'added' ? index : values.added.length + index}].employee_id`;

/** The checks of the membership part (the preview needs only these). Same paths and codes as the server. */
export function checkMembership(values: GroupValues): GroupErrors {
  const errors: GroupErrors = {};
  if (namedPeople(values).length > MAX_PEOPLE) errors.people = messageKey('people', 'TOO_MANY');
  if (values.kind === 'STATIC') return errors;
  for (const side of ['include', 'exclude'] as const) {
    if (values[side].length > MAX_SETS) errors[`rules.${side}`] = messageKey(`rules.${side}`, 'TOO_MANY');
    values[side].forEach((set, s) => {
      if (set.conditions.length === 0 || set.conditions.length > MAX_CONDITIONS) errors[setPath(side, s)] = messageKey(setPath(side, s), 'INVALID_VALUE');
      set.conditions.forEach((condition, c) => {
        const path = conditionPath(side, s, c);
        const fail = (member: string, code: string) => {
          errors[`${path}.${member}`] = messageKey(`${path}.${member}`, code);
        };
        if (ID_FIELDS.has(condition.field)) {
          if (condition.ids.length === 0 || condition.ids.length > MAX_IDS) fail('ids', 'INVALID_VALUE');
        } else if (condition.field === 'CONTRACT_TYPE') {
          if (condition.values.length === 0) fail('values', 'INVALID_VALUE');
        } else if (condition.field === 'SERVICE_MONTHS') {
          const min = months(condition.min);
          const max = months(condition.max);
          const bad = (n: number | undefined) => n !== undefined && (Number.isNaN(n) || n > MAX_MONTHS);
          if (min === undefined && max === undefined) fail('min', 'REQUIRED');
          else if (bad(min)) fail('min', 'OUT_OF_RANGE');
          else if (bad(max)) fail('max', 'OUT_OF_RANGE');
          else if (min !== undefined && max !== undefined && min > max) fail('max', 'BEFORE_MIN');
        }
      });
    });
  }
  const seen = new Set<string>();
  namedPeople(values).forEach((person, i) => {
    if (seen.has(person.employee_id)) errors[`people[${i}].employee_id`] = messageKey('employee_id', 'DUPLICATE');
    seen.add(person.employee_id);
  });
  return errors;
}

/** Every check before a save. */
export function checkGroup(values: GroupValues): GroupErrors {
  const errors: GroupErrors = {};
  const text = (field: 'name_ar' | 'name_en' | 'description', max: number, required: boolean) => {
    const value = values[field].trim();
    if (required && !value) errors[field] = messageKey(field, 'REQUIRED');
    else if (value.length > max) errors[field] = messageKey(field, 'TOO_LONG');
  };
  text('name_ar', NAME_MAX, true);
  text('name_en', NAME_MAX, true);
  text('description', DESCRIPTION_MAX, false);
  return { ...errors, ...checkMembership(values) };
}

/** The last member of a path without indexes: `rules.include[0].conditions[1].ids` → `ids`. */
function leaf(path: string): string {
  const last = path.slice(path.lastIndexOf('.') + 1);
  return last.replace(/\[\d+\]$/, '');
}

const MESSAGES: Record<string, string> = {
  'name_ar:REQUIRED': 'groups.error.nameRequired',
  'name_en:REQUIRED': 'groups.error.nameRequired',
  'name_ar:TOO_LONG': 'groups.error.nameTooLong',
  'name_en:TOO_LONG': 'groups.error.nameTooLong',
  'name_ar:DUPLICATE': 'groups.error.nameTaken',
  'name_en:DUPLICATE': 'groups.error.nameTaken',
  'description:TOO_LONG': 'groups.error.descriptionTooLong',
  'manager_employee_id:INACTIVE': 'groups.error.managerInactive',
  'conditions:INVALID_VALUE': 'groups.error.setSize',
  'include:TOO_MANY': 'groups.error.tooManySets',
  'exclude:TOO_MANY': 'groups.error.tooManySets',
  'ids:INVALID_VALUE': 'groups.error.pickSome',
  'values:INVALID_VALUE': 'groups.error.pickContract',
  'min:REQUIRED': 'groups.error.monthsRequired',
  'min:OUT_OF_RANGE': 'groups.error.monthsRange',
  'max:OUT_OF_RANGE': 'groups.error.monthsRange',
  'max:BEFORE_MIN': 'groups.error.maxBeforeMin',
  'in_probation:REQUIRED': 'groups.error.probationRequired',
  'employee_id:DUPLICATE': 'groups.error.personTwice',
  'people:TOO_MANY': 'groups.error.tooManyPeople',
  'mode:NOT_ALLOWED': 'groups.error.leftOutInStatic',
  'rules:NOT_ALLOWED': 'groups.error.rulesInStatic',
};

/** The message of a problem: by field and code, else by code alone. */
export function messageKey(path: string, code: string): string {
  const exact = MESSAGES[`${leaf(path)}:${code}`];
  if (exact) return exact;
  if (code === 'NOT_FOUND') return 'groups.error.notFound';
  if (code === 'NOT_ALLOWED') return 'groups.error.notAllowed';
  return 'groups.error.invalid';
}

/** The server's field problems keyed like the local ones. `people[i].mode` is said on the person. */
export function serverErrors(details: ReadonlyArray<{ field: string; code: string }>): GroupErrors {
  const errors: GroupErrors = {};
  for (const { field, code } of details) {
    if (field === 'expected_version' || field === 'id') continue;
    const path = field.replace(/^(people\[\d+\])\.mode$/, '$1.employee_id');
    errors[path] ??= messageKey(field, code);
  }
  return errors;
}

/** Every path the form shows a problem on, for these values. */
export function shownPaths(values: GroupValues): Set<string> {
  const paths = new Set(['name_ar', 'name_en', 'description', 'manager_employee_id']);
  if (values.kind === 'DYNAMIC') {
    for (const side of ['include', 'exclude'] as const) {
      values[side].forEach((set, s) => {
        paths.add(setPath(side, s));
        set.conditions.forEach((_, c) => {
          for (const member of ['ids', 'values', 'min', 'max', 'in_probation']) paths.add(`${conditionPath(side, s, c)}.${member}`);
        });
      });
    }
  }
  namedPeople(values).forEach((_, i) => paths.add(`people[${i}].employee_id`));
  return paths;
}

/** Problems with no field of their own on the form (e.g. `rules.include` TOO_MANY): said at the top. */
export function looseErrors(errors: GroupErrors, values: GroupValues): string[] {
  const shown = shownPaths(values);
  return [...new Set(Object.entries(errors).filter(([path]) => !shown.has(path)).map(([, key]) => key))];
}

export const hasErrors = (errors: GroupErrors) => Object.keys(errors).length > 0;

/** 409 `id` IN_USE: the group is named by a setting. */
export const isInUse = (details: ReadonlyArray<{ field: string; code: string }>) =>
  details.some((detail) => detail.field === 'id' && detail.code === 'IN_USE');
