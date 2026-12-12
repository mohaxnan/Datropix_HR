import { SUPPORTED_LOCALES } from '@datropix/i18n';
import { disciplineResources } from '@datropix/i18n/discipline';
import type { i18n as I18nInstance } from 'i18next';
import { useTranslation } from 'react-i18next';

/** Adds the lazy `discipline` strings to an i18next instance once (they ship in the discipline chunks). */
export function registerDisciplineStrings(i18n: I18nInstance): void {
  for (const locale of SUPPORTED_LOCALES) {
    if (!i18n.hasResourceBundle(locale, 'discipline')) i18n.addResourceBundle(locale, 'discipline', disciplineResources[locale]);
  }
}

/** `useTranslation('discipline')` for the discipline screens: makes sure the strings are there first. */
export function useDisciplineTranslation() {
  const { i18n } = useTranslation();
  registerDisciplineStrings(i18n);
  return useTranslation('discipline');
}
