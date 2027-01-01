import { payrollResources } from '@datropix/i18n/payroll';

const { ar, en } = payrollResources;

/** The names of a line of the payslip in both languages, whichever the screen is in. */
export const lineNames = (code: keyof typeof ar.line) => ({ name_ar: ar.line[code], name_en: en.line[code] });
