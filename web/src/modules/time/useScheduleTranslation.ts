import { SUPPORTED_LOCALES } from '@datropix/i18n';
import { scheduleResources } from '@datropix/i18n/schedule';
import type { i18n as I18nInstance } from 'i18next';
import { useTranslation } from 'react-i18next';

/** Adds the lazy `schedule` strings to an i18next instance once (they ship with the shifts & roster screens). */
export function registerScheduleStrings(i18n: I18nInstance): void {
  for (const locale of SUPPORTED_LOCALES) {
    if (!i18n.hasResourceBundle(locale, 'schedule')) i18n.addResourceBundle(locale, 'schedule', scheduleResources[locale]);
  }
}

/** `useTranslation('schedule')` for the work patterns, roster, special cases and my schedule screens. */
export function useScheduleTranslation() {
  const { i18n } = useTranslation();
  registerScheduleStrings(i18n);
  return useTranslation('schedule');
}
