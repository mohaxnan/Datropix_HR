import { SUPPORTED_LOCALES } from '@datropix/i18n';
import { payrollResources } from '@datropix/i18n/payroll';
import type { i18n as I18nInstance } from 'i18next';
import { useTranslation } from 'react-i18next';

/** Adds the lazy `payroll` strings to an i18next instance once (they ship in the payroll chunks, not the shell). */
export function registerPayrollStrings(i18n: I18nInstance): void {
  for (const locale of SUPPORTED_LOCALES) {
    if (!i18n.hasResourceBundle(locale, 'payroll')) {
      i18n.addResourceBundle(locale, 'payroll', payrollResources[locale]);
    }
  }
}

/** `useTranslation('payroll')` for the payroll screens: makes sure the strings are there first. */
export function usePayrollTranslation() {
  const { i18n } = useTranslation();
  registerPayrollStrings(i18n);
  return useTranslation('payroll');
}
