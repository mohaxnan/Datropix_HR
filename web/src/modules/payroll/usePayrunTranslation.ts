import { SUPPORTED_LOCALES } from '@datropix/i18n';
import { payrunResources } from '@datropix/i18n/payrun';
import { useTranslation } from 'react-i18next';

/** `useTranslation('payrun')`: the later words of the run page and the timeline, in a file of their own because `payroll` is full. */
export function usePayrunTranslation() {
  const { i18n } = useTranslation();
  for (const locale of SUPPORTED_LOCALES) {
    if (!i18n.hasResourceBundle(locale, 'payrun')) i18n.addResourceBundle(locale, 'payrun', payrunResources[locale]);
  }
  return useTranslation('payrun');
}
