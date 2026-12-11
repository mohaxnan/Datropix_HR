import { SUPPORTED_LOCALES } from '@datropix/i18n';
import { todayResources } from '@datropix/i18n/today';
import type { i18n as I18nInstance } from 'i18next';
import { useTranslation } from 'react-i18next';
import { registerPeopleStrings } from '@/modules/people/usePeopleTranslation';

/** Adds the lazy `today` strings (and the `people` ones the cards reuse: document types, expiry badges) once. */
export function registerTodayStrings(i18n: I18nInstance): void {
  registerPeopleStrings(i18n);
  for (const locale of SUPPORTED_LOCALES) {
    if (!i18n.hasResourceBundle(locale, 'today')) i18n.addResourceBundle(locale, 'today', todayResources[locale]);
  }
}

/** `useTranslation('today')` for the board: makes sure the strings are there first. */
export function useTodayTranslation() {
  const { i18n } = useTranslation();
  registerTodayStrings(i18n);
  return useTranslation('today');
}
