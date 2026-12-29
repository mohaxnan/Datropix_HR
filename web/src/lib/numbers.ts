import { toLatinDigits } from './digits';

// The one reader of numbers that a person types. Money and other numbers share its rule; each form keeps its own limits.

export interface NumberLimits {
  /** The most digits after the decimal point. */
  decimals: number;
  /** The most digits before it. */
  digits: number;
  /** A minus (or a plus) in front is allowed. */
  signed?: boolean;
}

const TYPED = /^([-+−–]?)(\d+|[1-9]\d{0,2}([,،٬\s])\d{3}(?:\3\d{3})*)(?:[.٫](\d+))?$/;

/**
 * A typed number as plain text ("1,250.5", "١٬٢٥٠٫٥" → "1250.5"), or null when it is not one within the limits.
 *
 * A comma or a space only separates thousands, in groups of three: "12,50" is refused, never read as 1,250 or 12.50.
 * Every form that uses this shows how a number is written when it is refused.
 */
export function readDecimal(typed: string, { decimals, digits, signed = false }: NumberLimits): string | null {
  const match = TYPED.exec(toLatinDigits(typed).trim());
  if (!match) return null;
  const [, sign = '', grouped = '', , fraction = ''] = match;
  const whole = grouped.replace(/\D/g, '');
  if ((sign && !signed) || whole.length > digits || fraction.length > decimals) return null;
  return `${sign && sign !== '+' ? '-' : ''}${whole}${fraction && `.${fraction}`}`;
}

/** The same as an integer of the smallest unit (2 decimals: 12.5 → 1250), without floating point. */
export function readUnits(typed: string, limits: NumberLimits): number | null {
  const text = readDecimal(typed, limits);
  if (text === null) return null;
  const [whole = '', fraction = ''] = text.replace('-', '').split('.');
  const units = Number(whole + fraction.padEnd(limits.decimals, '0'));
  return text.startsWith('-') && units !== 0 ? -units : units;
}
