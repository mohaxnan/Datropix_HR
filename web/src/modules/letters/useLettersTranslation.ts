import { SUPPORTED_LOCALES } from '@datropix/i18n';
import { lettersResources } from '@datropix/i18n/letters';
import type { i18n as I18nInstance } from 'i18next';
import { useTranslation } from 'react-i18next';

/** Adds the lazy `letters` strings to an i18next instance once (they ship in the letters chunks, not the shell). */
export function registerLettersStrings(i18n: I18nInstance): void {
  for (const locale of SUPPORTED_LOCALES) {
    if (!i18n.hasResourceBundle(locale, 'letters')) i18n.addResourceBundle(locale, 'letters', lettersResources[locale]);
  }
}

/** `useTranslation('letters')` for the letters screens: makes sure the strings are there first. */
export function useLettersTranslation() {
  const { i18n } = useTranslation();
  registerLettersStrings(i18n);
  return useTranslation('letters');
}
