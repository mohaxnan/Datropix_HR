import { daysBetween } from '@datropix/date-utils';
import { type UnsentFiles, noUnsentFiles, unsentIds, unsentProblem } from '@/components/attachments';
import { toLatinDigits } from '@/lib/digits';
import { readUnits } from '@/lib/numbers';
import type { Chain, FieldType, FormField, PublishIssue, ShowIf } from '../approvalsTypes';

/**
 * The request designer's pure rules (spec 10 §3.2, §6): field drafts in the field editor, the answers of a
 * generated request form, and how answers read back. They mirror the server (T-0147 contract `FormField`):
 * the server checks everything again and its `fields[i].…` / `answers.{key}` errors map back to the inputs.
 */

export const MAX_FIELDS = 30;
export const LABEL_MAX = 100;
export const HELP_MAX = 200;
export const DESCRIPTION_MAX = 300;
export const OPTIONS_MIN = 2;
export const OPTIONS_MAX = 30;
export const SHORT_TEXT_MAX = 200;
export const LONG_TEXT_MAX = 2000;
/** Files of one request, all its file fields together (T-0208). */
export const FORM_FILES_MAX = 10;

const REQUIRED = 'approvals:form.required';
const TOO_LONG = 'approvals:form.tooLong';
const INVALID = 'approvals:form.invalid';

/** Field types whose answers become condition facts (`request.{key}`) — the ⓒ badge. */
export const CONDITION_TYPES: ReadonlySet<FieldType> = new Set(['NUMBER', 'AMOUNT', 'DATE', 'DATE_RANGE', 'SINGLE_CHOICE', 'YES_NO']);
/** Field types another field may depend on («يظهر فقط إذا»). */
export const TRIGGER_TYPES: ReadonlySet<FieldType> = new Set(['SINGLE_CHOICE', 'YES_NO']);
const CHOICE_TYPES: ReadonlySet<FieldType> = new Set(['SINGLE_CHOICE', 'MULTI_CHOICE']);

// ---------------------------------------------------------------------------------------------
// Numbers: NUMBER answers are integers in units of 10^-decimals, AMOUNT answers integers in halalas.

/** "1,250.5" / "١٢٥٠٫٥" → 125050 with 2 decimals; null when it is not a number with at most `decimals` places. */
export const parseDecimal = (text: string, decimals: number): number | null => readUnits(text, { decimals, digits: 13, signed: true });

/** How such a number is written, for a value that cannot be read (i18n key). */
export const numberProblem = (type: FieldType, decimals: number) =>
  type === 'AMOUNT' ? 'approvals:rd.answer.amount' : decimals > 0 ? 'approvals:rd.answer.number' : 'approvals:rd.answer.whole';

/** 125050 with 2 decimals → "1250.50" (for an input); `grouped` → "1,250.50". */
export function formatUnits(units: number, decimals: number, grouped = false): string {
  const value = units / 10 ** decimals;
  return grouped
    ? value.toLocaleString('en-US', { minimumFractionDigits: decimals, maximumFractionDigits: decimals })
    : value.toFixed(decimals);
}

const unitDecimals = (field: Pick<FormField, 'field_type' | 'decimals'>) =>
  field.field_type === 'AMOUNT' ? 2 : field.field_type === 'NUMBER' ? (field.decimals ?? 0) : 0;

function intIn(text: string, min: number, max: number): number | null {
  const latin = toLatinDigits(text.trim());
  if (!/^-?[0-9]{1,6}$/.test(latin)) return null;
  const value = Number(latin);
  return value >= min && value <= max ? value : null;
}

// ---------------------------------------------------------------------------------------------
// Field drafts (the field editor drawer).

export interface OptionDraft {
  code: string | null;
  label_ar: string;
  label_en: string;
}

export interface FieldDraft {
  key: string | null;
  field_type: FieldType;
  label_ar: string;
  label_en: string;
  help_ar: string;
  help_en: string;
  required: boolean;
  max_length: string;
  /** Short and long text: whoever does a follow-up task for the request may read the answer (T-0230). */
  show_in_tasks: boolean;
  min: string;
  max: string;
  decimals: string;
  min_days_from_today: string;
  max_days_from_today: string;
  max_days: string;
  options: OptionDraft[];
  min_picks: string;
  max_picks: string;
  max_files: string;
  display: 'LIST' | 'RADIO';
  default_yes: '' | 'yes' | 'no';
  employee_scope: 'ANYONE' | 'TEAM' | 'SAME_UNIT';
  /** Key of the earlier field this one depends on ('' = always shown). */
  show_if_key: string;
  /** Option code, or 'yes' / 'no' for a YES_NO trigger. */
  show_if_value: string;
}

export type FieldDraftErrors = Partial<
  Record<
    | 'label_ar'
    | 'label_en'
    | 'help_ar'
    | 'help_en'
    | 'max_length'
    | 'min'
    | 'max'
    | 'decimals'
    | 'min_days_from_today'
    | 'max_days_from_today'
    | 'max_days'
    | 'options'
    | 'min_picks'
    | 'max_picks'
    | 'max_files'
    | 'show_if',
    string
  >
> & { optionRows?: Array<{ label_ar?: string; label_en?: string }> };

export function newFieldDraft(field_type: FieldType): FieldDraft {
  return {
    key: null,
    field_type,
    label_ar: '',
    label_en: '',
    help_ar: '',
    help_en: '',
    required: false,
    max_length: field_type === 'LONG_TEXT' ? '1000' : field_type === 'SHORT_TEXT' ? '100' : '',
    show_in_tasks: false,
    min: '',
    max: '',
    decimals: '0',
    min_days_from_today: '',
    max_days_from_today: '',
    max_days: '',
    options: CHOICE_TYPES.has(field_type)
      ? [
          { code: null, label_ar: '', label_en: '' },
          { code: null, label_ar: '', label_en: '' },
        ]
      : [],
    min_picks: '',
    max_picks: '',
    max_files: '1',
    display: 'LIST',
    default_yes: '',
    employee_scope: 'ANYONE',
    show_if_key: '',
    show_if_value: '',
  };
}

const text = (value: number | null | undefined) => (value === null || value === undefined ? '' : String(value));

export function fieldDraft(field: FormField): FieldDraft {
  const decimals = unitDecimals(field);
  const bound = (value: number | null | undefined) =>
    value === null || value === undefined ? '' : formatUnits(value, decimals);
  return {
    ...newFieldDraft(field.field_type),
    key: field.key ?? null,
    label_ar: field.label_ar,
    label_en: field.label_en,
    help_ar: field.help_ar ?? '',
    help_en: field.help_en ?? '',
    required: !!field.required,
    max_length: text(field.max_length),
    show_in_tasks: field.show_in_tasks === true,
    min: bound(field.min),
    max: bound(field.max),
    decimals: text(field.decimals ?? 0),
    min_days_from_today: text(field.min_days_from_today),
    max_days_from_today: text(field.max_days_from_today),
    max_days: text(field.max_days),
    options: (field.options ?? []).map((option) => ({ code: option.code ?? null, label_ar: option.label_ar, label_en: option.label_en })),
    min_picks: text(field.min_picks),
    max_picks: text(field.max_picks),
    max_files: text(field.max_files ?? 1),
    display: field.display === 'RADIO' ? 'RADIO' : 'LIST',
    default_yes: field.default_yes === true ? 'yes' : field.default_yes === false ? 'no' : '',
    employee_scope: field.employee_scope ?? 'ANYONE',
    show_if_key: field.show_if?.field_key ?? '',
    show_if_value: field.show_if
      ? field.show_if.option_code
        ? field.show_if.option_code
        : field.show_if.yes === false
          ? 'no'
          : 'yes'
      : '',
  };
}

function labelError(value: string, max: number, required = true): string | undefined {
  const trimmed = value.trim();
  if (!trimmed) return required ? REQUIRED : undefined;
  return trimmed.length > max ? TOO_LONG : undefined;
}

/**
 * Field draft → API field (null when invalid) and errors. `earlier` = the fields above it (for «يظهر فقط إذا»),
 * `filesElsewhere` = how many files the other file fields of the form may take.
 */
export function validateFieldDraft(
  draft: FieldDraft,
  earlier: readonly FormField[],
  filesElsewhere = 0,
): { errors: FieldDraftErrors; field: FormField | null } {
  const errors: FieldDraftErrors = {};
  const set = (key: keyof FieldDraftErrors, message: string | undefined) => {
    if (message) (errors as Record<string, string>)[key] = message;
  };
  set('label_ar', labelError(draft.label_ar, LABEL_MAX));
  set('label_en', labelError(draft.label_en, LABEL_MAX));
  set('help_ar', labelError(draft.help_ar, HELP_MAX, false));
  set('help_en', labelError(draft.help_en, HELP_MAX, false));

  const type = draft.field_type;
  const field: FormField = {
    key: draft.key,
    field_type: type,
    label_ar: draft.label_ar.trim(),
    label_en: draft.label_en.trim(),
    help_ar: draft.help_ar.trim() || null,
    help_en: draft.help_en.trim() || null,
    required: draft.required,
  };

  if (type === 'SHORT_TEXT' || type === 'LONG_TEXT') {
    const limit = type === 'SHORT_TEXT' ? SHORT_TEXT_MAX : LONG_TEXT_MAX;
    const value = draft.max_length.trim() ? intIn(draft.max_length, 1, limit) : type === 'SHORT_TEXT' ? 100 : 1000;
    if (value === null) set('max_length', 'approvals:rd.field.err.max_length');
    else field.max_length = value;
    if (draft.show_in_tasks) field.show_in_tasks = true;
  }
  if (type === 'NUMBER' || type === 'AMOUNT') {
    const decimals = type === 'AMOUNT' ? 2 : intIn(draft.decimals || '0', 0, 2);
    if (decimals === null) set('decimals', INVALID);
    else {
      if (type === 'NUMBER') field.decimals = decimals;
      const min = draft.min.trim() ? parseDecimal(draft.min, decimals) : null;
      const max = draft.max.trim() ? parseDecimal(draft.max, decimals) : null;
      if (draft.min.trim() && min === null) set('min', numberProblem(type, decimals));
      if (draft.max.trim() && max === null) set('max', numberProblem(type, decimals));
      if (min !== null && max !== null && max < min) set('max', 'approvals:rd.field.err.max_below_min');
      field.min = min;
      field.max = max;
    }
  }
  if (type === 'DATE') {
    const min = draft.min_days_from_today.trim() ? intIn(draft.min_days_from_today, -3650, 3650) : null;
    const max = draft.max_days_from_today.trim() ? intIn(draft.max_days_from_today, -3650, 3650) : null;
    if (draft.min_days_from_today.trim() && min === null) set('min_days_from_today', 'approvals:rd.field.err.number');
    if (draft.max_days_from_today.trim() && max === null) set('max_days_from_today', 'approvals:rd.field.err.number');
    if (min !== null && max !== null && max < min) set('max_days_from_today', 'approvals:rd.field.err.max_below_min');
    field.min_days_from_today = min;
    field.max_days_from_today = max;
  }
  if (type === 'DATE_RANGE') {
    const maxDays = draft.max_days.trim() ? intIn(draft.max_days, 1, 366) : null;
    if (draft.max_days.trim() && maxDays === null) set('max_days', 'approvals:rd.field.err.max_days');
    field.max_days = maxDays;
  }
  if (CHOICE_TYPES.has(type)) {
    const rows = draft.options.map((option) => ({
      label_ar: labelError(option.label_ar, LABEL_MAX),
      label_en: labelError(option.label_en, LABEL_MAX),
    }));
    if (rows.some((row) => row.label_ar || row.label_en)) errors.optionRows = rows;
    if (draft.options.length < OPTIONS_MIN) set('options', 'approvals:rd.publish.err.options');
    if (draft.options.length > OPTIONS_MAX) set('options', 'approvals:rd.field.err.options_max');
    field.options = draft.options.map((option) => ({
      code: option.code,
      label_ar: option.label_ar.trim(),
      label_en: option.label_en.trim(),
    }));
    if (type === 'SINGLE_CHOICE') field.display = draft.display;
    if (type === 'MULTI_CHOICE') {
      const minPicks = draft.min_picks.trim() ? intIn(draft.min_picks, 0, OPTIONS_MAX) : null;
      const maxPicks = draft.max_picks.trim() ? intIn(draft.max_picks, 1, OPTIONS_MAX) : null;
      if (draft.min_picks.trim() && minPicks === null) set('min_picks', 'approvals:rd.field.err.number');
      if (draft.max_picks.trim() && maxPicks === null) set('max_picks', 'approvals:rd.field.err.number');
      if (minPicks !== null && maxPicks !== null && maxPicks < minPicks) set('max_picks', 'approvals:rd.field.err.max_below_min');
      if (maxPicks !== null && maxPicks > draft.options.length) set('max_picks', 'approvals:rd.field.err.picks_over_options');
      field.min_picks = minPicks;
      field.max_picks = maxPicks;
    }
  }
  if (type === 'YES_NO') field.default_yes = draft.default_yes === '' ? null : draft.default_yes === 'yes';
  if (type === 'EMPLOYEE') field.employee_scope = draft.employee_scope;
  if (type === 'ATTACHMENT') {
    const files = intIn(draft.max_files, 1, FORM_FILES_MAX - filesElsewhere);
    if (files === null) set('max_files', 'approvals:rd.field.err.max_files');
    else field.max_files = files;
  }

  if (draft.show_if_key) {
    const trigger = earlier.find((candidate) => candidate.key === draft.show_if_key);
    if (!trigger || !TRIGGER_TYPES.has(trigger.field_type) || !draft.show_if_value) set('show_if', 'approvals:rd.field.err.show_if');
    else if (trigger.field_type === 'YES_NO') field.show_if = { field_key: trigger.key!, yes: draft.show_if_value === 'yes' };
    else field.show_if = { field_key: trigger.key!, option_code: draft.show_if_value };
  } else {
    field.show_if = null;
  }

  const hasErrors = Object.keys(errors).length > 0;
  return { errors, field: hasErrors ? null : field };
}

/** Earlier fields another field may depend on (saved fields only: a trigger needs its server key). */
export function triggerCandidates(fields: readonly FormField[], index: number): FormField[] {
  return fields.slice(0, index).filter((field) => field.key && TRIGGER_TYPES.has(field.field_type));
}

/** A copy of a field for «نسخ»: no key (the server gives a new one), no stable option codes. */
export function copyField(field: FormField, suffixAr: string, suffixEn: string): FormField {
  return {
    ...field,
    key: null,
    label_ar: `${field.label_ar} ${suffixAr}`.slice(0, LABEL_MAX),
    label_en: `${field.label_en} ${suffixEn}`.slice(0, LABEL_MAX),
    options: field.options?.map((option) => ({ ...option, code: null })),
    show_if: field.show_if ? { ...field.show_if } : null,
  };
}

// ---------------------------------------------------------------------------------------------
// Conditions: which paths use a field (deleting it is blocked, spec 10 §3.2).

function collectFields(node: unknown, into: Set<string>) {
  if (!node || typeof node !== 'object') return;
  const value = node as Record<string, unknown>;
  if (typeof value.field === 'string') into.add(value.field);
  for (const key of ['all', 'any']) {
    if (Array.isArray(value[key])) for (const child of value[key] as unknown[]) collectFields(child, into);
  }
  if (value.not) collectFields(value.not, into);
}

/** Names of the paths whose condition reads `request.{key}`. */
export function chainsUsingField(chains: readonly Chain[], key: string): string[] {
  return chains
    .filter((chain) => {
      const fields = new Set<string>();
      collectFields(chain.condition, fields);
      return fields.has(`request.${key}`);
    })
    .map((chain) => chain.name);
}

// ---------------------------------------------------------------------------------------------
// Answers (the generated request form).

export type DateRangeValue = { from: string; to: string };
/** What a form input holds: text for text / number / amount / date / choice / employee inputs. */
export type AnswerValue = string | string[] | boolean | DateRangeValue | FilesValue | null;
/** A file field: the files sent for it now, and those of a returned request that stay (server ids). */
export interface FilesValue extends UnsentFiles {
  readonly kept: readonly string[];
}
export type FormValues = Record<string, AnswerValue>;
export type AnswerErrors = Record<string, string>;

export function initialValues(fields: readonly FormField[]): FormValues {
  const values: FormValues = {};
  for (const field of fields) {
    if (!field.key) continue;
    if (field.field_type === 'YES_NO') values[field.key] = field.default_yes ?? null;
    else if (field.field_type === 'MULTI_CHOICE') values[field.key] = [];
    else if (field.field_type === 'DATE_RANGE') values[field.key] = { from: '', to: '' };
    else if (field.field_type === 'ATTACHMENT') values[field.key] = { ...noUnsentFiles(), kept: [] };
    else values[field.key] = '';
  }
  return values;
}

/** The file ids of an ATTACHMENT answer; empty for anything else. */
export function fileIds(answer: unknown): string[] {
  return Array.isArray(answer) ? answer.filter((id): id is string => typeof id === 'string') : [];
}

/** Stored answers → form values, to correct a RETURNED request (the inverse of {@link toAnswers}). */
export function valuesFromAnswers(fields: readonly FormField[], answers: Record<string, unknown> | null | undefined): FormValues {
  const values = initialValues(fields);
  if (!answers) return values;
  for (const field of fields) {
    const key = field.key;
    if (!key || !(key in answers)) continue;
    const answer = answers[key];
    switch (field.field_type) {
      case 'NUMBER':
      case 'AMOUNT':
        if (typeof answer === 'number') values[key] = formatUnits(answer, unitDecimals(field));
        break;
      case 'YES_NO':
        if (typeof answer === 'boolean') values[key] = answer;
        break;
      case 'MULTI_CHOICE':
        if (Array.isArray(answer)) values[key] = answer.filter((code): code is string => typeof code === 'string');
        break;
      case 'ATTACHMENT':
        values[key] = { ...(values[key] as FilesValue), kept: fileIds(answer) };
        break;
      case 'DATE_RANGE':
        if (answer && typeof answer === 'object' && !Array.isArray(answer)) {
          const range = answer as { from?: unknown; to?: unknown };
          values[key] = { from: typeof range.from === 'string' ? range.from : '', to: typeof range.to === 'string' ? range.to : '' };
        }
        break;
      default:
        if (typeof answer === 'string') values[key] = answer;
    }
  }
  return values;
}

/** True when the field's «يظهر فقط إذا» rule holds (or it has none). A hidden trigger hides its dependants. */
export function isVisible(field: FormField, fields: readonly FormField[], values: FormValues, depth = 0): boolean {
  const rule: ShowIf | null | undefined = field.show_if;
  if (!rule) return true;
  const trigger = fields.find((candidate) => candidate.key === rule.field_key);
  if (!trigger || depth > MAX_FIELDS || !isVisible(trigger, fields, values, depth + 1)) return false;
  const value = values[rule.field_key];
  if (trigger.field_type === 'YES_NO') return value === (rule.yes ?? true);
  return !!rule.option_code && value === rule.option_code;
}

function isEmpty(value: AnswerValue | undefined): boolean {
  if (value === null || value === undefined || value === '') return true;
  if (Array.isArray(value)) return value.length === 0;
  if (typeof value === 'object') return 'owner' in value ? value.files.length + value.kept.length === 0 : !value.from && !value.to;
  return false;
}

function addDays(civil: string, days: number): string {
  const date = new Date(`${civil}T00:00:00Z`);
  date.setUTCDate(date.getUTCDate() + days);
  return date.toISOString().slice(0, 10);
}

/** The earliest / latest allowed dates of a DATE field, from `today`. */
export function dateBounds(field: FormField, today: string): { min?: string; max?: string } {
  return {
    min: field.min_days_from_today === null || field.min_days_from_today === undefined ? undefined : addDays(today, field.min_days_from_today),
    max: field.max_days_from_today === null || field.max_days_from_today === undefined ? undefined : addDays(today, field.max_days_from_today),
  };
}

const DATE_PATTERN = /^\d{4}-\d{2}-\d{2}$/;

/** The server's word about a file field → the sentence under it. */
const FILE_ERRORS = {
  REQUIRED: 'approvals:rd.answer.files_required',
  OUT_OF_RANGE: 'approvals:rd.answer.files_over_limit',
  NOT_FOUND: 'approvals:rd.answer.files_gone',
  NOT_UPLOADED: 'approvals:rd.answer.files_not_uploaded',
  HARMFUL: 'approvals:rd.answer.files_unusable',
  CHECK_FAILED: 'approvals:rd.answer.files_unusable',
} as const;

/**
 * Form values → the `answers` object (visible, filled fields only) with errors per field key. The same
 * checks as the server (required, length, range, picks, dates); the server's `answers.{key}` errors win.
 */
export function toAnswers(
  fields: readonly FormField[],
  values: FormValues,
  today: string,
): { answers: Record<string, unknown>; errors: AnswerErrors } {
  const answers: Record<string, unknown> = {};
  const errors: AnswerErrors = {};
  for (const field of fields) {
    const key = field.key;
    if (!key || !isVisible(field, fields, values)) continue;
    const value = values[key];
    if (field.field_type === 'ATTACHMENT') {
      const { files, kept } = value as FilesValue;
      const problem = unsentProblem(files);
      const ids = [...kept, ...unsentIds(files)];
      if (problem) errors[key] = `approvals:rd.answer.files_${problem}`;
      else if (ids.length > (field.max_files ?? 1)) errors[key] = FILE_ERRORS.OUT_OF_RANGE;
      else if (ids.length > 0) answers[key] = ids;
      else if (field.required) errors[key] = FILE_ERRORS.REQUIRED;
      continue;
    }
    if (isEmpty(value)) {
      if (field.required) errors[key] = REQUIRED;
      continue;
    }
    switch (field.field_type) {
      case 'SHORT_TEXT':
      case 'LONG_TEXT': {
        const trimmed = String(value).trim();
        if (!trimmed) {
          if (field.required) errors[key] = REQUIRED;
        } else if (trimmed.length > (field.max_length ?? (field.field_type === 'SHORT_TEXT' ? 100 : 1000))) errors[key] = TOO_LONG;
        else answers[key] = trimmed;
        break;
      }
      case 'NUMBER':
      case 'AMOUNT': {
        const units = parseDecimal(String(value), unitDecimals(field));
        if (units === null) errors[key] = numberProblem(field.field_type, unitDecimals(field));
        else if ((field.min !== null && field.min !== undefined && units < field.min) || (field.max !== null && field.max !== undefined && units > field.max)) {
          errors[key] = 'approvals:rd.answer.range';
        } else answers[key] = units;
        break;
      }
      case 'DATE': {
        const date = String(value);
        const bounds = dateBounds(field, today);
        if (!DATE_PATTERN.test(date)) errors[key] = INVALID;
        else if ((bounds.min && date < bounds.min) || (bounds.max && date > bounds.max)) errors[key] = 'approvals:rd.answer.dateRange';
        else answers[key] = date;
        break;
      }
      case 'DATE_RANGE': {
        const range = value as DateRangeValue;
        if (!DATE_PATTERN.test(range.from) || !DATE_PATTERN.test(range.to)) errors[key] = REQUIRED;
        else if (range.to < range.from) errors[key] = 'approvals:rd.answer.endBeforeStart';
        else if (field.max_days && daysBetween(range.from, range.to) + 1 > field.max_days) errors[key] = 'approvals:rd.answer.tooManyDays';
        else answers[key] = { from: range.from, to: range.to };
        break;
      }
      case 'MULTI_CHOICE': {
        const picks = value as string[];
        if (field.min_picks && picks.length < field.min_picks) errors[key] = 'approvals:rd.answer.picks';
        else if (field.max_picks && picks.length > field.max_picks) errors[key] = 'approvals:rd.answer.picks';
        else answers[key] = picks;
        break;
      }
      case 'YES_NO':
        answers[key] = value === true;
        break;
      default:
        answers[key] = value;
    }
  }
  return { answers, errors };
}

/** Server `details` (`answers.f2` + code; a task's answers come under `result`) → errors per field key. `fields` tells the file fields apart. */
export function serverAnswerErrors(
  details: ReadonlyArray<{ field: string; code: string }>,
  root: 'answers' | 'result' = 'answers',
  fields: readonly FormField[] = [],
): AnswerErrors {
  const errors: AnswerErrors = {};
  for (const { field, code } of details) {
    const match = /^(answers|result)\.([a-z0-9_]+)$/.exec(field);
    if (!match || match[1] !== root) continue;
    if (fields.some((one) => one.key === match[2] && one.field_type === 'ATTACHMENT')) {
      errors[match[2]!] = FILE_ERRORS[code as keyof typeof FILE_ERRORS] ?? INVALID;
      continue;
    }
    errors[match[2]!] =
      code === 'REQUIRED'
        ? REQUIRED
        : code === 'TOO_LONG'
          ? TOO_LONG
          : code === 'OUT_OF_RANGE'
            ? 'approvals:rd.answer.range'
            : INVALID;
  }
  return errors;
}

/** The number of days in a period, both ends included (0 when incomplete or reversed). */
export function rangeDays(range: DateRangeValue): number {
  if (!DATE_PATTERN.test(range.from) || !DATE_PATTERN.test(range.to) || range.to < range.from) return 0;
  return daysBetween(range.from, range.to) + 1;
}

// ---------------------------------------------------------------------------------------------
// Server field paths of the form (`fields[2].options`) and publish issues.

/** `fields[2].label_ar` → `{ index: 2, field: 'label_ar' }`. */
export function fieldErrorPath(path: string): { index: number; field: string } | null {
  const match = /^fields\[(\d+)\](?:\.([a-z_]+))?/.exec(path);
  return match ? { index: Number(match[1]), field: match[2] ?? '' } : null;
}

const ISSUE_KEYS: Record<string, string> = {
  NO_FIELDS: 'rd.publish.err.no_fields',
  NO_FALLBACK: 'rd.publish.err.no_fallback',
  CONDITION_FIELD_MISSING: 'rd.publish.err.condition',
  AUDIENCE_EMPTY: 'rd.publish.err.audience',
  NOT_ON_LAST_STEP: 'rd.publish.err.silence_last',
  NOT_ALLOWED_FOR_MONEY: 'rd.publish.err.step_rules',
  NOTHING_TO_PUBLISH: 'rd.publish.err.nothing',
  OPTIONS: 'rd.publish.err.options',
  TOO_FEW_OPTIONS: 'rd.publish.err.options',
  FALLBACK_ONLY: 'rd.publish.warn.fallback_only',
  INACTIVE_PERSON: 'rd.publish.warn.inactive_person',
  FIELD_REMOVED: 'rd.publish.warn.field_removed',
};

/** A publish error / warning → its sentence key (unknown codes get a general sentence, never the raw code alone). */
export function issueKey(issue: PublishIssue, warning: boolean): string {
  return ISSUE_KEYS[issue.code] ?? (warning ? 'rd.publish.warn.other' : 'rd.publish.err.other');
}

/** `chains[<id>].condition` → the chain id; `fields[2]…` → the field index. */
export function issueTarget(path: string): { chainId?: string; fieldIndex?: number } {
  const chain = /^chains\[([^\]]+)\]/.exec(path);
  if (chain) return { chainId: chain[1] };
  const field = fieldErrorPath(path);
  return field ? { fieldIndex: field.index } : {};
}

/** Unsaved fields have no key yet: give them a preview-only one so the preview can show them. */
export function previewFields(fields: readonly FormField[]): FormField[] {
  return fields.map((field, index) => ({ ...field, key: field.key ?? `new${index + 1}` }));
}
