import { SUPPORTED_LOCALES } from '@datropix/i18n';
import { reportsResources } from '@datropix/i18n/reports';
import type { i18n as I18nInstance } from 'i18next';
import { useTranslation } from 'react-i18next';

/** Adds the lazy `reports` strings to an i18next instance once (they ship in the reports chunks, not the shell). */
export function registerReportsStrings(i18n: I18nInstance): void {
  for (const locale of SUPPORTED_LOCALES) {
    if (!i18n.hasResourceBundle(locale, 'reports')) i18n.addResourceBundle(locale, 'reports', reportsResources[locale]);
  }
}

/** `useTranslation('reports')` for the report screens: makes sure the strings are there first. */
export function useReportsTranslation() {
  const { i18n } = useTranslation();
  registerReportsStrings(i18n);
  return useTranslation('reports');
}
