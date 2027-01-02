import type { Schemas } from '@datropix/api-client';

// The formula of a pay item as a list of parts (T-0280 S3, server: `payroll::formula`): what typing does to it, what is
// wrong with it, and how it reads. What may be named comes from the server (`FormulaWords`), never from here.

export type FormulaPart = Schemas['FormulaPart'];
export type FormulaWords = Schemas['FormulaWords'];
export type FormulaProblemCode = Schemas['FormulaProblemCode'];
export type FormulaOperator = Schemas['FormulaOperator'];
export type FormulaFunction = Schemas['FormulaFunction'];
type NameOf = { name_ar: string; name_en: string };

export interface FormulaProblem {
  code: FormulaProblemCode;
  /** The part it is about, from 0; null: the formula as a whole. */
  at: number | null;
  /** CIRCLE: the codes of the items that use each other. */
  items?: readonly string[];
  /** CIRCLE: the name of the pay group it arises in, when that is not the scope of the formula. */
  group?: string;
}

/** What a formula may name, and the item whose formula it is (null: the item is not saved yet). */
export interface Vocabulary {
  words: FormulaWords;
  own: string | null;
  /** Every allowance of the company by code, in use or not: one that is off is named in a stored formula. */
  items: ReadonlyMap<string, NameOf>;
}

// ---- Typing ----

/** Where the work stands: the parts, the place of the cursor between them, and the number (or the name of a function) that is being typed there. */
export interface Draft {
  parts: readonly FormulaPart[];
  at: number;
  typed: string;
}

const SIGNS: Record<string, FormulaPart> = {
  '+': { type: 'OPERATOR', name: 'PLUS' },
  '-': { type: 'OPERATOR', name: 'MINUS' },
  '−': { type: 'OPERATOR', name: 'MINUS' },
  '–': { type: 'OPERATOR', name: 'MINUS' },
  '*': { type: 'OPERATOR', name: 'TIMES' },
  '×': { type: 'OPERATOR', name: 'TIMES' },
  '/': { type: 'OPERATOR', name: 'DIVIDED_BY' },
  '÷': { type: 'OPERATOR', name: 'DIVIDED_BY' },
  '(': { type: 'OPEN' },
  ')': { type: 'CLOSE' },
};

/** What a whole formula takes besides (T-0280 S3n): a function needs a comma between its values, and a condition compares. */
const MORE_SIGNS: Record<string, FormulaPart> = {
  '=': { type: 'OPERATOR', name: 'EQUAL' },
  '<': { type: 'OPERATOR', name: 'LESS' },
  '≤': { type: 'OPERATOR', name: 'LESS_OR_EQUAL' },
  '>': { type: 'OPERATOR', name: 'MORE' },
  '≥': { type: 'OPERATOR', name: 'MORE_OR_EQUAL' },
  ',': { type: 'COMMA' },
  '،': { type: 'COMMA' },
};

/** The signs the list offers, in its order. */
export const OFFERED_SIGNS = (['+', '-', '*', '/', '(', ')'] as const).map((key) => ({ key: key as string, part: SIGNS[key]! }));
/** And those a whole formula offers after them. */
export const OFFERED_MORE_SIGNS = (['=', '<', '≤', '>', '≥', ','] as const).map((key) => ({ key: key as string, part: MORE_SIGNS[key]! }));

/** Every function of the server (`formula::Function`), in the order to offer them. */
export const FUNCTIONS: readonly FormulaFunction[] = ['IF', 'AND', 'OR', 'NOT', 'MIN', 'MAX', 'ROUND', 'ROUNDDOWN', 'ROUNDUP', 'FLOOR', 'CEIL', 'ABS', 'MOD', 'SQRT'];
/** What can be typed in letters. */
const WORDS: ReadonlyMap<string, FormulaPart> = new Map<string, FormulaPart>([
  ...FUNCTIONS.map((name) => [name, { type: 'FUNCTION', name }] as const),
  ['TRUE', { type: 'BOOLEAN', value: true }],
  ['FALSE', { type: 'BOOLEAN', value: false }],
]);
const isWord = (typed: string) => /^[A-Z]/.test(typed);
/** Letters stand there that are no name yet: they would be lost when the cursor leaves. */
export const isLoose = ({ typed }: Draft) => isWord(typed) && !WORDS.has(typed);

/** Arabic and Persian digits as 0-9, the Arabic decimal point as a point. */
const latin = (text: string) =>
  text.replace(/[٠-٩]/g, (digit) => String(digit.charCodeAt(0) - 0x0660)).replace(/[۰-۹]/g, (digit) => String(digit.charCodeAt(0) - 0x06f0)).replace(/٫/g, '.');

/** The number as it is kept: ".5" is 0.5, "5." is 5, "007" is 7; a point alone is nothing. */
function numberOf(typed: string): FormulaPart[] {
  if (!/\d/.test(typed)) return [];
  const [whole = '', rest = ''] = typed.split('.');
  const digits = whole.replace(/^0+(?=\d)/, '') || '0';
  return [{ type: 'NUMBER', value: rest ? `${digits}.${rest}` : digits }];
}

const typedParts = (typed: string): FormulaPart[] => (isWord(typed) ? [WORDS.get(typed) ?? []].flat() : numberOf(typed));

const put = ({ parts, at }: Draft, added: readonly FormulaPart[]): Draft => ({ parts: [...parts.slice(0, at), ...added, ...parts.slice(at)], at: at + added.length, typed: '' });

/** The typed number or name becomes a part. */
export const commit = (draft: Draft): Draft => (draft.typed ? put(draft, typedParts(draft.typed)) : draft);

/** A part of a list, where the cursor stands. */
export const insert = (draft: Draft, part: FormulaPart): Draft => put(commit(draft), [part]);

/** A function with its brackets; the cursor stands between them. */
export function insertFunction(draft: Draft, part: FormulaPart): Draft {
  const now = put(commit(draft), [part, { type: 'OPEN' }, { type: 'CLOSE' }]);
  return { ...now, at: now.at - 1 };
}

/** "<" and "=" one after the other are one sign. */
function joined(draft: Draft, char: string): Draft | null {
  const before = draft.parts[draft.at - 1];
  if (char !== '=' || draft.typed || before?.type !== 'OPERATOR' || (before.name !== 'LESS' && before.name !== 'MORE')) return null;
  return put(remove(draft, 'before').draft, [{ type: 'OPERATOR', name: before.name === 'LESS' ? 'LESS_OR_EQUAL' : 'MORE_OR_EQUAL' }]);
}

/**
 * The text in the box is now `text`: digits stay there, a sign or a space makes parts of it. Null: there is something in it
 * that cannot be typed (a letter, a comma, a second point), so nothing of it is taken. `whole`: the names of functions, the comma
 * between their values and the signs that compare are typed too; a name of a variable never is.
 */
export function type(draft: Draft, text: string, whole = false): Draft | null {
  let now: Draft = { ...draft, typed: '' };
  for (const char of latin(text)) {
    const sign = SIGNS[char] ?? (whole ? MORE_SIGNS[char] : undefined);
    if (whole && /[A-Za-z]/.test(char)) {
      const from = isWord(now.typed) ? now : commit(now);
      const word = from.typed + char.toUpperCase();
      if (![...WORDS.keys()].some((one) => one.startsWith(word))) return null;
      now = { ...from, typed: word };
      continue;
    }
    // A name ends with a sign or a space, and only once it is one.
    if (isWord(now.typed) && (isLoose(now) || /[\d.]/.test(char))) return null;
    if (/\d/.test(char)) now = { ...now, typed: now.typed + char };
    else if (char === '.') {
      if (now.typed.includes('.')) return null;
      now = { ...now, typed: `${now.typed}.` };
    } else if (sign) now = joined(now, char) ?? insert(now, sign);
    else if (/\s/.test(char)) now = commit(now);
    else return null;
  }
  return now;
}

/** The cursor before the part `place` (counted without the number that is being typed). */
export function moveTo(draft: Draft, place: number): Draft {
  const now = commit(draft);
  const added = now.parts.length - draft.parts.length;
  return { ...now, at: Math.max(0, Math.min(now.parts.length, place > draft.at ? place + added : place)) };
}

/** One step; from a number that is being typed to the side of it. */
export function step(draft: Draft, forward: boolean): Draft {
  const now = commit(draft);
  if (now.parts.length > draft.parts.length) return forward ? now : { ...now, at: now.at - 1 };
  return { ...now, at: Math.max(0, Math.min(now.parts.length, now.at + (forward ? 1 : -1))) };
}

/** Takes out the part before the cursor, or the one after it. */
export function remove(draft: Draft, side: 'before' | 'after'): { draft: Draft; part: FormulaPart | null } {
  const place = side === 'before' ? draft.at - 1 : draft.at;
  const part = draft.parts[place];
  if (!part) return { draft, part: null };
  return { draft: { ...draft, parts: draft.parts.filter((_, at) => at !== place), at: side === 'before' ? draft.at - 1 : draft.at }, part };
}

// ---- What is wrong ----

const isSign = (part: FormulaPart | undefined) => part?.type === 'OPERATOR';
const isMinus = (part: FormulaPart) => part.type === 'OPERATOR' && part.name === 'MINUS';
const COMPARES: ReadonlySet<FormulaOperator> = new Set<FormulaOperator>(['EQUAL', 'LESS', 'LESS_OR_EQUAL', 'MORE', 'MORE_OR_EQUAL']);

function wordProblem(part: FormulaPart, { words, own, items }: Vocabulary): FormulaProblemCode | null {
  if (part.type === 'NUMBER') return /^\d{1,12}(\.\d{1,6})?$/.test(part.value) ? null : 'INVALID_NUMBER';
  if (part.type === 'VARIABLE') return words.variables.some(({ key }) => key === part.key) ? null : 'VARIABLE_NOT_ALLOWED';
  if (part.type === 'ITEM' && part.code !== own && !words.items.some(({ code }) => code === part.code)) return items.has(part.code) ? 'ITEM_OFF' : 'UNKNOWN_ITEM';
  return null;
}

/** What is wrong between two neighbours; the place is that of the second. */
function pairProblem(before: FormulaPart, after: FormulaPart): FormulaProblemCode | null {
  if (before.type === 'FUNCTION') return after.type === 'OPEN' ? null : 'FUNCTION_WITHOUT_BRACKETS';
  if (before.type === 'OPERATOR' && after.type === 'OPERATOR') return COMPARES.has(before.name) && isMinus(after) ? null : 'OPERATORS_TOGETHER';
  if (before.type === 'OPERATOR' && after.type === 'CLOSE') return 'OPERATOR_BEFORE_CLOSE';
  const starts = before.type === 'OPERATOR' || before.type === 'OPEN' || before.type === 'COMMA';
  if ((starts && after.type === 'COMMA') || (before.type === 'COMMA' && after.type === 'CLOSE')) return 'VALUE_MISSING';
  if (before.type === 'OPEN' && after.type === 'OPERATOR') return isMinus(after) ? null : 'OPERATOR_AFTER_OPEN';
  if (before.type === 'OPEN' && after.type === 'CLOSE') return 'EMPTY_BRACKETS';
  if (before.type === 'COMMA' && after.type === 'OPERATOR') return isMinus(after) ? null : 'VALUE_MISSING';
  if (starts || after.type === 'OPERATOR' || after.type === 'CLOSE' || after.type === 'COMMA') return null;
  if (before.type === 'CLOSE') return 'OPERATOR_MISSING_AFTER_CLOSE';
  if (after.type === 'OPEN') return 'OPERATOR_MISSING_BEFORE_OPEN';
  return before.type === 'NUMBER' && after.type === 'NUMBER' ? 'OPERATOR_MISSING_BETWEEN_NUMBERS' : 'OPERATOR_MISSING_BETWEEN_VALUES';
}

function bracketProblems(parts: readonly FormulaPart[], depth: number): FormulaProblem[] {
  const found: FormulaProblem[] = [];
  const open: Array<{ at: number; ofFunction: boolean }> = [];
  let tooDeep = false;
  parts.forEach((part, at) => {
    if (part.type === 'OPEN') {
      open.push({ at, ofFunction: parts[at - 1]?.type === 'FUNCTION' });
      if (open.length > depth && !tooDeep) {
        tooDeep = true;
        found.push({ code: 'TOO_DEEP', at });
      }
    } else if (part.type === 'CLOSE') {
      if (!open.pop()) found.push({ code: 'CLOSE_WITHOUT_OPEN', at });
    } else if (part.type === 'COMMA' && !open.at(-1)?.ofFunction) found.push({ code: 'COMMA_OUTSIDE_FUNCTION', at });
  });
  return [...found, ...open.map(({ at }): FormulaProblem => ({ code: 'OPEN_WITHOUT_CLOSE', at }))];
}

/** Divisions by a number that is always zero (what rounding hides is left to the server). `parts` has the four signs and brackets only, and no other problem. */
function zeroDivisions(parts: readonly FormulaPart[]): FormulaProblem[] {
  const found: FormulaProblem[] = [];
  let next = 0;
  const sign = (...names: FormulaOperator[]) => {
    const part = parts[next];
    return part?.type === 'OPERATOR' && names.includes(part.name) ? part.name : null;
  };
  /** The value, or null when it depends on the employee. */
  function single(): number | null {
    if (sign('MINUS')) {
      next += 1;
      const value = single();
      return value === null ? null : -value;
    }
    const part = parts[next++];
    if (part?.type === 'OPEN') {
      const value = sum();
      next += 1;
      return value;
    }
    return part?.type === 'NUMBER' ? Number(part.value) : null;
  }
  function product(): number | null {
    let value = single();
    for (let name = sign('TIMES', 'DIVIDED_BY'); name; name = sign('TIMES', 'DIVIDED_BY')) {
      const at = next++;
      const right = single();
      if (name === 'DIVIDED_BY' && right === 0) found.push({ code: 'DIVISION_BY_ZERO', at });
      value = value === null || right === null ? null : name === 'TIMES' ? value * right : right === 0 ? null : value / right;
    }
    return value;
  }
  function sum(): number | null {
    let value = product();
    for (let name = sign('PLUS', 'MINUS'); name; name = sign('PLUS', 'MINUS')) {
      next += 1;
      const right = product();
      value = value === null || right === null ? null : name === 'PLUS' ? value + right : value - right;
    }
    return value;
  }
  sum();
  return found.sort((a, b) => a.at! - b.at!);
}

/**
 * What is wrong, by the rules of the server and in its steps (`formula::read`). A stored formula with a function, a condition
 * or a text is looked at up to its brackets only; the rest of it, and circles, the server says (`formula-check`).
 */
export function problemsOf(parts: readonly FormulaPart[], known: Vocabulary): FormulaProblem[] {
  if (parts.length === 0) return [{ code: 'EMPTY', at: null }];
  if (parts.length > known.words.max_parts) return [{ code: 'TOO_MANY_PARTS', at: null }];
  const found: FormulaProblem[] = [];
  const add = (code: FormulaProblemCode | null, at: number) => code && found.push({ code, at });
  parts.forEach((part, at) => add(wordProblem(part, known), at));
  if (isSign(parts[0]) && !isMinus(parts[0]!)) add('STARTS_WITH_OPERATOR', 0);
  parts.slice(1).forEach((part, at) => add(pairProblem(parts[at]!, part), at + 1));
  const last = parts.length - 1;
  if (isSign(parts[last])) add('ENDS_WITH_OPERATOR', last);
  else if (parts[last]!.type === 'FUNCTION') add('FUNCTION_WITHOUT_BRACKETS', last);
  found.push(...bracketProblems(parts, known.words.max_depth));
  if (found.length > 0) return found.toSorted((a, b) => a.at! - b.at!);
  const simple = parts.every((part) => (part.type === 'OPERATOR' ? !COMPARES.has(part.name) : !['FUNCTION', 'TEXT', 'BOOLEAN', 'COMMA'].includes(part.type)) && !isText(part, known.words));
  return simple ? zeroDivisions(parts) : [];
}

const isText = (part: FormulaPart, { variables }: FormulaWords) => part.type === 'VARIABLE' && (variables.find(({ key }) => key === part.key)?.texts.length ?? 0) > 0;

/** The variables the list offers: one that is compared with a text needs signs this field does not have. */
export const offeredVariables = ({ variables }: FormulaWords) => variables.filter(({ texts }) => texts.length === 0);

/** It has a function, a condition or a text: the field cannot write such a formula, so it is only shown. */
export const isBeyondField = (parts: readonly FormulaPart[]) =>
  parts.some((part) => (part.type === 'OPERATOR' ? COMPARES.has(part.name) : part.type === 'FUNCTION' || part.type === 'TEXT' || part.type === 'BOOLEAN' || part.type === 'COMMA'));

export const sameParts = (a: readonly FormulaPart[], b: readonly FormulaPart[]) => {
  const plain = (parts: readonly FormulaPart[]) => JSON.stringify(parts.map((part) => Object.entries(part).sort(([one], [other]) => (one < other ? -1 : 1))));
  return plain(a) === plain(b);
};

/** What stands around a base in the whole formula; null when the base is not in it. */
export interface Frame {
  before: readonly FormulaPart[];
  after: readonly FormulaPart[];
}
export function frameAround(whole: readonly FormulaPart[], base: readonly FormulaPart[]): Frame | null {
  const at = whole.findIndex((part, place) => {
    const end = place + 1 + base.length;
    return part.type === 'OPEN' && whole[end]?.type === 'CLOSE' && sameParts(whole.slice(place + 1, end), base);
  });
  return at < 0 ? null : { before: whole.slice(0, at + 1), after: whole.slice(at + 1 + base.length) };
}

/**
 * What follows the wage in a formula of the shape "wage × …" or "wage ÷ …"; null when it has another shape, or names that wage again:
 * then changing the first one alone would change what the formula means.
 */
export function restOf(standard: readonly FormulaPart[]): readonly FormulaPart[] | null {
  const [wage, sign] = standard;
  const rest = standard.slice(1);
  const joins = sign?.type === 'OPERATOR' && (sign.name === 'TIMES' || sign.name === 'DIVIDED_BY');
  return wage?.type === 'VARIABLE' && joins && !rest.some((part) => sameParts([part], [wage])) ? rest : null;
}

/** What stands for the wage in front of `rest`: one part, or what is between the brackets that hold all of it. Null: another shape. */
export function headOf(parts: readonly FormulaPart[], rest: readonly FormulaPart[] | null): readonly FormulaPart[] | null {
  const end = parts.length - (rest?.length ?? 0);
  if (!rest || end < 1 || !sameParts(parts.slice(end), rest)) return null;
  const head = parts.slice(0, end);
  if (head.length === 1) return ['VARIABLE', 'ITEM', 'NUMBER'].includes(head[0]!.type) ? head : null;
  let depth = 0;
  const closes = head.findIndex((part) => (depth += part.type === 'OPEN' ? 1 : part.type === 'CLOSE' ? -1 : 0) === 0);
  return head.length > 2 && head[0]!.type === 'OPEN' && closes === end - 1 ? head.slice(1, -1) : null;
}

/** What stands around a head: more than one part is held by brackets, so that the rest counts for all of it. */
export const aroundHead = (head: readonly FormulaPart[], rest: readonly FormulaPart[]): Frame =>
  head.length === 1 ? { before: [], after: rest } : { before: [{ type: 'OPEN' }], after: [{ type: 'CLOSE' }, ...rest] };

// ---- How it reads ----

const SIGN_TEXT: Record<FormulaOperator, string> = { PLUS: '+', MINUS: '−', TIMES: '×', DIVIDED_BY: '÷', EQUAL: '=', LESS: '<', LESS_OR_EQUAL: '≤', MORE: '>', MORE_OR_EQUAL: '≥' };

export const signText = (part: FormulaPart): string | null =>
  part.type === 'OPERATOR' ? SIGN_TEXT[part.name] : part.type === 'OPEN' ? '(' : part.type === 'CLOSE' ? ')' : null;

/** One part as it is read; `named` gives the name of a variable, an item, a text or a function. */
export const partText = (part: FormulaPart, comma: string, named: (part: FormulaPart) => string): string => signText(part) ?? (part.type === 'COMMA' ? comma : named(part));

/** The whole formula in words, as the server writes it (`formula::sentence`), each part apart from its neighbours. */
export function sentenceOf(parts: readonly FormulaPart[], textOf: (part: FormulaPart) => string): string {
  return parts.reduce((text, part, at) => {
    const before = parts[at - 1];
    const joined = !before || part.type === 'CLOSE' || part.type === 'COMMA' || before.type === 'OPEN' || before.type === 'FUNCTION';
    return `${text}${joined ? '' : ' '}${textOf(part)}`;
  }, '');
}

/** A name or a number keeps its own direction beside its neighbours; signs and brackets follow the page. */
export const isolated = (text: string) => `\u2068${text}\u2069`;

/**
 * A sentence of the server with the names of the other direction apart, so that they do not turn the signs and numbers beside
 * them around: Latin ones in an Arabic sentence, Arabic ones in an English sentence (an allowance may have no English name).
 */
export const withNamesApart = (sentence: string, language: 'ar' | 'en') =>
  language === 'ar'
    ? sentence.replace(/[A-Za-z](?:[\w .,&'-]*[\w.])?/g, (name) => `\u2066${name}\u2069`)
    : sentence.replace(/[\u0600-\u06FF](?:[\u0600-\u06FF\w .&'-]*[\u0600-\u06FF\w])?/g, (name) => `\u2067${name}\u2069`);
