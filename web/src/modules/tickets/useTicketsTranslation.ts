import { SUPPORTED_LOCALES } from '@datropix/i18n';
import { ticketsResources } from '@datropix/i18n/tickets';
import { useTranslation } from 'react-i18next';

/** `useTranslation('tickets')` with the strings of the flight tickets in place: they load with these screens, not with the shell. */
export function useTicketsTranslation() {
  const { i18n } = useTranslation();
  for (const locale of SUPPORTED_LOCALES) {
    if (!i18n.hasResourceBundle(locale, 'tickets')) i18n.addResourceBundle(locale, 'tickets', ticketsResources[locale]);
  }
  return useTranslation('tickets');
}
