import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { usePick } from '@/modules/approvals/approvalsUi';
import type { Vocabulary } from '@/modules/payroll/formula/formulaModel';
import { payrollApi } from '@/modules/payroll/payrollApi';
import { useEosTranslation } from '../useEosTranslation';
import { type SettlementFormulas, offCodes } from './settingsModel';

/**
 * The allowances that saved formulas name and that are switched off since, with their names and the mark. The server offers only those
 * in use, so their names are read from the pay items, and only when there is such a one. Who may not read those sees it without a name.
 */
export function useOffAllowances(now: SettlementFormulas | null): Vocabulary['items'] {
  const { t } = useEosTranslation();
  const pick = usePick();
  const client = useApiClient();
  const codes = now ? offCodes(now) : [];
  const any = codes.length > 0;
  const { state } = useApiLoad(async () => (any ? payrollApi.payItems(client, 'ALLOWANCE') : { data: { items: [], may_change: false }, response: new Response() }), [client, any]);
  // One that is off, or that was taken off the list of the ready ones.
  const items = state.status === 'ready' ? [...state.data.items, ...(state.data.removed_items ?? [])] : [];
  return new Map(
    codes.map((code) => {
      const item = items.find((one) => one.code === code);
      const name = item ? t('settings.formula.off.name', { name: pick(item.name_ar, item.name_en ?? '') }) : t('settings.formula.off.noName');
      return [code, { name_ar: name, name_en: name }];
    }),
  );
}
