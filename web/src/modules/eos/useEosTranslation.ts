import { SUPPORTED_LOCALES } from '@datropix/i18n';
import { eosResources } from '@datropix/i18n/eos';
import type { i18n as I18nInstance } from 'i18next';
import { useTranslation } from 'react-i18next';

/** Adds the lazy `eos` strings to an i18next instance once (they ship in the EOS chunks, not the shell). */
export function registerEosStrings(i18n: I18nInstance): void {
  for (const locale of SUPPORTED_LOCALES) {
    if (!i18n.hasResourceBundle(locale, 'eos')) i18n.addResourceBundle(locale, 'eos', eosResources[locale]);
  }
}

/** `useTranslation('eos')` for the end-of-service screens: makes sure the strings are there first. */
export function useEosTranslation() {
  const { i18n } = useTranslation();
  registerEosStrings(i18n);
  return useTranslation('eos');
}
