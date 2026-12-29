import { describe, expect, it } from 'vitest';
import { TYPED_HUNDREDTHS, TYPED_NUMBERS } from '@/test/typedNumbers';
import { readDecimal, readUnits } from './numbers';

/** The Unicode bidirectional algorithm (UAX #9, W1 to L2) for one line of one direction: the places of the characters, from left to right. */
function drawn(text: string, rtl: boolean): number[] {
  type Kind = 'L' | 'R' | 'AL' | 'EN' | 'AN' | 'ES' | 'ET' | 'CS' | 'ON';
  const kindOf = (char: string): Kind =>
    /[0-9۰-۹０-９]/.test(char) ? 'EN' : /[٠-٩٫٬]/.test(char) ? 'AN' : /[-+−]/.test(char) ? 'ES' : /[,.،\u00a0\u202f，．]/.test(char) ? 'CS' : char === '\u20c1' ? 'ET' : /[A-Z\u200e]/i.test(char) ? 'L' : char === '\u200f' ? 'R' : /[\u061cء-ي﷼]/.test(char) ? 'AL' : 'ON';
  const base = rtl ? 'R' : 'L';
  const kinds = [...text].map(kindOf);
  const strongBefore = (at: number) => kinds.slice(0, at).findLast((kind) => kind === 'L' || kind === 'R' || kind === 'AL') ?? base;
  for (const [at, kind] of kinds.entries()) if (kind === 'EN' && strongBefore(at) === 'AL') kinds[at] = 'AN';
  for (const [at, kind] of kinds.entries()) {
    const [left, right] = [kinds[at - 1], kinds[at + 1]];
    if ((kind === 'ES' || kind === 'CS') && left === 'EN' && right === 'EN') kinds[at] = 'EN';
    else if (kind === 'CS' && left === 'AN' && right === 'AN') kinds[at] = 'AN';
  }
  for (const [at, kind] of kinds.entries()) if (kind === 'ET' && (kinds[at - 1] === 'EN' || kinds[at + 1] === 'EN')) kinds[at] = 'EN';
  for (const [at, kind] of kinds.entries()) if (kind === 'ES' || kind === 'ET' || kind === 'CS') kinds[at] = 'ON';
  for (const [at, kind] of kinds.entries()) if (kind === 'EN' && strongBefore(at) === 'L') kinds[at] = 'L';
  const side = (kind: Kind | undefined) => (kind === undefined ? base : kind === 'L' ? 'L' : 'R');
  const levels = kinds.map((kind, at) => {
    const from = kinds.slice(0, at).findLast((one) => one !== 'ON');
    const to = kinds.slice(at).find((one) => one !== 'ON');
    const own = kind !== 'ON' ? kind : side(from) === side(to) ? side(from) : base;
    if (rtl) return own === 'R' || own === 'AL' ? 1 : 2;
    return own === 'L' ? 0 : own === 'R' || own === 'AL' ? 1 : 2;
  });
  let order = [...levels.keys()];
  for (let level = 2; level >= 1; level--) {
    const next: number[] = [];
    for (let at = 0; at < order.length; ) {
      let end = at;
      while (end < order.length && levels[order[end]!]! >= level) end++;
      next.push(...(end > at ? order.slice(at, end).reverse() : [order[end++]!]));
      at = end;
    }
    order = next;
  }
  return order;
}

const MONEY = { decimals: 2, digits: 8 };

describe('typed numbers', () => {
  it.each(TYPED_NUMBERS)('%s as text', (typed, value) => expect(readDecimal(typed, MONEY)).toBe(value));
  it.each(TYPED_HUNDREDTHS)('%s in hundredths', (typed, value) => expect(readUnits(typed, MONEY)).toBe(value));

  it('reads full-width digits, and drops hidden marks around a number', () => {
    for (const typed of ['１，２５０．５０', '\u200f1,250.50\u200e', '\u202b1,250.50\u202c', '\u2067 1,250.50 \u2069', '\ufeff1250.5', '\u061c١٬٢٥٠٫٥']) expect(readUnits(typed, MONEY)).toBe(125_050);
  });

  it.each(['12\u200e50', '1\u200f,250', '\u202e05', '\u202d1250\u202c', '１２，５０', '１,2５'])('in doubt it refuses %j', (typed) => expect(readUnits(typed, MONEY)).toBeNull());

  it('an amount of money may carry the riyal once, on one side', () => {
    const money = { ...MONEY, money: true };
    for (const typed of ['1,250.50 ر.س', '1,250.50 ر.س.', 'ر.س 1,250.50', '1,250.50 ريال', '١٬٢٥٠٫٥٠ ريال سعودي', 'SAR 1,250.50', '1,250.50SAR', 'sr 1250.5', '1,250.50 ﷼', '\u20c11,250.50', '\u200f1,250.50\u200f \u200fر.س\u200f']) {
      expect(readUnits(typed, money), typed).toBe(125_050);
    }
    for (const typed of ['$1,250', '1,250 USD', '1250 هللة', 'SAR', 'ر.س', 'SAR 1250 SAR', '1250 SAR SAR', '12 SAR 50', '12,50 SAR', 'SARS 12', '1250 ريالان', '1250. ر.س']) expect(readUnits(typed, money), typed).toBeNull();
    // Elsewhere a number is no amount.
    expect(readUnits('5 SAR', MONEY)).toBeNull();
  });

  it('an ordinary space between thousands only in plain Latin digits: elsewhere the groups are drawn in reverse (q978, B3)', () => {
    const money = { ...MONEY, money: true };
    for (const typed of ['100 250', ' 100 250.00 ', '100\u00a0250', '\u200f100\u00a0250', '١٠٠\u00a0٢٥٠', 'ر.س 100,250', '١٠٠٬٢٥٠']) expect(readUnits(typed, money), typed).toBe(10_025_000);
    for (const typed of ['\u200f100 250', '\u202b100 250\u202c', '\u2067100 250\u2069', '\u061c100 250', '\u200e100 250', 'ر.س 100 250', 'ريال 100 250', '﷼ 100 250', '100 250 SAR', '١٠٠ ٢٥٠', '۱۰۰ ۲۵۰', '１００ ２５０', '100\u2009250 ر.س']) {
      expect(readUnits(typed, money), JSON.stringify(typed)).toBeNull();
    }
  });

  it('a point that touches the first digit is refused, also behind the riyal', () => {
    const money = { ...MONEY, money: true };
    for (const typed of ['ر.س.50', 'ر.س.٥٠', 'ر. س.50', 'ر.س.\u200f50', 'ر.س .50', 'SAR.50', '﷼.50', '.50 ر.س']) expect(readUnits(typed, money), JSON.stringify(typed)).toBeNull();
    for (const typed of ['ر.س. 50', 'ر.س50', '50 ر.س.']) expect(readUnits(typed, money), typed).toBe(5_000);
  });

  it('what is taken is what the field shows, or it is refused: 60,000 generated strings', () => {
    // Pieces a pasted amount is made of. Marks around a piece of text give it a direction; the field itself is left to right.
    let state = 978;
    const below = (n: number) => (state = (Math.imul(state, 1_103_515_245) + 12_345) >>> 0) % 65_521 % n;
    const one = <T,>(items: readonly T[]) => items[below(items.length)]!;
    const taken = { latin: 0, arabic: 0, riyal: 0, mark: 0, space: 0 };
    for (let round = 0; round < 60_000; round++) {
      const digits = one(['0123456789', '0123456789', '٠١٢٣٤٥٦٧٨٩', '۰۱۲۳۴۵۶۷۸۹', '０１２３４５６７８９', 'both']);
      const digit = () => (digits === 'both' ? one([...'0123456789٠١٢٣٤٥٦٧٨٩']) : digits[1 + below(9)]!);
      const group = (length: number) => Array.from({ length }, digit).join('');
      const between = one([',', ',', ' ', ' ', '\u00a0', '\u202f', '\u2009', '،', '٬', '，']);
      const number =
        one(['', '', '', '-', '−', '+']) +
        group(1 + below(3)) +
        Array.from({ length: below(3) }, () => between + group(below(12) === 0 ? 2 : 3)).join('') +
        (below(2) ? one(['.', '.', '٫', '．']) + group(1 + below(2)) : '');
      const marked = below(2) === 1;
      const [open, close, rtl] = one([['', '', false], ...(marked ? [] : ([['', '', false], ['', '', false], ['', '', false], ['', '', false]] as const)), ['\u202b', '\u202c', true], ['\u2067', '\u2069', true], ['\u202a', '\u202c', false], ['\u2066', '\u2069', false]] as const);
      const mark = () => (marked ? one(['', '', '\u200e', '\u200f', '\u061c']) : '');
      const riyal = () => one(['ر.س', 'ر.س.', 'ريال', 'SAR', '﷼', '\u20c1']);
      const side = below(4);
      const before = mark() + (side === 1 ? riyal() + one(['', ' ', '.']) : '') + mark();
      const after = mark() + (side === 2 ? one(['', ' ']) + riyal() : '') + mark();
      const units = readUnits(open + before + number + after + close, { decimals: 2, digits: 10, signed: true, money: true });
      if (units === null) continue;

      const text = before + number + after;
      const shown = drawn(text, rtl);
      const first = shown.findIndex((at) => /[0-9٠-٩۰-۹０-９]/.test(text[at]!));
      const plain = (char: string) => char.normalize('NFKC').replace(/[٠-٩۰-۹]/g, (own) => String(own.charCodeAt(0) & 15)).replace('٫', '.');
      const seen = shown.filter((at) => at >= before.length && at < before.length + number.length).map((at) => plain(text[at]!)).join('');
      const context = JSON.stringify({ text: open + text + close, seen, units });
      const amount = Number(seen.replace(/[^0-9.]/g, '')) * (/[-−]/.test(seen) ? -1 : 1);
      expect(Math.round(amount * 100) + 0, context).toBe(units);
      expect(text[shown[first - 1]!], context).not.toBe('.');
      if (digits === '0123456789') taken.latin++;
      if (digits.startsWith('٠')) taken.arabic++;
      if (side === 1 || side === 2) taken.riyal++;
      if (open || /[\u200e\u200f\u061c]/.test(text)) taken.mark++;
      if (between === ' ' && number.includes(' ')) taken.space++;
    }
    for (const [kind, count] of Object.entries(taken)) expect(count, kind).toBeGreaterThan(100);
  });

  it('keeps the limits of the form', () => {
    expect(readDecimal('1.250', { decimals: 3, digits: 12 })).toBe('1.250');
    expect(readDecimal('1.250', MONEY)).toBeNull();
    expect(readDecimal('123,456,789', MONEY)).toBeNull();
    expect(readUnits('12.0', { decimals: 0, digits: 4 })).toBeNull();
    expect(readUnits('0.29', MONEY)).toBe(29);
  });

  it('a minus only where it is allowed, also the typographic one', () => {
    expect(readDecimal('-5', MONEY)).toBeNull();
    for (const typed of ['-1,250.5', '−1,250.5', '–١٬٢٥٠٫٥']) expect(readUnits(typed, { ...MONEY, signed: true })).toBe(-125_050);
    expect(readUnits('+2', { ...MONEY, signed: true })).toBe(200);
    expect(Object.is(readUnits('-0', { ...MONEY, signed: true }), 0)).toBe(true);
  });

  it.each(['', ' ', '-', '.5', '5.', '1e3', '0x10', '1,250 000', '0,250', '1,250,', '12 50', '1..2'])('refuses "%s"', (typed) => {
    expect(readDecimal(typed, { ...MONEY, signed: true })).toBeNull();
  });
});
