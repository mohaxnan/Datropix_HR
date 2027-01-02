import { SUPPORTED_LOCALES } from '@datropix/i18n';
import { tripsResources } from '@datropix/i18n/trips';
import { useTranslation } from 'react-i18next';

/** `useTranslation('trips')` with the strings of the business trips in place: they load with these screens, not with the shell. */
export function useTripsTranslation() {
  const { i18n } = useTranslation();
  for (const locale of SUPPORTED_LOCALES) {
    if (!i18n.hasResourceBundle(locale, 'trips')) i18n.addResourceBundle(locale, 'trips', tripsResources[locale]);
  }
  return useTranslation('trips');
}
