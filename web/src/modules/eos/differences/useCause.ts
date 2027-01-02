import { useSheetTranslation } from '@/modules/time/sheet/useSheetTranslation';
import type { SettlementDifferenceLine } from './differencesModel';

/** Why the day changed, in the words of its attendance sheet. */
export function useCause() {
  const { t } = useSheetTranslation();
  return (line: SettlementDifferenceLine) => t(`diff.cause.${line.cause}`, { defaultValue: t('diff.cause.other') });
}
