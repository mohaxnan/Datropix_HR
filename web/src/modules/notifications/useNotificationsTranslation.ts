import { SUPPORTED_LOCALES } from '@datropix/i18n';
import { notificationsResources } from '@datropix/i18n/notifications';
import type { i18n as I18nInstance } from 'i18next';
import { useTranslation } from 'react-i18next';
import { registerLettersStrings } from '@/modules/letters/useLettersTranslation';
import { registerPeopleStrings } from '@/modules/people/usePeopleTranslation';

/**
 * Adds the lazy `notifications` strings once (and the `people` / `letters` ones the sentences reuse:
 * document types, letter types). They ship in the notifications chunks, not the shell.
 */
export function registerNotificationsStrings(i18n: I18nInstance): void {
  registerPeopleStrings(i18n);
  registerLettersStrings(i18n);
  for (const locale of SUPPORTED_LOCALES) {
    if (!i18n.hasResourceBundle(locale, 'notifications')) {
      i18n.addResourceBundle(locale, 'notifications', notificationsResources[locale]);
    }
  }
}

/** `useTranslation('notifications')`: makes sure the strings are there first. */
export function useNotificationsTranslation() {
  const { i18n } = useTranslation();
  registerNotificationsStrings(i18n);
  return useTranslation('notifications');
}
