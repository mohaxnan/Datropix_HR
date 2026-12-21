import type { Schemas } from '@datropix/api-client';
import { isCivilDate } from '@datropix/date-utils';
import { PERMISSION } from '@/lib/permissions';
import { toLatinDigits } from '@/lib/digits';

// The company's own employee fields (T-0238): every rule of the web side lives here, the screens only ask.

export type CustomField = Schemas['CustomField'];
export type CustomFieldType = Schemas['CustomFieldType'];
export type CustomFieldCategory = Schemas['CustomFieldCategory'];
export type CustomFieldOption = Schemas['CustomFieldOption'];
export type CustomFieldInput = Schemas['CustomFieldInput'];
export type CustomFieldUpdate = Schemas['CustomFieldUpdate'];
export type CustomFieldValue = Schemas['CustomFieldValue'];
export type EmployeeCustomField = Schemas['EmployeeCustomField'];
export type EmployeeCustomFields = Schemas['EmployeeCustomFields'];
export type CustomFieldValueInput = Schemas['CustomFieldValueInput'];
export type CustomFieldValuesInput = Schemas['CustomFieldValuesInput'];
export type CustomFieldCondition = Schemas['CustomFieldCondition'];
export type CustomFieldTest = Schemas['CustomFieldTest'];

export const FIELD_TYPES: readonly CustomFieldType[] = ['TEXT', 'NUMBER', 'DATE', 'SINGLE_CHOICE', 'MULTI_CHOICE', 'YES_NO'];
export const FIELD_CATEGORIES: readonly CustomFieldCategory[] = ['JOB', 'PERSONAL'];

export const LABEL_MAX = 100;
export const OPTIONS_MAX = 100;
export const TEXT_MAX = 500;
export const CONTAINS_MAX = 100;
export const LAST_POSITION = 1000;
/** The list sends at most this many columns and conditions of these fields. */
export const COLUMNS_MAX = 20;
export const CONDITIONS_MAX = 10;

export const isChoiceType = (type: CustomFieldType) => type === 'SINGLE_CHOICE' || type === 'MULTI_CHOICE';

// --- who may do what (the server is the guard; this only decides what is offered) -------------------

type Can = (code: string) => boolean;

/** Reading the values of a category: PERSONAL needs the personal-data right as well. */
export const mayRead = (category: CustomFieldCategory, can: Can) =>
  can(PERMISSION.employeeRead) && (category === 'JOB' || can(PERMISSION.personalRead));

/** Writing values of a category: PERSONAL = the personal-data write right, JOB = the file's write right. */
export const mayWriteValues = (category: CustomFieldCategory, can: Can) =>
  category === 'PERSONAL' ? mayRead(category, can) && can(PERMISSION.personalWrite) : can(PERMISSION.employeeWrite);

/** Defining, changing, archiving, restoring a field: a PERSONAL one also needs the personal-data write right. */
export const mayDefine = (category: CustomFieldCategory, can: Can) =>
  can(PERMISSION.employeeWrite) && (category === 'JOB' || can(PERMISSION.personalWrite));

// --- numbers travel as decimal text -----------------------------------------------------------------

const NUMBER_TEXT = /^-?\d{1,12}(\.\d{1,3})?$/;

/** What the person typed as the contract's decimal text (Arabic digits and separators allowed); null = not a number. */
export function readNumber(typed: string): string | null {
  const text = toLatinDigits(typed.trim()).replace(/[٫,]/g, '.').replace(/[−–]/g, '-').replace(/[\s٬]/g, '');
  return NUMBER_TEXT.test(text) ? text : null;
}

// --- the definition form ------------------------------------------------------------------------------

export interface OptionDraft {
  /** Only for React: stays the same while the labels change. */
  key: string;
  /** The server's id of an existing choice; null = new. */
  id: string | null;
  label_ar: string;
  label_en: string;
}

export interface FieldFormValues {
  field_type: CustomFieldType;
  category: CustomFieldCategory;
  label_ar: string;
  label_en: string;
  required: boolean;
  options: OptionDraft[];
}

export type FieldFormErrors = Partial<Record<'label_ar' | 'label_en' | 'options' | 'category' | 'field_type', string>> & {
  /** Per choice key. */
  option?: Record<string, string>;
};

let keys = 0;
export const newOption = (): OptionDraft => ({ key: `new-${++keys}`, id: null, label_ar: '', label_en: '' });

export function fieldFormValues(field: CustomField | null, category: CustomFieldCategory = 'JOB'): FieldFormValues {
  if (!field) return { field_type: 'TEXT', category, label_ar: '', label_en: '', required: false, options: [] };
  return {
    field_type: field.field_type,
    category: field.category,
    label_ar: field.label_ar,
    label_en: field.label_en,
    required: field.required,
    options: field.options.map((option) => ({ key: option.id, id: option.id, label_ar: option.label_ar, label_en: option.label_en })),
  };
}

/** A new choice field starts with two empty choices; another type keeps none. */
export function withType(values: FieldFormValues, type: CustomFieldType): FieldFormValues {
  const options = isChoiceType(type) ? (values.options.length > 0 ? values.options : [newOption(), newOption()]) : [];
  return { ...values, field_type: type, options };
}

const sameText = (a: string, b: string) => a.trim().toLocaleLowerCase() === b.trim().toLocaleLowerCase();

/** i18n keys under `fields.error.*`. Other fields' labels are compared like the server does (unique in the company). */
export function validateField(values: FieldFormValues, others: readonly CustomField[]): FieldFormErrors {
  const errors: FieldFormErrors = {};
  for (const lang of ['ar', 'en'] as const) {
    const label = values[`label_${lang}`].trim();
    if (!label) errors[`label_${lang}`] = 'fields.error.label';
    else if (label.length > LABEL_MAX) errors[`label_${lang}`] = 'fields.error.labelLong';
    else if (others.some((other) => sameText(other[`label_${lang}`], label))) errors[`label_${lang}`] = 'fields.error.duplicate';
  }
  if (isChoiceType(values.field_type)) {
    const option: Record<string, string> = {};
    if (values.options.length === 0) errors.options = 'fields.error.noOptions';
    if (values.options.length > OPTIONS_MAX) errors.options = 'fields.error.manyOptions';
    values.options.forEach((draft, index) => {
      const ar = draft.label_ar.trim();
      const en = draft.label_en.trim();
      if (!ar || !en) option[draft.key] = 'fields.error.optionLabel';
      else if (ar.length > LABEL_MAX || en.length > LABEL_MAX) option[draft.key] = 'fields.error.labelLong';
      else if (values.options.slice(0, index).some((before) => sameText(before.label_ar, ar) || sameText(before.label_en, en))) {
        option[draft.key] = 'fields.error.optionTwice';
      }
    });
    if (Object.keys(option).length > 0) errors.option = option;
  }
  return errors;
}

export const hasFieldErrors = (errors: FieldFormErrors) =>
  Object.entries(errors).some(([key, value]) => (key === 'option' ? Object.keys(value as object).length > 0 : Boolean(value)));

const optionsOf = (values: FieldFormValues) =>
  isChoiceType(values.field_type)
    ? values.options.map((draft) => ({ id: draft.id, label_ar: draft.label_ar.trim(), label_en: draft.label_en.trim() }))
    : undefined;

export function toFieldInput(values: FieldFormValues): CustomFieldInput {
  return {
    field_type: values.field_type,
    category: values.category,
    label_ar: values.label_ar.trim(),
    label_en: values.label_en.trim(),
    required: values.required,
    options: optionsOf(values),
  };
}

/** Type and category are sent as they are: they never change (the server refuses another one). */
export function toFieldUpdate(values: FieldFormValues, field: CustomField, position = field.position): CustomFieldUpdate {
  return {
    field_type: field.field_type,
    category: field.category,
    label_ar: values.label_ar.trim(),
    label_en: values.label_en.trim(),
    required: values.required,
    position,
    options: optionsOf(values),
    expected_version: field.version,
  };
}

/** Server refusals of a definition → the form's errors (i18n keys). */
export function fieldRefusals(details: ReadonlyArray<{ field: string; code: string }>): FieldFormErrors {
  const errors: FieldFormErrors = {};
  for (const { field, code } of details) {
    if (field === 'label_ar' || field === 'label_en') {
      errors[field] = code === 'DUPLICATE' ? 'fields.error.duplicate' : 'fields.error.label';
    } else if (field === 'options' || field.startsWith('options[')) {
      errors.options = code === 'OPTION_IN_USE' ? 'fields.error.optionInUse' : 'fields.error.optionsRefused';
    } else if (field === 'field_type' || field === 'category') {
      errors[field] = `fields.error.${code === 'TYPE_LOCKED' || code === 'CATEGORY_LOCKED' ? 'locked' : 'refused'}`;
    }
  }
  return errors;
}

// --- order --------------------------------------------------------------------------------------------

/**
 * The positions to write so that `id` moves one place up (-1) or down (+1) among `fields` (in their order).
 * A free number between the new neighbours moves only this field; otherwise it swaps with its neighbour.
 */
export function movePlan(fields: readonly CustomField[], id: string, step: 1 | -1): Array<{ field: CustomField; position: number }> {
  const index = fields.findIndex((field) => field.id === id);
  const moved = fields[index];
  const neighbour = fields[index + step];
  if (!moved || !neighbour) return [];
  const beyond = fields[index + 2 * step];
  const [low, high] =
    step === -1 ? [beyond?.position ?? 0, neighbour.position] : [neighbour.position, beyond?.position ?? LAST_POSITION + 1];
  if (high - low >= 2) return [{ field: moved, position: low + Math.floor((high - low) / 2) }];
  if (moved.position !== neighbour.position) {
    return [
      { field: moved, position: neighbour.position },
      { field: neighbour, position: moved.position },
    ];
  }
  const position = Math.min(LAST_POSITION, Math.max(1, moved.position + step));
  return position === moved.position ? [{ field: neighbour, position: neighbour.position - step }] : [{ field: moved, position }];
}

// --- values -------------------------------------------------------------------------------------------

/** A value as the form holds it: text for TEXT/NUMBER/DATE, chosen ids for choices, '' | 'yes' | 'no' for YES_NO. */
export type ValueDraft = string | string[];

export function draftOf(field: Pick<EmployeeCustomField, 'field_type' | 'value'>): ValueDraft {
  const value = field.value;
  switch (field.field_type) {
    case 'TEXT':
      return value?.text ?? '';
    case 'NUMBER':
      return value?.number ?? '';
    case 'DATE':
      return value?.date ?? '';
    case 'SINGLE_CHOICE':
    case 'MULTI_CHOICE':
      return value?.option_ids ?? [];
    case 'YES_NO':
      return value?.yes == null ? '' : value.yes ? 'yes' : 'no';
  }
}

export type ValueRead = { ok: true; value: CustomFieldValue | null } | { ok: false; error: string };

/** The draft as the contract's value; null = empty. Errors are i18n keys under `fields.error.*`. */
export function readDraft(field: Pick<EmployeeCustomField, 'field_type' | 'options'>, draft: ValueDraft): ValueRead {
  if (Array.isArray(draft)) {
    const ids = draft.filter((id) => field.options.some((option) => option.id === id));
    if (ids.length === 0) return { ok: true, value: null };
    if (field.field_type === 'SINGLE_CHOICE' && ids.length > 1) return { ok: false, error: 'fields.error.oneChoice' };
    return { ok: true, value: { option_ids: ids } };
  }
  const text = draft.trim();
  if (!text) return { ok: true, value: null };
  switch (field.field_type) {
    case 'TEXT':
      return text.length > TEXT_MAX ? { ok: false, error: 'fields.error.textLong' } : { ok: true, value: { text } };
    case 'NUMBER': {
      const number = readNumber(text);
      return number === null ? { ok: false, error: 'fields.error.number' } : { ok: true, value: { number } };
    }
    case 'DATE':
      return isCivilDate(text) ? { ok: true, value: { date: text } } : { ok: false, error: 'fields.error.date' };
    case 'YES_NO':
      return { ok: true, value: { yes: text === 'yes' } };
    default:
      return { ok: false, error: 'fields.error.refused' };
  }
}

const sameValue = (a: CustomFieldValue | null, b: CustomFieldValue | null) => JSON.stringify(a ?? null) === JSON.stringify(b ?? null);

/** Whether the value as read means the same as the stored one (a number typed as `5.0` is still 5.0, not 5). */
function unchanged(field: EmployeeCustomField, value: CustomFieldValue | null): boolean {
  const before = readDraft(field, draftOf(field));
  return before.ok && sameValue(before.value, value);
}

export interface ValuesPlan {
  /** Only the fields that changed, each with the version that was read. */
  values: CustomFieldValueInput[];
  /** Field id → i18n key. */
  errors: Record<string, string>;
}

/** What to send for the drafts of the fields this person may write; a required field may not become empty. */
export function valuesPlan(items: readonly EmployeeCustomField[], drafts: Readonly<Record<string, ValueDraft>>): ValuesPlan {
  const values: CustomFieldValueInput[] = [];
  const errors: Record<string, string> = {};
  for (const field of items) {
    const draft = drafts[field.field_id];
    if (draft === undefined) continue;
    const read = readDraft(field, draft);
    if (!read.ok) {
      errors[field.field_id] = read.error;
      continue;
    }
    if (unchanged(field, read.value)) continue;
    if (read.value === null && field.required) {
      errors[field.field_id] = 'fields.error.required';
      continue;
    }
    values.push({ field_id: field.field_id, value: read.value, expected_version: field.version });
  }
  return { values, errors };
}

/** Server refusals of `values[i]` → field id → i18n key; `stale` when someone saved in between. */
export function valueRefusals(
  details: ReadonlyArray<{ field: string; code: string }>,
  sent: readonly CustomFieldValueInput[],
): { errors: Record<string, string>; stale: boolean } {
  const errors: Record<string, string> = {};
  let stale = false;
  for (const { field, code } of details) {
    const match = /^values\[(\d+)\]/.exec(field);
    const id = match ? sent[Number(match[1])]?.field_id : undefined;
    if (code === 'STALE_VERSION') stale = true;
    else if (id) errors[id] = code === 'REQUIRED' ? 'fields.error.required' : code === 'NOT_FOUND' ? 'fields.error.gone' : 'fields.error.refused';
  }
  return { errors, stale };
}

// --- values of a person being added (D3, q577-2) -------------------------------------------------------

/** A defined field as the empty value of a person not saved yet (version 0 = never set). */
export function blankValueOf(field: CustomField): EmployeeCustomField {
  const { id, field_type, category, label_ar, label_en, required, position, options } = field;
  return { field_id: id, field_type, category, label_ar, label_en, required, position, options, value: null, version: 0 };
}

export interface NewEmployeeFields {
  /** The fields the add-employee form asks, in their order. */
  asked: EmployeeCustomField[];
  /** Required fields this person may not fill (PERSONAL without the right): someone else fills them in the file. */
  leftToOthers: CustomField[];
}

/** Which of the company's fields the add-employee form asks this person. */
export function newEmployeeFields(fields: readonly CustomField[], can: Can): NewEmployeeFields {
  const live = fields.filter((field) => !field.archived).sort((a, b) => a.position - b.position);
  return {
    asked: live.filter((field) => mayWriteValues(field.category, can)).map(blankValueOf),
    leftToOthers: live.filter((field) => field.required && !mayWriteValues(field.category, can)),
  };
}

/**
 * The values to save right after the employee is created: like `valuesPlan`, and a required field must be
 * filled now (the server does not ask it at creation yet: T-0241).
 */
export function creationPlan(items: readonly EmployeeCustomField[], drafts: Readonly<Record<string, ValueDraft>>): ValuesPlan {
  const plan = valuesPlan(items, drafts);
  for (const field of items) {
    if (!field.required || plan.errors[field.field_id]) continue;
    const read = readDraft(field, drafts[field.field_id] ?? draftOf(field));
    if (read.ok && read.value === null) plan.errors[field.field_id] = 'fields.error.required';
  }
  return plan;
}

// --- showing a value ----------------------------------------------------------------------------------

export interface ValueWords {
  yes: string;
  no: string;
  /** The label of a choice in the reader's language. */
  option: (option: CustomFieldOption) => string;
  date: (civil: string) => string;
  /** `، ` or `, `. */
  join: string;
}

/** A value as words; null = empty (the screen says "not recorded"). */
export function valueText(field: Pick<EmployeeCustomField, 'field_type' | 'options'>, value: CustomFieldValue | null | undefined, words: ValueWords): string | null {
  if (!value) return null;
  switch (field.field_type) {
    case 'TEXT':
      return value.text ?? null;
    case 'NUMBER':
      return value.number ?? null;
    case 'DATE':
      return value.date ? words.date(value.date) : null;
    case 'SINGLE_CHOICE':
    case 'MULTI_CHOICE': {
      const labels = (value.option_ids ?? []).flatMap((id) => {
        const option = field.options.find((one) => one.id === id);
        return option ? [words.option(option)] : [];
      });
      return labels.length > 0 ? labels.join(words.join) : null;
    }
    case 'YES_NO':
      return value.yes == null ? null : value.yes ? words.yes : words.no;
  }
}

// --- list columns ---------------------------------------------------------------------------------------

export type FieldColumn = `field:${string}`;
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

export const fieldColumn = (id: string): FieldColumn => `field:${id}`;
export const isFieldColumn = (column: unknown): column is FieldColumn =>
  typeof column === 'string' && column.startsWith('field:') && UUID.test(column.slice('field:'.length));
export const fieldIdOf = (column: FieldColumn) => column.slice('field:'.length);

/** The fields a reader can choose as columns and conditions: not archived, and readable by him. */
export const listedFields = (fields: readonly CustomField[], can: Can) => fields.filter((field) => !field.archived && mayRead(field.category, can));

/**
 * The columns as the list can show them: field columns past the first `COLUMNS_MAX` are left out (the server
 * is asked for 20 at most, q577-1), so a column is never shown empty for that reason.
 */
export function capFieldColumns<C extends string>(columns: readonly C[], offered: readonly string[]): C[] {
  let fieldsSeen = 0;
  return columns.filter((column) => !isFieldColumn(column) || !offered.includes(column) || ++fieldsSeen <= COLUMNS_MAX);
}

/** `custom_columns` of the list and the file: the shown field columns in their order, at most `COLUMNS_MAX`. */
export function customColumnsParam(columns: readonly string[], offered: readonly string[]): string {
  return columns
    .filter((column): column is FieldColumn => isFieldColumn(column) && offered.includes(column))
    .slice(0, COLUMNS_MAX)
    .map(fieldIdOf)
    .join(',');
}

// --- list conditions ------------------------------------------------------------------------------------

export function testsOf(type: CustomFieldType): readonly CustomFieldTest[] {
  switch (type) {
    case 'TEXT':
      return ['CONTAINS', 'SET', 'NOT_SET'];
    case 'NUMBER':
    case 'DATE':
      return ['BETWEEN', 'SET', 'NOT_SET'];
    case 'SINGLE_CHOICE':
    case 'MULTI_CHOICE':
      return ['ANY_OF', 'SET', 'NOT_SET'];
    case 'YES_NO':
      return ['IS', 'SET', 'NOT_SET'];
  }
}

/** One condition while it is being written. */
export interface ConditionDraft {
  key: string;
  field_id: string;
  test: CustomFieldTest;
  text: string;
  from: string;
  to: string;
  option_ids: string[];
  yes: '' | 'yes' | 'no';
}

let conditionKeys = 0;
export function newCondition(field: CustomField): ConditionDraft {
  return { key: `c-${++conditionKeys}`, field_id: field.id, test: testsOf(field.field_type)[0]!, text: '', from: '', to: '', option_ids: [], yes: '' };
}

export function conditionDraft(condition: CustomFieldCondition): ConditionDraft {
  return {
    key: `c-${++conditionKeys}`,
    field_id: condition.field_id,
    test: condition.test,
    text: condition.text ?? '',
    from: condition.number_from ?? condition.date_from ?? '',
    to: condition.number_to ?? condition.date_to ?? '',
    option_ids: condition.option_ids ?? [],
    yes: condition.yes == null ? '' : condition.yes ? 'yes' : 'no',
  };
}

export type ConditionRead = { ok: true; condition: CustomFieldCondition } | { ok: false; error: string };

/** The draft as the contract's condition, or why it cannot be asked yet (i18n key under `fields.error.*`). */
export function readCondition(draft: ConditionDraft, field: CustomField | undefined): ConditionRead {
  if (!field) return { ok: false, error: 'fields.error.gone' };
  if (!testsOf(field.field_type).includes(draft.test)) return { ok: false, error: 'fields.error.refused' };
  const base = { field_id: field.id, test: draft.test };
  switch (draft.test) {
    case 'SET':
    case 'NOT_SET':
      return { ok: true, condition: base };
    case 'CONTAINS': {
      const text = draft.text.trim();
      if (!text) return { ok: false, error: 'fields.error.containsEmpty' };
      return text.length > CONTAINS_MAX ? { ok: false, error: 'fields.error.containsLong' } : { ok: true, condition: { ...base, text } };
    }
    case 'BETWEEN': {
      if (!draft.from.trim() && !draft.to.trim()) return { ok: false, error: 'fields.error.rangeEmpty' };
      if (field.field_type === 'NUMBER') {
        const from = draft.from.trim() ? readNumber(draft.from) : null;
        const to = draft.to.trim() ? readNumber(draft.to) : null;
        if ((draft.from.trim() && from === null) || (draft.to.trim() && to === null)) return { ok: false, error: 'fields.error.number' };
        if (from !== null && to !== null && Number(from) > Number(to)) return { ok: false, error: 'fields.error.reversed' };
        return { ok: true, condition: { ...base, number_from: from, number_to: to } };
      }
      const from = draft.from.trim() || null;
      const to = draft.to.trim() || null;
      if ((from && !isCivilDate(from)) || (to && !isCivilDate(to))) return { ok: false, error: 'fields.error.date' };
      if (from && to && from > to) return { ok: false, error: 'fields.error.reversed' };
      return { ok: true, condition: { ...base, date_from: from, date_to: to } };
    }
    case 'ANY_OF': {
      const ids = draft.option_ids.filter((id) => field.options.some((option) => option.id === id));
      return ids.length === 0 ? { ok: false, error: 'fields.error.noChoice' } : { ok: true, condition: { ...base, option_ids: ids } };
    }
    case 'IS':
      return draft.yes ? { ok: true, condition: { ...base, yes: draft.yes === 'yes' } } : { ok: false, error: 'fields.error.noChoice' };
  }
}

const TESTS: readonly CustomFieldTest[] = ['CONTAINS', 'BETWEEN', 'ANY_OF', 'IS', 'SET', 'NOT_SET'];

/** `custom_filters` from an address: only well-formed conditions are kept (the server checks the rest). */
export function conditionsFromText(text: string): CustomFieldCondition[] {
  if (!text) return [];
  try {
    const parsed: unknown = JSON.parse(text);
    if (!Array.isArray(parsed)) return [];
    return parsed
      .filter(
        (item): item is CustomFieldCondition =>
          !!item &&
          typeof item === 'object' &&
          UUID.test(String((item as { field_id?: unknown }).field_id)) &&
          TESTS.includes((item as { test?: CustomFieldTest }).test!),
      )
      .slice(0, CONDITIONS_MAX);
  } catch {
    return [];
  }
}

/** The conditions as the `custom_filters` text; '' = none. Empty members are left out. */
export function conditionsText(conditions: readonly CustomFieldCondition[]): string {
  if (conditions.length === 0) return '';
  const compact = conditions.map((condition) =>
    Object.fromEntries(Object.entries(condition).filter(([, value]) => value !== null && value !== undefined && value !== '')),
  );
  return JSON.stringify(compact);
}

/**
 * Why the list refused the company fields it was asked with: `personal` = a 403 while a field was asked
 * (only a personal field can cause it: the list itself was open before), `field` = a condition or column
 * the server does not accept (a field archived or deleted meanwhile). null = another failure.
 */
export function refusedListFields(
  failure: { kind: string; details: ReadonlyArray<{ field: string; code: string }> },
  askedFields: boolean,
): 'personal' | 'field' | null {
  if (!askedFields) return null;
  if (failure.kind === 'denied') return 'personal';
  return failure.details.some(({ field }) => field.startsWith('custom_filters') || field.startsWith('custom_columns')) ? 'field' : null;
}
