import { SUPPORTED_LOCALES } from '@datropix/i18n';
import { rolesResources } from '@datropix/i18n/roles';
import type { i18n as I18nInstance } from 'i18next';
import { useTranslation } from 'react-i18next';

/** Adds the lazy `roles` strings to an i18next instance once (they ship with the roles screens, not the shell). */
export function registerRolesStrings(i18n: I18nInstance): void {
  for (const locale of SUPPORTED_LOCALES) {
    if (!i18n.hasResourceBundle(locale, 'roles')) i18n.addResourceBundle(locale, 'roles', rolesResources[locale]);
  }
}

/** `useTranslation('roles')` for the roles and permissions screens: makes sure the strings are there first. */
export function useRolesTranslation() {
  const { i18n } = useTranslation();
  registerRolesStrings(i18n);
  return useTranslation('roles');
}
