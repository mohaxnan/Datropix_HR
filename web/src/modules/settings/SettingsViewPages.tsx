import type { Schemas } from '@datropix/api-client';
import { PlusIcon } from 'lucide-react';
import { useEffect, useState } from 'react';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { useAdminTranslation } from '@/lib/useAdminTranslation';
import { formatSar } from '@/modules/payroll/payrollModel';
import { usePick } from '@/modules/approvals/approvalsUi';
import { useRuleValueName } from '@/modules/eos/useRuleValueName';
import { EosRuleDialog } from './EosRuleDialog';
import { replacedBy, standing } from './eosRulesModel';
import { GosiRateDialog } from './GosiRateDialog';
import { type SectionDef, rememberRecent } from './settingsSections';
import { SectionHeader, SectionLinks } from './settingsUi';

type GosiRate = Schemas['GosiRate'];
type EosRulesVersion = Schemas['EosRulesVersion'];

interface ViewProps {
  def: SectionDef;
  /** Inside a page with a head of its own (the payroll settings, T-0280), whose menu has the links as well. */
  framed?: boolean;
}

/** Basis points → "9.75 %" (Western digits, like every amount). */
export function percentOf(basisPoints: number): string {
  return `${Number((basisPoints / 100).toFixed(2))} %`;
}

/** "2/3" for a resignation tier share. */
function share(numerator: number, denominator: number): string {
  return `${numerator}/${denominator}`;
}

function VerifyBadge({ label }: { label: string }) {
  return (
    <span className="rounded-badge border border-warning-border bg-warning-bg px-2 py-0.5 text-xs font-medium text-warning-fg">
      {label}
    </span>
  );
}

/**
 * `/admin/settings/pay-components` — GOSI rates per regime (versioned data, `GET /v1/payroll/gosi-rates`).
 * A new version is added by who may change the pay components (T-0280 S2); versions are never changed.
 */
export function GosiRatesPage({ def, framed = false }: ViewProps) {
  const { t } = useAdminTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const { can } = usePermissions();
  const today = useTodayCivilDate();
  const { state, reload, setData } = useApiLoad(() => client.GET('/v1/payroll/gosi-rates'), [client]);
  const [adding, setAdding] = useState(false);
  const [added, setAdded] = useState<string | null>(null);
  useEffect(() => rememberRecent('SOCIAL_INSURANCE'), []);

  return (
    <>
      {framed ? null : <SectionHeader def={def} />}
      <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
        <div className="min-w-0">
          <h2 className="mb-2 text-lg font-semibold">{t('hub.gosi.title')}</h2>
          <p className="text-sm text-muted-foreground">{t('hub.gosi.intro')}</p>
        </div>
        {state.status === 'ready' && can(PERMISSION.payrollComponentManage) ? (
          <Button
            type="button"
            variant="outline"
            className="max-md:h-11"
            onClick={() => {
              setAdded(null);
              setAdding(true);
            }}
          >
            <PlusIcon aria-hidden="true" />
            {t('hub.gosi.add.open')}
          </Button>
        ) : null}
      </div>
      <div role="status" aria-live="polite">
        {added ? (
          <InlineMessage tone="success" className="mb-4">
            {added}
          </InlineMessage>
        ) : null}
      </div>
      {adding && state.status === 'ready' ? (
        <GosiRateDialog
          rates={state.data.items}
          today={today}
          onClose={() => setAdding(false)}
          onFresh={(items) => setData({ items })}
          onSaved={(items, saved) => {
            setAdding(false);
            setAdded(t('hub.gosi.add.saved', { regime: t(`hub.gosi.regime.${saved.regime}`), date: dates.civil(saved.effective_from) }));
            if (items) setData({ items });
            else reload();
          }}
        />
      ) : null}
      {state.status === 'loading' ? <LoadingState lines={4} /> : null}
      {state.status === 'failed' ? <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={3} /> : null}
      {state.status === 'ready' && state.data.items.length === 0 ? (
        <EmptyState headingLevel={3} title={t('hub.gosi.empty')} />
      ) : null}
      {state.status === 'ready' && state.data.items.length > 0 ? (
        <ul className="flex flex-col gap-3">
          {state.data.items.map((rate: GosiRate) => (
            <li key={rate.id} className="flex flex-col gap-2 rounded-card border border-border bg-card p-4">
              <div className="flex flex-wrap items-center gap-2">
                <span className="font-medium">{t(`hub.gosi.regime.${rate.regime}`)}</span>
                {rate.needs_verification ? <VerifyBadge label={t('hub.gosi.verify')} /> : null}
              </div>
              <dl className="grid grid-cols-1 gap-x-6 gap-y-1 text-sm sm:grid-cols-2">
                <div className="flex flex-wrap gap-2">
                  <dt className="text-muted-foreground">{t('hub.gosi.col.from')}</dt>
                  <dd>{dates.civil(rate.effective_from)}</dd>
                </div>
                <div className="flex flex-wrap gap-2">
                  <dt className="text-muted-foreground">{t('hub.gosi.col.employee')}</dt>
                  <dd dir="ltr">{percentOf(rate.employee_rate_bp)}</dd>
                </div>
                <div className="flex flex-wrap gap-2">
                  <dt className="text-muted-foreground">{t('hub.gosi.col.employer')}</dt>
                  <dd dir="ltr">{percentOf(rate.employer_rate_bp)}</dd>
                </div>
                <div className="flex flex-wrap gap-2">
                  <dt className="text-muted-foreground">{t('hub.gosi.col.wage')}</dt>
                  <dd>{t('hub.gosi.wage_range', { min: formatSar(rate.min_wage), max: formatSar(rate.max_wage) })}</dd>
                </div>
                {rate.note ? (
                  <div className="flex flex-wrap gap-2 sm:col-span-2">
                    <dt className="text-muted-foreground">{t('hub.gosi.col.note')}</dt>
                    <dd className="min-w-0 break-words">{rate.note}</dd>
                  </div>
                ) : null}
              </dl>
            </li>
          ))}
        </ul>
      ) : null}
      {framed ? null : <SectionLinks def={def} />}
    </>
  );
}

/** Why a version was corrected, when and by whom. */
function CorrectedBy({ version }: { version: EosRulesVersion }) {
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
function RulesText({ rules, part }: { rules: EosRulesVersion['rules']; part?: 'eos' | 'leave' }) {
  const { t } = useAdminTranslation();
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
                        {t(`${tier.exceeding ? 'hub.eos.tier_exceeding' : 'hub.eos.tier'}${tier.numerator === 0 ? '_none' : tier.numerator === tier.denominator ? '_whole' : ''}`, {
                          years: tier.min_years,
                          share: share(tier.numerator, tier.denominator),
                        })}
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

/**
 * `/admin/settings/eos` — end-of-service rules by version (`GET /v1/eos/rules`), newest first; the version
 * in force today is marked. Whoever has `eos.rule.manage` adds a version or corrects
 * one for its own day (T-0290); none is ever changed, and what was corrected stays readable under its correction.
 */
export function EosRulesPage({
  def,
  framed = false,
  part,
}: ViewProps & {
  /** Only the reward, or only the wage of leave that is paid out (the two tabs of the payroll settings); none = all of it. */
  part?: 'eos' | 'leave';
}) {
  const { t } = useAdminTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const { can } = usePermissions();
  const valueName = useRuleValueName();
  const mayAdd = can(PERMISSION.eosRuleManage);
  const [adding, setAdding] = useState<{ correct?: EosRulesVersion } | null>(null);
  const [added, setAdded] = useState<string | null>(null);
  const { state, reload, setData } = useApiLoad(() => client.GET('/v1/eos/rules'), [client]);
  useEffect(() => rememberRecent(def.section), [def.section]);
  const today = useTodayCivilDate();

  const versions: EosRulesVersion[] = state.status === 'ready' ? standing(state.data.items).reverse() : [];
  const inForce = versions.find((version) => version.effective_from <= today)?.id;
  const open = (correct?: EosRulesVersion) => {
    setAdded(null);
    setAdding({ correct });
  };

  return (
    <>
      {framed ? null : <SectionHeader def={def} />}
      <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
        <div className="min-w-0">
          <h2 className="mb-2 text-lg font-semibold">{t(part === 'leave' ? 'hub.eos.leave_title' : 'hub.eos.title')}</h2>
          <p className="text-sm text-muted-foreground">{t(part === 'leave' ? 'hub.eos.leave_intro' : 'hub.eos.intro')}</p>
        </div>
        {state.status === 'ready' && mayAdd ? (
          <Button
            type="button"
            variant="outline"
            className="max-md:h-11"
            onClick={() => open()}
          >
            <PlusIcon aria-hidden="true" />
            {t('hub.eos.add.open')}
          </Button>
        ) : null}
      </div>
      <div role="status" aria-live="polite">
        {added ? (
          <InlineMessage tone="success" className="mb-4">
            {added}
          </InlineMessage>
        ) : null}
      </div>
      {adding && state.status === 'ready' ? (
        <EosRuleDialog
          versions={state.data.items}
          today={today}
          correct={adding.correct}
          onClose={() => setAdding(null)}
          onFresh={(items) => setData({ items })}
          onSaved={(items, saved) => {
            setAdding(null);
            setAdded(t(saved.replaces_id ? 'hub.eos.correct.saved' : 'hub.eos.add.saved', { date: dates.civil(saved.effective_from) }));
            if (items) setData({ items });
            else reload();
          }}
        />
      ) : null}
      {state.status === 'loading' ? <LoadingState lines={6} /> : null}
      {state.status === 'failed' ? <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={3} /> : null}
      {state.status === 'ready' && versions.length === 0 ? <EmptyState headingLevel={3} title={t('hub.eos.empty')} /> : null}
      <ul className="flex flex-col gap-4">
        {versions.map((version) => {
          const { id, effective_from, rules, needs_verification, below_law, correction_reason } = version;
          const replaced = state.status === 'ready' ? replacedBy(state.data.items, version) : [];
          return (
          <li key={id} className="flex flex-col gap-3 rounded-card border border-border bg-card p-4">
            <div className="flex flex-wrap items-center gap-2">
              <h3 className="font-semibold">{t('hub.eos.version', { date: dates.civil(effective_from) })}</h3>
              {id === inForce ? (
                <span className="rounded-badge border border-success-border bg-success-bg px-2 py-0.5 text-xs font-medium text-success-fg">
                  {t('hub.eos.current')}
                </span>
              ) : null}
              {needs_verification ? <VerifyBadge label={t('hub.eos.verify')} /> : null}
            </div>
            {below_law?.length ? (
              <InlineMessage tone="warning">
                <p>{t('hub.eos.below')}</p>
                <ul className="list-disc ps-5">
                  {below_law.map(({ field, article }) => (
                    <li key={field}>{t('hub.eos.below_item', { value: valueName(field), article })}</li>
                  ))}
                </ul>
              </InlineMessage>
            ) : null}
            {correction_reason ? <CorrectedBy version={version} /> : null}
            <RulesText rules={rules} part={part} />
            {replaced.length > 0 ? (
              <details className="text-sm">
                <summary className="cursor-pointer font-medium max-md:py-3">{t('hub.eos.correct.before', { count: replaced.length })}</summary>
                <ol className="mt-3 flex flex-col gap-4">
                  {replaced.map((one) => (
                    <li key={one.id} className="flex flex-col gap-3 border-s-2 border-border ps-4">
                      {one.correction_reason ? <CorrectedBy version={one} /> : <p className="font-medium">{t('hub.eos.correct.written', { date: dates.instant(one.created_at) })}</p>}
                      <RulesText rules={one.rules} part={part} />
                    </li>
                  ))}
                </ol>
              </details>
            ) : null}
            {mayAdd ? (
              <Button type="button" variant="outline" size="sm" className="self-start max-md:h-11" aria-label={t('hub.eos.correct.openOf', { date: dates.civil(effective_from) })} onClick={() => open(version)}>
                {t('hub.eos.correct.open')}
              </Button>
            ) : null}
          </li>
          );
        })}
      </ul>
      {mayAdd ? null : <InlineMessage className="mt-4">{t('hub.eos.who')}</InlineMessage>}
      {framed ? null : <SectionLinks def={def} />}
    </>
  );
}
