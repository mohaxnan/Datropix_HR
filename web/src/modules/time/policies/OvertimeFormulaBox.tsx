import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { InlineMessage } from '@/components/ui/field';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { formatUnits } from '@/modules/approvals/designer/formModel';
import { withNamesApart } from '@/modules/payroll/formula/formulaModel';
import { payrollApi } from '@/modules/payroll/payrollApi';
import { attendanceItemHref } from '@/modules/payroll/paySettings/items/itemPaths';
import { useScheduleTranslation } from '../useScheduleTranslation';
import { LEGAL_MINIMUM_BP, multiplierText } from './policyModel';

/** The hour of the example, in halalas: with the full wage, and with the basic wage alone. */
const EXAMPLE = { full: 2_500, basic: 1_250 };

/** How an hour of overtime is priced (`payroll::calc`): an hour of the full wage and (rate − 1) of an hour of the basic one. */
export const exampleHour = (multiplierBp: number): number => EXAMPLE.full + Math.round(((multiplierBp - 10_000) * EXAMPLE.basic) / 10_000);

/** «How overtime is worked out»: the formula, an example with the rate chosen now, and what the company prices the hour from. */
export function OvertimeFormulaBox({ multiplierBp }: { multiplierBp: number | null }) {
  const { t } = useScheduleTranslation();
  const { can } = usePermissions();
  const rate = multiplierBp !== null && multiplierBp >= LEGAL_MINIMUM_BP ? multiplierBp : null;
  const amount = (halalas: number) => t('policies.formula.amount', { amount: formatUnits(halalas, 2, true) });
  return (
    <InlineMessage tone="info">
      <p className="font-medium">{t('policies.formula.title')}</p>
      <p className="mt-1">{t('policies.formula.rule')}</p>
      {rate === null ? null : (
        <p className="mt-2">
          {t('policies.formula.example', { full: amount(EXAMPLE.full), basic: amount(EXAMPLE.basic), rate: multiplierText(rate), hour: amount(exampleHour(rate)) })}
        </p>
      )}
      {can(PERMISSION.payrollRunRead) ? <CurrentSetting /> : null}
    </InlineMessage>
  );
}

/** What the company set on the overtime item; a pay group can have its own. */
function CurrentSetting() {
  const { t, i18n } = useScheduleTranslation();
  const { can } = usePermissions();
  const client = useApiClient();
  const { state } = useApiLoad(() => payrollApi.attendanceItems(client, null), [client]);
  const item = state.status === 'ready' ? state.data.items.find((one) => one.code === 'OVERTIME') : undefined;
  const language = i18n.resolvedLanguage === 'en' ? 'en' : 'ar';
  const [part, ...others] = item?.base ?? [];
  const simple = part?.type === 'VARIABLE' && others.length === 0 && (part.key === 'FULL_PACKAGE' || part.key === 'BASIC_SALARY') ? part.key : null;
  return (
    <>
      <p className="mt-2">
        {state.status === 'loading'
          ? t('policies.formula.reading')
          : !item
            ? t('policies.formula.unknown')
            : t('policies.formula.now', { setting: simple ? t(`policies.formula.base.${simple}`) : withNamesApart(item.formula.sentence[language], language) })}
      </p>
      {item?.whole_formula ? <p className="mt-1">{t('policies.formula.whole')}</p> : null}
      {item ? <p className="mt-1">{t('policies.formula.groups')}</p> : null}
      {can(PERMISSION.payrollComponentManage) ? (
        // A new tab: what is typed in the form stays.
        <a href={attendanceItemHref('OVERTIME', '')} target="_blank" rel="noreferrer" className="mt-1 inline-block underline underline-offset-4">
          {t('policies.formula.open')}
        </a>
      ) : null}
    </>
  );
}
