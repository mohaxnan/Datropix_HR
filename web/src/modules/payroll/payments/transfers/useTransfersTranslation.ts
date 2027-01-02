import { SUPPORTED_LOCALES } from '@datropix/i18n';
import { transfersResources } from '@datropix/i18n/transfers';
import { useTranslation } from 'react-i18next';
import { registerPayrollStrings } from '../../usePayrollTranslation';

/** The strings of the transfers (`transfers.…`) and, for what is not among them, those of payroll. */
export function useTransfersTranslation() {
  const { i18n } = useTranslation();
  registerPayrollStrings(i18n);
  for (const locale of SUPPORTED_LOCALES) {
    if (!i18n.hasResourceBundle(locale, 'transfers')) i18n.addResourceBundle(locale, 'transfers', transfersResources[locale]);
  }
  return useTranslation(['transfers', 'payroll'], { nsMode: 'fallback' });
}
