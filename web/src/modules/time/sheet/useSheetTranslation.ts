import { SUPPORTED_LOCALES } from '@datropix/i18n';
import { sheetResources } from '@datropix/i18n/sheet';
import type { i18n as I18nInstance } from 'i18next';
import { useTranslation } from 'react-i18next';

/** Adds the lazy `sheet` strings to an i18next instance once (they ship in the sheet's chunk, not the shell). */
export function registerSheetStrings(i18n: I18nInstance): void {
  for (const locale of SUPPORTED_LOCALES) {
    if (!i18n.hasResourceBundle(locale, 'sheet')) i18n.addResourceBundle(locale, 'sheet', sheetResources[locale]);
  }
}

/** `useTranslation('sheet')` for the monthly attendance sheet: makes sure the strings are there first. */
export function useSheetTranslation() {
  const { i18n } = useTranslation();
  registerSheetStrings(i18n);
  return useTranslation('sheet');
}
