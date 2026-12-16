import { SUPPORTED_LOCALES } from '@datropix/i18n';
import { attachmentsResources } from '@datropix/i18n/attachments';
import { useTranslation } from 'react-i18next';

/** `useTranslation('attachments')`; the strings ship in the control's own chunk, not in the shell. */
export function useAttachmentsTranslation() {
  const { i18n } = useTranslation();
  for (const locale of SUPPORTED_LOCALES) {
    if (!i18n.hasResourceBundle(locale, 'attachments')) {
      i18n.addResourceBundle(locale, 'attachments', attachmentsResources[locale]);
    }
  }
  return useTranslation('attachments');
}
