import type { Schemas } from '@datropix/api-client';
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

type Base = 'FULL_PACKAGE' | 'BASIC_SALARY';
type OvertimeItem = Schemas['AttendanceItem'];

/** What the rate gives for an hour priced from `base`, and what is paid: never less than the law gives (`payroll::calc::least_overtime`). */
export function exampleHour(multiplierBp: number, base: Base): { own: number; paid: number } {
  const share = (bp: number) => Math.round((bp * EXAMPLE.basic) / 10_000);
  const own = (base === 'FULL_PACKAGE' ? EXAMPLE.full : EXAMPLE.basic) + share(multiplierBp - 10_000);
  return { own, paid: Math.max(own, EXAMPLE.full + share(LEGAL_MINIMUM_BP - 10_000)) };
}

/** The wage the hour is priced from when it is one of the two alone; null: something else. */
function plainBase(item: OvertimeItem | undefined): Base | null {
  const [part, ...others] = item?.base ?? [];
  return part?.type === 'VARIABLE' && others.length === 0 && (part.key === 'FULL_PACKAGE' || part.key === 'BASIC_SALARY') ? part.key : null;
}

/** «How overtime is worked out»: the formula, the least it pays, an example with the rate chosen now, and the company's setting. */
export function OvertimeFormulaBox({ multiplierBp }: { multiplierBp: number | null }) {
  const { t, i18n } = useScheduleTranslation();
  const { can } = usePermissions();
  const client = useApiClient();
  const mayRead = can(PERMISSION.payrollRunRead);
  const { state } = useApiLoad(async () => (mayRead ? payrollApi.attendanceItems(client, null) : { data: null, response: new Response() }), [client, mayRead]);
  const item = state.status === 'ready' ? state.data?.items.find((one) => one.code === 'OVERTIME') : undefined;
  const base = plainBase(item);
  const rate = multiplierBp !== null && multiplierBp >= LEGAL_MINIMUM_BP ? multiplierBp : null;
  const amount = (halalas: number) => t('policies.formula.amount', { amount: formatUnits(halalas, 2, true) });
  const figures = { full: amount(EXAMPLE.full), basic: amount(EXAMPLE.basic) };
  const language = i18n.resolvedLanguage === 'en' ? 'en' : 'ar';
  // The example is of the rule: not for a formula of the company's own.
  const example = (of: number) => {
    const { own, paid } = exampleHour(of, base ?? 'FULL_PACKAGE');
    return base === 'BASIC_SALARY'
      ? t('policies.formula.exampleBasic', { ...figures, rate: multiplierText(of), own: amount(own), hour: amount(paid) })
      : t('policies.formula.example', { ...figures, rate: multiplierText(of), hour: amount(paid) });
  };
  return (
    <InlineMessage tone="info">
      <p className="font-medium">{t('policies.formula.title')}</p>
      <p className="mt-1">{t('policies.formula.rule')}</p>
      <p className="mt-1">{t('policies.formula.least')}</p>
      {rate === null || item?.whole_formula || (mayRead && state.status === 'loading') ? null : <p className="mt-2">{example(rate)}</p>}
      {mayRead ? (
        <p className="mt-2">
          {state.status === 'loading'
            ? t('policies.formula.reading')
            : !item
              ? t('policies.formula.unknown')
              : t('policies.formula.now', { setting: base ? t(`policies.formula.base.${base}`) : withNamesApart(item.formula.sentence[language], language) })}
        </p>
      ) : null}
      {item?.whole_formula ? <p className="mt-1">{t('policies.formula.whole')}</p> : null}
      {item ? <p className="mt-1">{t('policies.formula.groups')}</p> : null}
      {mayRead && can(PERMISSION.payrollComponentManage) ? (
        // A new tab: what is typed in the form stays.
        <a href={attendanceItemHref('OVERTIME', '')} target="_blank" rel="noreferrer" className="mt-1 inline-block underline underline-offset-4">
          {t('policies.formula.open')}
        </a>
      ) : null}
    </InlineMessage>
  );
}
