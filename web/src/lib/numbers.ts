import { toLatinDigits } from './digits';

// The one reader of numbers that a person types. Money and other numbers share its rule; each form keeps its own limits.

export interface NumberLimits {
  /** The most digits after the decimal point. */
  decimals: number;
  /** The most digits before it. */
  digits: number;
  /** A minus (or a plus) in front is allowed. */
  signed?: boolean;
  /** An amount of money: the riyal may stand before or after it, once. */
  money?: boolean;
}

const TYPED = /^([-+−–]?)(\d+|[1-9]\d{0,2}([,،٬\s])\d{3}(?:\3\d{3})*)(?:[.٫](\d+))?$/;

/** Digits, comma and point as an East Asian keyboard writes them. */
const FULL_WIDTH = /[０-９，．]/g;
const narrow = (text: string) => text.replace(FULL_WIDTH, (char) => String.fromCharCode(char.charCodeAt(0) - 0xfee0));

// Marks that come along with a copied number and are not seen: direction marks, embeddings, isolates, the byte order mark.
// Only around the number: inside it nobody knows what was meant. The overrides (U+202D, U+202E) can show other digits
// than they hold, so they are never dropped.
const HIDDEN = '\\u200e\\u200f\\u061c\\u202a-\\u202c\\u2066-\\u2069\\ufeff';
const AROUND = new RegExp(`^[\\s${HIDDEN}]+|[\\s${HIDDEN}]+$`, 'g');
const bare = (text: string) => text.replace(AROUND, '');

// In front, a point that touches the first digit is nobody's: "ر.س.50" may be 50 or 0.50.
const RIYAL = '(?:ر\\.\\s?س\\.?|ريال(?: سعودي)?|SAR|SR|﷼|\\u20c1)';
const RIYAL_BEFORE = new RegExp(`^(?!ر\\.\\s?س\\.[${HIDDEN}]*[\\d٠-٩۰-۹])${RIYAL}(?=[\\s\\d٠-٩۰-۹${HIDDEN}])`, 'i');
const RIYAL_AFTER = new RegExp(`(?<=[\\s\\d٠-٩۰-۹${HIDDEN}])${RIYAL}$`, 'i');

/** Without the riyal, when it stands on one side only. */
function withoutRiyal(text: string): string {
  const before = RIYAL_BEFORE.exec(text);
  return bare(before ? text.slice(before[0].length) : text.replace(RIYAL_AFTER, ''));
}

// An ordinary space is a neutral character: beside right-to-left letters or marks, or between Arabic digits, the browser draws
// the groups on its two sides in reverse ("100 250" shows as "250 100"). Commas and the no-break spaces keep the order.
const NEUTRAL_SPACE = /[^\S\u00a0\u202f]/;
const PLAIN_LATIN = /^[\s\d.+−–-]+$/;
/** Arabic digits beside others: a comma or a point between them is drawn like that space. */
const mixesDigits = (text: string) => [/\d/, /[٠-٩]/, /[۰-۹]/].filter((digits) => digits.test(text)).length > 1;

/**
 * A typed number as plain text ("1,250.5", "١٬٢٥٠٫٥" → "1250.5"), or null when it is not one within the limits.
 *
 * A comma or a space only separates thousands, in groups of three: "12,50" is refused, never read as 1,250 or 12.50.
 * What is taken is what the field shows from left to right; where the two could differ it is refused.
 * Every form that uses this shows how a number is written when it is refused.
 */
export function readDecimal(typed: string, { decimals, digits, signed = false, money = false }: NumberLimits): string | null {
  const text = bare(narrow(typed));
  const match = TYPED.exec(toLatinDigits(money ? withoutRiyal(text) : text));
  if (!match || mixesDigits(text)) return null;
  const [, sign = '', grouped = '', separator = '', fraction = ''] = match;
  if (NEUTRAL_SPACE.test(separator) && !PLAIN_LATIN.test(typed)) return null;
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
