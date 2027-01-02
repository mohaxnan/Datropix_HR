import { LINE_WORDS } from '../../words/base';

const { ar, en } = LINE_WORDS;

/** The names of a line of the payslip in both languages, whichever the screen is in. */
export const lineNames = (code: keyof typeof ar) => ({ name_ar: ar[code], name_en: en[code] });
