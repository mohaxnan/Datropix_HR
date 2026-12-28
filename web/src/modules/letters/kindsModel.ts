import { BODY_MAX, TITLE_MAX, isGenderSwitch, placeholderTokens, unknownPlaceholders } from './lettersModel';
import {
  type AnswerField,
  type AnswerType,
  type DateStyle,
  LETTER_LANGUAGES,
  type LetterKind,
  type LetterKindInput,
  type LetterKindPatch,
  type LetterLanguage,
  type LetterPlaceholder,
  type Placeholder,
  type PlaceholderClass,
  type TemplateText,
} from './lettersTypes';

/** Server limits (T-0176 S1 `kinds.rs`). */
export const NAME_MAX = 120;
export const EDGE_MAX = 500;
export const QUESTIONS_MAX = 5;
export const OPTIONS_MAX = 20;
const OPTION_MAX = 100;
export const CODE_PREFIX = 'co_';
const CODE_SLUG_MAX = 27;
const KEY_MAX = 31;

export const DATE_STYLES: readonly DateStyle[] = ['COMPANY', 'GREGORIAN', 'HIJRI', 'BOTH'];
export const ANSWER_TYPES: readonly AnswerType[] = ['TEXT', 'DATE', 'CHOICE'];
const CLASS_ORDER: readonly PlaceholderClass[] = ['EMPLOYEE', 'PAY', 'ID', 'PERSONAL', 'COMPANY', 'LETTER', 'REQUEST'];

/** The classes that limit who besides the employee may open a letter. */
export const PROTECTED_CLASSES: readonly PlaceholderClass[] = ['PAY', 'ID', 'PERSONAL'];

/** Server field path (`name_ar`, `answer_fields[0].key`, `templates.ar.body` …) → text key under `letters:`. */
export type FormErrors = Readonly<Record<string, string>>;

const lower = (language: LetterLanguage) => (language === 'AR' ? 'ar' : 'en');
export const wordingPath = (language: LetterLanguage) => `templates.${lower(language)}.`;

// --- fields of a wording -------------------------------------------------------------------------

/** A field the editor knows. `date`: the forms `.gregorian` and `.hijri` exist too. */
export interface WordingField {
  key: string;
  cls: PlaceholderClass;
  date: boolean;
  name_ar: string;
  name_en: string;
}

/** The fields of a company kind: the catalog, then its own questions (also those not saved yet). */
export function companyFields(catalog: readonly LetterPlaceholder[], questions: readonly AnswerField[]): WordingField[] {
  return [
    ...catalog.map((item) => ({ key: item.key, cls: item.class, date: item.date, name_ar: item.description_ar, name_en: item.description_en })),
    ...questions.map((question) => ({ key: `request.${question.key}`, cls: 'REQUEST' as const, date: false, name_ar: question.label_ar, name_en: question.label_en })),
  ];
}

/** The fields of a built-in letter: only the keys its own save accepts, named and classed by the catalog, no date forms. */
export function builtinFields(accepted: readonly Placeholder[], catalog: readonly LetterPlaceholder[]): WordingField[] {
  const keys = new Set(accepted.map((item) => item.key));
  return companyFields(catalog, [])
    .filter((field) => keys.has(field.key))
    .map((field) => ({ ...field, date: false }));
}

/** Every key the server accepts for these fields. */
export function knownKeys(fields: readonly WordingField[]): string[] {
  return fields.flatMap((field) => (field.date ? [field.key, `${field.key}.gregorian`, `${field.key}.hijri`] : [field.key]));
}

/** The fields by class, in a fixed order, without the classes the reader may not see. */
export function fieldGroups(fields: readonly WordingField[], maySee: (cls: PlaceholderClass) => boolean) {
  return CLASS_ORDER.filter(maySee)
    .map((cls) => ({ cls, fields: fields.filter((field) => field.cls === cls) }))
    .filter((group) => group.fields.length > 0);
}

/** The protected classes `text` prints. */
export function protectedIn(text: string, fields: readonly WordingField[]): PlaceholderClass[] {
  const tokens = placeholderTokens(text).filter((key) => !isGenderSwitch(key));
  const found = new Set(fields.filter((field) => knownKeys([field]).some((key) => tokens.includes(key))).map((field) => field.cls));
  return PROTECTED_CLASSES.filter((cls) => found.has(cls));
}

export type WordingPart = 'title' | 'header' | 'body' | 'footer';
export type Wording = Record<WordingPart, string>;
export const EMPTY_WORDING: Wording = { title: '', header: '', body: '', footer: '' };
export const PART_MAX: Record<WordingPart, number> = { title: TITLE_MAX, header: EDGE_MAX, body: BODY_MAX, footer: EDGE_MAX };
const PARTS: readonly WordingPart[] = ['title', 'header', 'body', 'footer'];

export function validateWording(wording: Wording, known: readonly string[], path = ''): FormErrors {
  const errors: Record<string, string> = {};
  for (const part of PARTS) {
    const text = wording[part].trim();
    if (!text && (part === 'title' || part === 'body')) errors[path + part] = 'refusal.required';
    else if (text.length > PART_MAX[part]) errors[path + part] = 'refusal.tooLong';
    else if (unknownPlaceholders(text, known).length > 0) errors[path + part] = 'refusal.unknown';
  }
  return errors;
}

export function toTemplateText(wording: Wording): TemplateText {
  return { title: wording.title.trim(), body: wording.body.trim(), header: wording.header.trim(), footer: wording.footer.trim() };
}

// --- the kind form -------------------------------------------------------------------------------

export interface QuestionForm {
  /** Local list key. */
  id: number;
  key: string;
  /** The key follows the English question until someone types it; a saved one never changes (the text uses it). */
  keyState: 'auto' | 'typed' | 'saved';
  label_ar: string;
  label_en: string;
  type: AnswerType;
  /** One choice per line. */
  options: string;
  required: boolean;
}

export interface KindForm {
  code: string;
  codeTyped: boolean;
  name_ar: string;
  name_en: string;
  self_service: boolean;
  needs_addressee: boolean;
  needs_purpose: boolean;
  date_style: DateStyle;
  questions: QuestionForm[];
  wording: Record<LetterLanguage, Wording>;
}

/** Lower-case English letters and digits joined by `_`, at most `max` characters. */
export function slug(text: string, max: number): string {
  return text
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '_')
    .slice(0, max)
    .replace(/^_+|_+$/g, '');
}

export const codeFromName = (name: string) => CODE_PREFIX + slug(name, CODE_SLUG_MAX);
/** A key starts with a letter: leading digits are dropped. */
export const keyFromLabel = (label: string) => slug(label.replace(/^[^a-z]+/i, ''), KEY_MAX);

let nextQuestionId = 0;
export function newQuestion(): QuestionForm {
  return { id: ++nextQuestionId, key: '', keyState: 'auto', label_ar: '', label_en: '', type: 'TEXT', options: '', required: true };
}

export function kindForm(kind: LetterKind | null): KindForm {
  return {
    code: kind?.code ?? CODE_PREFIX,
    codeTyped: false,
    name_ar: kind?.name_ar ?? '',
    name_en: kind?.name_en ?? '',
    self_service: kind?.self_service ?? true,
    needs_addressee: kind?.needs_addressee ?? false,
    needs_purpose: kind?.needs_purpose ?? false,
    date_style: kind?.date_style ?? 'COMPANY',
    questions: (kind?.answer_fields ?? []).map((field) => ({
      id: ++nextQuestionId,
      key: field.key,
      keyState: 'saved',
      label_ar: field.label_ar,
      label_en: field.label_en,
      type: field.type,
      options: (field.options ?? []).join('\n'),
      required: field.required,
    })),
    wording: { AR: { ...EMPTY_WORDING }, EN: { ...EMPTY_WORDING } },
  };
}

function optionsOf(question: QuestionForm): string[] {
  if (question.type !== 'CHOICE') return [];
  return question.options.split('\n').flatMap((line) => (line.trim() ? [line.trim()] : []));
}

export function toAnswerFields(questions: readonly QuestionForm[]): AnswerField[] {
  return questions.map((question) => ({
    key: question.key,
    label_ar: question.label_ar.trim(),
    label_en: question.label_en.trim(),
    type: question.type,
    options: optionsOf(question),
    required: question.required,
  }));
}

function checkName(errors: Record<string, string>, path: string, value: string) {
  const text = value.trim();
  if (!text) errors[path] = 'refusal.required';
  else if (text.length > NAME_MAX) errors[path] = 'refusal.tooLong';
}

export function validateQuestions(questions: readonly QuestionForm[]): FormErrors {
  const errors: Record<string, string> = {};
  questions.forEach((question, i) => {
    const at = `answer_fields[${i}].`;
    checkName(errors, `${at}label_ar`, question.label_ar);
    checkName(errors, `${at}label_en`, question.label_en);
    if (!/^[a-z][a-z0-9_]{0,30}$/.test(question.key)) errors[`${at}key`] = 'refusal.key';
    else if (questions.slice(0, i).some((other) => other.key === question.key)) errors[`${at}key`] = 'refusal.duplicateKey';
    const options = optionsOf(question);
    if (question.type === 'CHOICE' && (options.length < 1 || options.length > OPTIONS_MAX || options.some((option) => option.length > OPTION_MAX))) {
      errors[`${at}options`] = 'refusal.options';
    }
  });
  return errors;
}

/** Client check before sending (the server checks again), keyed by the server's own field paths. */
export function validateKind(form: KindForm, kind: LetterKind | null, catalog: readonly LetterPlaceholder[]): FormErrors {
  if (kind?.origin === 'BUILTIN') return {};
  const errors: Record<string, string> = {};
  checkName(errors, 'name_ar', form.name_ar);
  checkName(errors, 'name_en', form.name_en);
  Object.assign(errors, validateQuestions(form.questions));
  if (!kind) {
    if (!/^co_[a-z0-9_]{1,27}$/.test(form.code)) errors.code = 'refusal.code';
    const known = knownKeys(companyFields(catalog, toAnswerFields(form.questions)));
    for (const language of LETTER_LANGUAGES) Object.assign(errors, validateWording(form.wording[language], known, wordingPath(language)));
  }
  return errors;
}

export function kindInput(form: KindForm): LetterKindInput {
  return {
    code: form.code,
    name_ar: form.name_ar.trim(),
    name_en: form.name_en.trim(),
    self_service: form.self_service,
    needs_addressee: form.needs_addressee,
    needs_purpose: form.needs_purpose,
    answer_fields: toAnswerFields(form.questions),
    date_style: form.date_style,
    templates: { ar: toTemplateText(form.wording.AR), en: toTemplateText(form.wording.EN) },
  };
}

/**
 * Only what changed. `audience` is never sent, so a limit set elsewhere stays; the fixed parts of a
 * built-in letter are never sent either (the server refuses them with BUILTIN).
 */
export function kindPatch(kind: LetterKind, form: KindForm): LetterKindPatch {
  const next = kindInput(form);
  const patch: LetterKindPatch = {};
  if (next.self_service !== kind.self_service) patch.self_service = next.self_service;
  if (next.needs_addressee !== kind.needs_addressee) patch.needs_addressee = next.needs_addressee;
  if (next.needs_purpose !== kind.needs_purpose) patch.needs_purpose = next.needs_purpose;
  if (kind.origin === 'BUILTIN') return patch;
  if (next.name_ar !== kind.name_ar) patch.name_ar = next.name_ar;
  if (next.name_en !== kind.name_en) patch.name_en = next.name_en;
  if (next.date_style !== kind.date_style) patch.date_style = next.date_style;
  if (JSON.stringify(next.answer_fields) !== JSON.stringify(toAnswerFields(kindForm(kind).questions))) patch.answer_fields = next.answer_fields;
  return patch;
}

// --- server refusals -----------------------------------------------------------------------------

/** One refusal of the server (`field` + `code`) as a text key. */
function refusalKey(field: string, code: string): string {
  const part = field.split('.').pop() ?? field;
  switch (code) {
    case 'UNKNOWN_PLACEHOLDER':
      return 'refusal.unknown';
    case 'DUPLICATE':
      return field === 'code' ? 'refusal.duplicateCode' : 'refusal.duplicateKey';
    case 'IN_USE':
      return 'refusal.inUse';
    case 'TOO_MANY':
      return 'refusal.tooMany';
    case 'BUILTIN':
      return 'refusal.builtin';
    case 'OUT_OF_RANGE':
      return 'refusal.tooLong';
    case 'INVALID':
      if (field === 'code') return 'refusal.code';
      if (part === 'key') return 'refusal.key';
      if (part === 'options') return 'refusal.options';
      return 'refusal.invalid';
    default:
      return 'refusal.invalid';
  }
}

/** The refusals that belong to a field `shows` names; empty = the general failure message is the right one. */
export function refusals(details: ReadonlyArray<{ field: string; code: string }>, shows: (field: string) => boolean, path = ''): FormErrors {
  return Object.fromEntries(details.filter((detail) => shows(path + detail.field)).map((detail) => [path + detail.field, refusalKey(detail.field, detail.code)]));
}

/** The longest text the field at `path` takes (for "the limit is …"). */
export function maxOf(path: string): number {
  const part = path.split('.').pop() ?? path;
  if (part === 'options') return OPTIONS_MAX;
  return part in PART_MAX ? PART_MAX[part as WordingPart] : NAME_MAX;
}
