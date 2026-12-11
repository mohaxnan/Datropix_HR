import { SUPPORTED_LOCALES } from '@datropix/i18n';
import { leaveResources } from '@datropix/i18n/leave';
import type { i18n as I18nInstance } from 'i18next';
import { useTranslation } from 'react-i18next';

/** Adds the lazy `leave` strings to an i18next instance once (they ship in the leave chunks, not the shell). */
export function registerLeaveStrings(i18n: I18nInstance): void {
  for (const locale of SUPPORTED_LOCALES) {
    if (!i18n.hasResourceBundle(locale, 'leave')) {
      i18n.addResourceBundle(locale, 'leave', leaveResources[locale]);
    }
  }
}

/** `useTranslation('leave')` for the leave screens: makes sure the strings are there first. */
export function useLeaveTranslation() {
  const { i18n } = useTranslation();
  registerLeaveStrings(i18n);
  return useTranslation('leave');
}
