import { currentLocale } from '@/app/i18n';
import type { PayItem } from '../../payrollTypes';
import { usePayrollTranslation } from '../../usePayrollTranslation';

/** The name of a pay item in the language of the page. */
export function useItemName() {
  const { i18n } = usePayrollTranslation();
  const english = currentLocale(i18n) === 'en';
  return (item: Pick<PayItem, 'name_ar' | 'name_en'>) => (english ? (item.name_en ?? item.name_ar) : item.name_ar);
}
