import { useDateFormatters } from '@/lib/date';
import { useAdminTranslation } from '@/lib/useAdminTranslation';
import { usePick } from '@/modules/approvals/approvalsUi';
import type { EosRules, EosRulesVersion } from './eosRulesModel';

/** Basis points → "9.75 %" (Western digits, like every amount). */
export function percentOf(basisPoints: number): string {
  return `${Number((basisPoints / 100).toFixed(2))} %`;
}

/** "From 2 years: 1/3 of the award". */
export function useTierText() {
  const { t } = useAdminTranslation();
  return ({ min_years, numerator, denominator, exceeding }: EosRules['resignation_tiers'][number]) => {
    const part = numerator === 0 ? '_none' : numerator === denominator ? '_whole' : '';
    return t(`hub.eos.tier${exceeding ? '_exceeding' : ''}${part}`, { years: min_years, share: `${numerator}/${denominator}` });
  };
}

/** Why a version was corrected, when and by whom. */
export function CorrectedBy({ version }: { version: EosRulesVersion }) {
  const { t } = useAdminTranslation();
  const dates = useDateFormatters();
  const pick = usePick();
  return (
    <div className="text-sm">
      <p className="text-muted-foreground">
        {version.created_by ? t('hub.eos.correct.by', { date: dates.instant(version.created_at), name: pick(version.created_by.full_name_ar, version.created_by.full_name_en) }) : t('hub.eos.correct.on', { date: dates.instant(version.created_at) })}
      </p>
      <p className="break-words whitespace-pre-line">{version.correction_reason}</p>
    </div>
  );
}

/** The values of a version in words. */
export function RulesText({ rules, part }: { rules: EosRules; part?: 'eos' | 'leave' }) {
  const { t } = useAdminTranslation();
  const tierText = useTierText();
  const components = (list: readonly string[]) =>
    t('hub.eos.wage_of', { list: list.map((c) => t(`hub.eos.component.${c}`)).join(t('settings.list_separator')) });
  return (
    <>
      <dl className="flex flex-col gap-1 text-sm">
        {part === 'leave' ? null : (
          <>
            <div className="flex flex-wrap gap-2">
              <dt className="text-muted-foreground">{t('hub.eos.first_period', { years: rules.first_years })}</dt>
              <dd>{t('hub.eos.rate', { percent: percentOf(rules.first_rate_bp) })}</dd>
            </div>
            <div className="flex flex-wrap gap-2">
              <dt className="text-muted-foreground">{t('hub.eos.after')}</dt>
              <dd>{t('hub.eos.rate', { percent: percentOf(rules.after_rate_bp) })}</dd>
            </div>
            <div className="flex flex-wrap gap-2">
              <dt className="text-muted-foreground">{t('hub.eos.days_per_year')}</dt>
              <dd>{rules.days_per_year}</dd>
            </div>
            <div className="flex flex-wrap gap-2">
              <dt className="text-muted-foreground">{t('hub.eos.wage')}</dt>
              <dd>{components(rules.wage_components)}</dd>
            </div>
          </>
        )}
        {part === 'eos' ? null : (
          <div className="flex flex-wrap gap-2">
            <dt className="text-muted-foreground">{t('hub.eos.leave_wage')}</dt>
            <dd>
              {components(rules.leave_wage_components)}
              <span className="block">{t('hub.eos.leave_days', { days: rules.leave_days_per_month })}</span>
            </dd>
          </div>
        )}
      </dl>
      {part === 'leave' ? null : (
        <>
          <div className="flex flex-col gap-1 text-sm">
            <h4 className="font-medium">{t('hub.eos.tiers')}</h4>
            <ul className="list-inside list-disc">
              {rules.resignation_tiers.map((tier) => (
                <li key={`${tier.min_years}-${tier.exceeding ? 'x' : 'i'}`}>
                  {tierText(tier)}
                </li>
              ))}
            </ul>
          </div>
          <div className="flex flex-col gap-1 text-sm">
            <h4 className="font-medium">{t('hub.eos.awards')}</h4>
            <dl className="grid grid-cols-1 gap-x-6 gap-y-1 sm:grid-cols-2">
              {Object.entries(rules.awards).map(([reason, policy]) => (
                <div key={reason} className="flex flex-wrap gap-2">
                  <dt className="text-muted-foreground">{t(`hub.eos.reason.${reason}`, { defaultValue: reason })}</dt>
                  <dd>{t(`hub.eos.policy.${String(policy)}`, { defaultValue: String(policy) })}</dd>
                </div>
              ))}
            </dl>
          </div>
        </>
      )}
    </>
  );
}
