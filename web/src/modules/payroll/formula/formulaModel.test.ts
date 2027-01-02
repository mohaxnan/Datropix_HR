import { describe, expect, it } from 'vitest';
import { type Draft, type FormulaPart, type Vocabulary, commit, headOf, insert, insertFunction, isLoose, isolated, moveTo, offeredVariables, partText, problemsOf, remove, restOf, sameParts, sentenceOf, step, type, withNamesApart } from './formulaModel';

const variable = (key: string, texts: unknown[] = []) => ({ key, name_ar: key, name_en: key, texts }) as Vocabulary['words']['variables'][number];
const known: Vocabulary = {
  words: { variables: [variable('DAYS'), variable('FIXED_AMOUNT'), variable('DAYS_TYPE', [{ value: 'WORKING' }])], items: [{ code: 'HOUSING', name_ar: 'بدل السكن', name_en: 'Housing' }], max_parts: 400, max_depth: 12 },
  own: 'MEAL',
  items: new Map([['PHONE', { name_ar: 'بدل الهاتف', name_en: 'Phone' }]]),
};

/** The notation of the server's tests (`formula/tests.rs`): `#CODE` an item, capitals a function, small letters a variable. */
function parts(text: string): FormulaPart[] {
  const signs: Record<string, string> = { '+': 'PLUS', '-': 'MINUS', '*': 'TIMES', '/': 'DIVIDED_BY', '=': 'EQUAL', '>': 'MORE' };
  return text
    .split(' ')
    .filter(Boolean)
    .map((word) => {
      if (signs[word]) return { type: 'OPERATOR', name: signs[word] };
      if (word === '(') return { type: 'OPEN' };
      if (word === ')') return { type: 'CLOSE' };
      if (word === ',') return { type: 'COMMA' };
      if (word.startsWith('#')) return { type: 'ITEM', code: word.slice(1) };
      if (/^[\d.]/.test(word)) return { type: 'NUMBER', value: word };
      return /^[A-Z]/.test(word) ? { type: 'FUNCTION', name: word } : { type: 'VARIABLE', key: word.toUpperCase() };
    }) as FormulaPart[];
}

describe('what is wrong', () => {
  it.each([
    ['', 'EMPTY', null],
    [Array.from({ length: 201 }, () => '1').join(' + '), 'TOO_MANY_PARTS', null],
    [`${'( '.repeat(13)}1${' )'.repeat(13)}`, 'TOO_DEEP', 12],
    ['* 5', 'STARTS_WITH_OPERATOR', 0],
    ['= 5', 'STARTS_WITH_OPERATOR', 0],
    ['5 +', 'ENDS_WITH_OPERATOR', 1],
    ['-', 'ENDS_WITH_OPERATOR', 0],
    ['5 * / 2', 'OPERATORS_TOGETHER', 2],
    ['5 * - 2', 'OPERATORS_TOGETHER', 2],
    ['- - 2', 'OPERATORS_TOGETHER', 1],
    ['( * 5 )', 'OPERATOR_AFTER_OPEN', 1],
    ['( 5 + )', 'OPERATOR_BEFORE_CLOSE', 3],
    ['MAX ( 1 , )', 'VALUE_MISSING', 4],
    ['MAX ( , 1 )', 'VALUE_MISSING', 2],
    ['MAX ( 1 , , 2 )', 'VALUE_MISSING', 4],
    ['MAX ( 1 , * 2 )', 'VALUE_MISSING', 4],
    ['5 + ( )', 'EMPTY_BRACKETS', 3],
    ['5 ( 2 )', 'OPERATOR_MISSING_BEFORE_OPEN', 1],
    ['( 2 ) 5', 'OPERATOR_MISSING_AFTER_CLOSE', 3],
    ['( 2 ) ( 5 )', 'OPERATOR_MISSING_AFTER_CLOSE', 3],
    ['5 2', 'OPERATOR_MISSING_BETWEEN_NUMBERS', 1],
    ['5 days', 'OPERATOR_MISSING_BETWEEN_VALUES', 1],
    ['days #HOUSING', 'OPERATOR_MISSING_BETWEEN_VALUES', 1],
    ['5 )', 'CLOSE_WITHOUT_OPEN', 1],
    ['( 5', 'OPEN_WITHOUT_CLOSE', 0],
    ['5 / 0', 'DIVISION_BY_ZERO', 1],
    ['5 / ( 2 - 2 )', 'DIVISION_BY_ZERO', 1],
    ['1.2.3', 'INVALID_NUMBER', 0],
    ['1234567890123', 'INVALID_NUMBER', 0],
    ['multiplier', 'VARIABLE_NOT_ALLOWED', 0],
    ['#NOTHING', 'UNKNOWN_ITEM', 0],
    ['#PHONE', 'ITEM_OFF', 0],
    ['( 1 , 2 )', 'COMMA_OUTSIDE_FUNCTION', 2],
    ['MAX + 1', 'FUNCTION_WITHOUT_BRACKETS', 1],
    ['1 + MAX', 'FUNCTION_WITHOUT_BRACKETS', 2],
  ])('%s', (text, code, at) => {
    expect(problemsOf(parts(text), known)[0]).toEqual({ code, at });
  });

  it.each(['fixed_amount / days * 2', '- 5 + days', '( - 5 ) * 2', '5 / ( days - days )', '#MEAL * 2', '( 5 + 2 ) / ( 3 - 1 )', 'MAX ( 1 , - 2 )', '1 = - 1'])('nothing in %s', (text) => {
    expect(problemsOf(parts(text), known)).toEqual([]);
  });

  it('says every problem of a formula, in its order', () => {
    expect(problemsOf(parts('( 5 2 +'), known).map(({ code, at }) => [code, at])).toEqual([
      ['OPEN_WITHOUT_CLOSE', 0],
      ['OPERATOR_MISSING_BETWEEN_NUMBERS', 2],
      ['ENDS_WITH_OPERATOR', 3],
    ]);
  });
});

describe('typing', () => {
  const start = (text = ''): Draft => ({ parts: parts(text), at: parts(text).length, typed: '' });
  const typed = (text: string) => commit(type(start(), text)!).parts;

  it('makes numbers and signs of it, in Arabic digits too', () => {
    expect(typed('(5.5+٣)*2/4-1')).toEqual(parts('( 5.5 + 3 ) * 2 / 4 - 1'));
    expect(typed('٢٫٥×2÷۴')).toEqual(parts('2.5 * 2 / 4'));
    expect(typed('007+.5+5.+0.0')).toEqual(parts('7 + 0.5 + 5 + 0.0'));
    expect(typed('.')).toEqual([]);
  });
  it('takes nothing of what cannot be typed', () => {
    for (const text of ['1,000', 'abc', '1.2.', '5%']) expect(type(start(), text)).toBeNull();
  });
  it('of a whole formula: functions by their names, commas and comparisons (T-0280 S3n)', () => {
    const whole = (text: string) => type(start(), text, true);
    expect(commit(whole('max(5,round(2.5،1))')!).parts).toEqual(parts('MAX ( 5 , ROUND ( 2.5 , 1 ) )'));
    expect(commit(whole('5>=2')!).parts.map((part) => 'name' in part && part.name)).toEqual([false, 'MORE_OR_EQUAL', false]);
    expect(commit(whole('5<2=1')!).parts.map((part) => 'name' in part && part.name)).toEqual([false, 'LESS', false, 'EQUAL', false]);
    expect(commit(whole('true')!).parts).toEqual([{ type: 'BOOLEAN', value: true }]);
    // ROUND is a name already, and the start of others.
    expect(whole('round')).toMatchObject({ parts: [], typed: 'ROUND' });
    expect(commit(whole('ROUNDUP(')!).parts).toEqual(parts('ROUNDUP ('));
    for (const text of ['x', 'maxi', 'ro(', 'ma 5', 'max5', 'hours']) expect(whole(text)).toBeNull();
    expect(isLoose(whole('ma')!)).toBe(true);
    expect(isLoose(whole('max')!)).toBe(false);
    expect(commit(whole('ma')!).parts).toEqual([]);
    expect(insertFunction({ parts: parts('5 +'), at: 2, typed: '' }, { type: 'FUNCTION', name: 'MIN' })).toEqual({ parts: parts('5 + MIN ( )'), at: 4, typed: '' });
  });
  it('puts a part where the cursor stands, after the number that is being typed', () => {
    const draft: Draft = { parts: parts('days + days'), at: 2, typed: '4' };
    expect(insert(draft, { type: 'OPEN' })).toEqual({ parts: parts('days + 4 ( days'), at: 4, typed: '' });
    expect(moveTo(draft, 3)).toMatchObject({ parts: parts('days + 4 days'), at: 4 });
    expect(moveTo(draft, 0)).toMatchObject({ at: 0 });
    expect(step(draft, true)).toMatchObject({ at: 3 });
    expect(step(draft, false)).toMatchObject({ at: 2 });
  });
  it('steps over the parts and takes one out', () => {
    expect(step(start('5 + 2'), true).at).toBe(3);
    expect(step(start('5 + 2'), false).at).toBe(2);
    expect(remove({ ...start('5 + 2'), at: 2 }, 'before')).toEqual({ draft: { parts: parts('5 2'), at: 1, typed: '' }, part: parts('+')[0] });
    expect(remove({ ...start('5 + 2'), at: 2 }, 'after').draft).toMatchObject({ parts: parts('5 +'), at: 2 });
    expect(remove({ ...start('5'), at: 0 }, 'before').part).toBeNull();
  });
});

it('reads as the server writes it', () => {
  const text = (part: FormulaPart) => partText(part, '،', (one) => ('value' in one ? String(one.value) : 'key' in one ? one.key : 'name' in one ? one.name : ''));
  expect(sentenceOf(parts('MAX ( - 5 , days ) * ( 2 + 1 ) / 3'), text)).toBe('MAX(− 5، DAYS) × (2 + 1) ÷ 3');
  expect(isolated('a')).toBe('\u2068a\u2069');
  expect(withNamesApart('بدل + Phone card 2 × 3', 'ar')).toBe('بدل + \u2066Phone card 2\u2069 × 3');
  expect(withNamesApart('بدل − 500', 'en')).toBe('\u2067بدل\u2069 − 500');
  expect(withNamesApart('MAX(Transport allowance − بدل الهاتف 2 ÷ 30, بدل, 5)', 'en')).toBe('MAX(Transport allowance − \u2067بدل الهاتف 2\u2069 ÷ 30, \u2067بدل\u2069, 5)');
});

it('offers only what its signs can use, and tells two formulas apart by what they hold', () => {
  expect(offeredVariables(known.words).map(({ key }) => key)).toEqual(['DAYS', 'FIXED_AMOUNT']);
  expect(sameParts([{ type: 'ITEM', code: 'A' }], [{ code: 'A', type: 'ITEM' }])).toBe(true);
  expect(sameParts(parts('5 + 2'), parts('5 - 2'))).toBe(false);
});

describe('the wage in front of a fixed rest', () => {
  const v = (key: string): FormulaPart => ({ type: 'VARIABLE', key });
  const op = (name: 'PLUS' | 'TIMES' | 'DIVIDED_BY'): FormulaPart => ({ type: 'OPERATOR', name });
  const open: FormulaPart = { type: 'OPEN' };
  const close: FormulaPart = { type: 'CLOSE' };
  const standard = [v('LEAVE_WAGE'), op('DIVIDED_BY'), v('DAYS'), op('TIMES'), v('LEAVE_DAYS')];
  const rest = restOf(standard)!;

  it('is found alone or between brackets that hold all of it, and nowhere else', () => {
    const sum = [v('BASIC_SALARY'), op('PLUS'), v('FULL_PACKAGE')];
    expect(headOf(standard, rest)).toEqual([v('LEAVE_WAGE')]);
    expect(headOf([open, ...sum, close, ...rest], rest)).toEqual(sum);
    // The rest counts for the last of them alone.
    expect(headOf([...sum, ...rest], rest)).toBeNull();
    expect(headOf([open, v('BASIC_SALARY'), close, op('PLUS'), open, v('FULL_PACKAGE'), close, ...rest], rest)).toBeNull();
    expect(headOf([...standard, op('PLUS'), v('DAYS')], rest)).toBeNull();
  });

  it('there is no such rest when the wage comes again, or the formula starts otherwise', () => {
    expect(restOf([...standard, op('PLUS'), v('LEAVE_WAGE')])).toBeNull();
    expect(restOf([v('LEAVE_WAGE'), op('PLUS'), v('DAYS')])).toBeNull();
    expect(restOf([{ type: 'FUNCTION', name: 'MAX' }, open, ...standard, close])).toBeNull();
  });
});
