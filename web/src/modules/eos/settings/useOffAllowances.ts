import { usePick } from '@/modules/approvals/approvalsUi';
import type { Vocabulary } from '@/modules/payroll/formula/formulaModel';
import { useEosTranslation } from '../useEosTranslation';
import { type SettlementFormulas, offCodes } from './settingsModel';

/**
 * The allowances that saved formulas name and that are switched off since, with the names the server sends for them and the mark: to
 * show a saved formula, never to offer them. One it sends no name for is said to be switched off, without its code.
 */
export function useOffAllowances(): (now: Pick<SettlementFormulas, 'formulas' | 'groups' | 'items_off'>) => Vocabulary['items'] {
  const { t } = useEosTranslation();
  const pick = usePick();
  return (now) =>
    new Map(
      offCodes(now).map((code) => {
        const item = now.items_off?.find((one) => one.code === code);
        const name = item ? t('settings.formula.off.name', { name: pick(item.name_ar, item.name_en) }) : t('settings.formula.off.noName');
        return [code, { name_ar: name, name_en: name }];
      }),
    );
}
