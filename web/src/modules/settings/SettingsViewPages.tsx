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
import { useRuleValueName } from '@/modules/eos/useRuleValueName';
import { EosRuleDialog } from './EosRuleDialog';
import { replacedBy, standing } from './eosRulesModel';
import { CorrectedBy, percentOf, RulesText } from './eosRulesText';
import { type CommissionChoice, GosiRateDialog, REGIMES, choiceEnds, versionOn } from './GosiRateDialog';
import { type SectionDef, rememberRecent } from './settingsSections';
import { SectionHeader, SectionLinks } from './settingsUi';

type GosiRate = Schemas['GosiRate'];

/** The server writes this on the rates a new company starts with (`payroll::gosi`): said in the reader's language. A note somebody typed stays as it is. */
const SEEDED_NOTE = 'Commonly published rate seeded by the system: verify against GOSI before production use.';
type EosRulesVersion = Schemas['EosRulesVersion'];

interface ViewProps {
  def: SectionDef;
  /** Inside a page with a head of its own (the payroll settings, T-0280), whose menu has the links as well. */
  framed?: boolean;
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
  /** The choice on the commission that was just saved for one scheme: the others can have it too, each as a version of its own. */
  const [choice, setChoice] = useState<Omit<CommissionChoice, 'regime'> | null>(null);
  const [start, setStart] = useState<CommissionChoice>();
  const others = choice && state.status === 'ready' ? REGIMES.filter((regime) => (versionOn(state.data.items, regime, choice.effective_from)?.counts_commission ?? choice.counts_commission) !== choice.counts_commission) : [];
  // A scheme has one version a day: where there is one from that same day, another would be refused.
  const sameDay = choice && state.status === 'ready' ? others.filter((regime) => versionOn(state.data.items, regime, choice.effective_from)?.effective_from === choice.effective_from) : [];
  const offered = others.filter((regime) => !sameDay.includes(regime));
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
              setChoice(null);
              setStart(undefined);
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
      {choice && others.length > 0 && !adding ? (
        <InlineMessage tone="info" className="mb-4 flex flex-col items-start gap-2.5">
          {offered.length > 0 ? <p>{t(`hub.gosi.commission.${choice.counts_commission ? 'othersOff' : 'othersOn'}`, { date: dates.civil(choice.effective_from) })}</p> : null}
          {sameDay.map((regime) => (
            <p key={regime}>{t(`hub.gosi.commission.${choice.counts_commission ? 'sameDayOff' : 'sameDayOn'}`, { regime: t(`hub.gosi.regime.${regime}`), date: dates.civil(choice.effective_from) })}</p>
          ))}
          <div className="flex flex-wrap gap-2">
            {offered.map((regime) => (
              <Button
                key={regime}
                type="button"
                variant="outline"
                size="sm"
                className="max-md:h-11"
                onClick={() => {
                  setStart({ ...choice, regime });
                  setAdding(true);
                }}
              >
                {t('hub.gosi.commission.addFor', { regime: t(`hub.gosi.regime.${regime}`) })}
              </Button>
            ))}
            <Button type="button" variant="ghost" size="sm" className="max-md:h-11" onClick={() => setChoice(null)}>
              {t('hub.gosi.commission.leave')}
            </Button>
          </div>
        </InlineMessage>
      ) : null}
      {adding && state.status === 'ready' ? (
        <GosiRateDialog
          start={start}
          rates={state.data.items}
          today={today}
          onClose={() => setAdding(false)}
          onFresh={(items) => setData({ items })}
          onSaved={(items, saved) => {
            setAdding(false);
            const ends = choiceEnds(items ?? state.data.items, saved);
            setAdded(
              [
                t('hub.gosi.add.saved', { regime: t(`hub.gosi.regime.${saved.regime}`), date: dates.civil(saved.effective_from) }),
                ends ? t(`hub.gosi.commission.${ends.counts_commission ? 'laterOn' : 'laterOff'}`, { date: dates.civil(ends.effective_from) }) : '',
              ]
                .join(' ')
                .trim(),
            );
            if (versionOn(state.data.items, saved.regime, saved.effective_from)?.counts_commission !== saved.counts_commission) setChoice({ effective_from: saved.effective_from, counts_commission: saved.counts_commission });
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
                <div className="flex flex-wrap gap-2 sm:col-span-2">
                  <dt className="text-muted-foreground">{t('hub.gosi.col.commission')}</dt>
                  <dd>{t(`hub.gosi.commission.${rate.counts_commission ? 'counts' : 'countsNot'}`)}</dd>
                </div>
                {rate.branches?.length ? (
                  <div className="flex flex-wrap gap-2 sm:col-span-2">
                    <dt className="text-muted-foreground">{t('hub.gosi.col.branches')}</dt>
                    <dd>
                      <ul className="flex flex-col gap-1">
                        {rate.branches.map((one) => (
                          <li key={one.branch}>
                            {t('hub.gosi.branch.line', { branch: t(`hub.gosi.branch.${one.branch}`), employee: percentOf(one.employee_rate_bp), employer: percentOf(one.employer_rate_bp) })}
                          </li>
                        ))}
                      </ul>
                    </dd>
                  </div>
                ) : null}
                {rate.note ? (
                  <div className="flex flex-wrap gap-2 sm:col-span-2">
                    <dt className="text-muted-foreground">{t('hub.gosi.col.note')}</dt>
                    <dd className="min-w-0 break-words">{rate.note === SEEDED_NOTE ? t('hub.gosi.seeded') : rate.note}</dd>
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
