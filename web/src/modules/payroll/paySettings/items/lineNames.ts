import { payrollResources } from '@datropix/i18n/payroll';

const { ar, en } = payrollResources;

/** The names of a line of the payslip in both languages, whichever the screen is in. */
export const lineNames = (code: keyof typeof ar.line) => ({ name_ar: ar.line[code], name_en: en.line[code] });

/** A missing punch never makes a line, so it has a name of its own. */
export const missingPunchNames = { name_ar: ar.paySettings.items.missingPunch, name_en: en.paySettings.items.missingPunch };

export const loanNames = (kind: 'LOAN' | 'ADVANCE') => ({ name_ar: ar.paySettings.loans.kind[kind], name_en: en.paySettings.loans.kind[kind] });
