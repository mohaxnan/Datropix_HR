import { SUPPORTED_LOCALES } from '@datropix/i18n';
import { custodyResources } from '@datropix/i18n/custody';
import type { i18n as I18nInstance } from 'i18next';
import { useTranslation } from 'react-i18next';

/** Adds the lazy `custody` strings to an i18next instance once (they ship in the custody chunks, not the shell). */
export function registerCustodyStrings(i18n: I18nInstance): void {
  for (const locale of SUPPORTED_LOCALES) {
    if (!i18n.hasResourceBundle(locale, 'custody')) i18n.addResourceBundle(locale, 'custody', custodyResources[locale]);
  }
}

/** `useTranslation('custody')` for the custody screens: makes sure the strings are there first. */
export function useCustodyTranslation() {
  const { i18n } = useTranslation();
  registerCustodyStrings(i18n);
  return useTranslation('custody');
}
