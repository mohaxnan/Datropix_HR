import type { payrollResources } from '@datropix/i18n/payroll';
import ar from '@datropix/i18n/locales/ar/payroll.json?words=base';
import en from '@datropix/i18n/locales/en/payroll.json?words=base';
import { addPayrollWords } from './registry';

addPayrollWords({ ar, en });

type LineWords = (typeof payrollResources)['ar']['line'];

/** The names of the lines of a payslip, for the places that need both languages at once. */
export const LINE_WORDS = { ar: ar.line as LineWords, en: en.line as LineWords };
