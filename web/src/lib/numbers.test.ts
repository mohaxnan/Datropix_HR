import { describe, expect, it } from 'vitest';
import { TYPED_HUNDREDTHS, TYPED_NUMBERS } from '@/test/typedNumbers';
import { readDecimal, readUnits } from './numbers';

const MONEY = { decimals: 2, digits: 8 };

describe('typed numbers', () => {
  it.each(TYPED_NUMBERS)('%s as text', (typed, value) => expect(readDecimal(typed, MONEY)).toBe(value));
  it.each(TYPED_HUNDREDTHS)('%s in hundredths', (typed, value) => expect(readUnits(typed, MONEY)).toBe(value));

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
