import { currentLocale } from '@/app/i18n';
import type { PayItem, RemovedPayItem } from '../../payrollTypes';
import { usePayrollTranslation } from '../../usePayrollTranslation';

/** The name of a pay item in the language of the page. */
export function useItemName() {
  const { i18n } = usePayrollTranslation();
  const english = currentLocale(i18n) === 'en';
  return (item: Pick<PayItem, 'name_ar' | 'name_en'>) => (english ? (item.name_en ?? item.name_ar) : item.name_ar);
}

/** What an item is for: in the words of the company, else in ours where the server has some. */
export function useItemAbout() {
  const { i18n } = usePayrollTranslation();
  const english = currentLocale(i18n) === 'en';
  return {
    ready: (item: PayItem): string | null => (english ? item.ready_description_en : null) ?? item.ready_description_ar ?? null,
    removed: (item: RemovedPayItem): string | null => (english ? item.description_en : null) ?? item.description_ar,
    of(item: PayItem): string | null {
      return item.description ?? this.ready(item);
    },
  };
}
