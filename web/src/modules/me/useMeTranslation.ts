import { SUPPORTED_LOCALES } from '@datropix/i18n';
import { meResources } from '@datropix/i18n/me';
import type { i18n as I18nInstance } from 'i18next';
import { useTranslation } from 'react-i18next';

/** Adds the lazy `me` strings to an i18next instance once (they ship in the self-service chunks, not the shell). */
export function registerMeStrings(i18n: I18nInstance): void {
  for (const locale of SUPPORTED_LOCALES) {
    if (!i18n.hasResourceBundle(locale, 'me')) i18n.addResourceBundle(locale, 'me', meResources[locale]);
  }
}

/** `useTranslation('me')` for the self-service screens: makes sure the strings are there first. */
export function useMeTranslation() {
  const { i18n } = useTranslation();
  registerMeStrings(i18n);
  return useTranslation('me');
}
