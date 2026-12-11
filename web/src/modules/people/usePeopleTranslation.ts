import { SUPPORTED_LOCALES } from '@datropix/i18n';
import { peopleResources } from '@datropix/i18n/people';
import type { i18n as I18nInstance } from 'i18next';
import { useTranslation } from 'react-i18next';

/** Adds the lazy `people` strings to an i18next instance once (they ship in the people chunk, not the shell). */
export function registerPeopleStrings(i18n: I18nInstance): void {
  for (const locale of SUPPORTED_LOCALES) {
    if (!i18n.hasResourceBundle(locale, 'people')) i18n.addResourceBundle(locale, 'people', peopleResources[locale]);
  }
}

/** `useTranslation('people')` for the people screens: makes sure the strings are there first. */
export function usePeopleTranslation() {
  const { i18n } = useTranslation();
  registerPeopleStrings(i18n);
  return useTranslation('people');
}
