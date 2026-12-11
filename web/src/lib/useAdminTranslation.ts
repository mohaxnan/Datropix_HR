import { SUPPORTED_LOCALES } from '@datropix/i18n';
import { adminResources } from '@datropix/i18n/admin';
import type { i18n as I18nInstance } from 'i18next';
import { useTranslation } from 'react-i18next';

/** Adds the lazy `admin` strings to an i18next instance once (they ship with the admin pages, not the shell). */
export function registerAdminStrings(i18n: I18nInstance): void {
  for (const locale of SUPPORTED_LOCALES) {
    if (!i18n.hasResourceBundle(locale, 'admin')) {
      i18n.addResourceBundle(locale, 'admin', adminResources[locale]);
    }
  }
}

/** `useTranslation('admin')` for the company admin pages: makes sure the strings are there first. */
export function useAdminTranslation() {
  const { i18n } = useTranslation();
  registerAdminStrings(i18n);
  return useTranslation('admin');
}
