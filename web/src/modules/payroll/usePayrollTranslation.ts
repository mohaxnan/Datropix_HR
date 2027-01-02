import type { i18n as I18nInstance } from 'i18next';
import { useTranslation } from 'react-i18next';
import './words/base';
import { registerPayrollWords } from './words/registry';

/** Adds the lazy `payroll` strings to an i18next instance once (they ship with the payroll chunks, not the shell). */
export function registerPayrollStrings(i18n: I18nInstance): void {
  registerPayrollWords(i18n);
}

/**
 * `useTranslation('payroll')` for the payroll screens: makes sure the strings are there first. It brings the `base` words;
 * a page that shows words of another part imports that part (`import './words/run'`): words/table.ts says which, and
 * words/words.test.ts names every page that lacks one.
 */
export function usePayrollTranslation() {
  const { i18n } = useTranslation();
  registerPayrollStrings(i18n);
  return useTranslation('payroll');
}
