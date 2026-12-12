import { SUPPORTED_LOCALES } from '@datropix/i18n';
import { loansResources } from '@datropix/i18n/loans';
import type { i18n as I18nInstance } from 'i18next';
import { useTranslation } from 'react-i18next';

/** Adds the lazy `loans` strings to an i18next instance once (they ship in the loans chunks, not the shell). */
export function registerLoansStrings(i18n: I18nInstance): void {
  for (const locale of SUPPORTED_LOCALES) {
    if (!i18n.hasResourceBundle(locale, 'loans')) i18n.addResourceBundle(locale, 'loans', loansResources[locale]);
  }
}

/** `useTranslation('loans')` for the loans screens: makes sure the strings are there first. */
export function useLoansTranslation() {
  const { i18n } = useTranslation();
  registerLoansStrings(i18n);
  return useTranslation('loans');
}
