import { describe, expect, it } from 'vitest';
import { TYPED_HUNDREDTHS, TYPED_NUMBERS } from '@/test/typedNumbers';
import { readDecimal, readUnits } from './numbers';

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
