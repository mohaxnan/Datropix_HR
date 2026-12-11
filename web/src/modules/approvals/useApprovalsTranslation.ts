import { SUPPORTED_LOCALES } from '@datropix/i18n';
import { approvalsResources } from '@datropix/i18n/approvals';
import type { i18n as I18nInstance } from 'i18next';
import { useTranslation } from 'react-i18next';

/** Adds the lazy `approvals` strings to an i18next instance once (they ship in the approvals chunks, not the shell). */
export function registerApprovalsStrings(i18n: I18nInstance): void {
  for (const locale of SUPPORTED_LOCALES) {
    if (!i18n.hasResourceBundle(locale, 'approvals')) {
      i18n.addResourceBundle(locale, 'approvals', approvalsResources[locale]);
    }
  }
}

/** `useTranslation('approvals')` for the approvals screens: makes sure the strings are there first. */
export function useApprovalsTranslation() {
  const { i18n } = useTranslation();
  registerApprovalsStrings(i18n);
  return useTranslation('approvals');
}
