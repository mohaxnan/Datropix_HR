import { ChevronLeftIcon, ChevronRightIcon, CircleAlertIcon, CircleCheckIcon, InfoIcon, UsersIcon } from 'lucide-react';
import type { ReactNode } from 'react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { InlineMessage, focusRingClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { cn } from '@/lib/utils';
import { PEOPLE_PATHS } from '../paths';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { structureApi } from './structureApi';
import { companyNumbers, gapCount, shownGaps } from './structureModel';

/** `/people/structure` — the structure in numbers and what it is missing; each gap opens its list (T-0263 S1). */
export function StructurePage() {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { state, reload } = useApiLoad(() => structureApi.overview(client), [client]);

  return (
    <>
      <PageHeader title={t('structure.title')} subtitle={t('structure.subtitle')} />
      {state.status === 'loading' ? (
        <LoadingState lines={4} label={t('structure.loading')} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} />
      ) : state.data.employees === 0 ? (
        <EmptyState
          icon={UsersIcon}
          title={t('structure.emptyTitle')}
          description={t(state.data.limited ? 'structure.emptyLimited' : 'structure.empty')}
        />
      ) : (
        <div className="flex flex-col gap-6">
          {state.data.limited ? (
            <InlineMessage tone="info" role="status">
              {t('structure.limited')}
            </InlineMessage>
          ) : null}
          <section aria-labelledby="structure-numbers">
            <h2 id="structure-numbers" className="mb-3 text-base font-semibold">
              {t('structure.numbers')}
            </h2>
            <ul className="grid grid-cols-2 gap-3 md:grid-cols-4">
              <NumberTile label={t('structure.number.employees')} value={state.data.employees} href={PEOPLE_PATHS.employees} />
              {companyNumbers(state.data).map(({ key, value }) => (
                <NumberTile key={key} label={t(`structure.number.${key}`)} value={value} href={NUMBER_LINKS[key]} />
              ))}
            </ul>
          </section>
          <section aria-labelledby="structure-gaps">
            <h2 id="structure-gaps" className="mb-1 text-base font-semibold">
              {t('structure.gaps')}
            </h2>
            <p className="mb-3 text-sm text-muted-foreground">{t('structure.gapsHelp')}</p>
            <ul className="grid gap-3 md:grid-cols-2">
              {shownGaps(state.data).map((gap) => (
                <GapTile
                  key={gap}
                  count={gapCount(state.data, gap)}
                  label={t(`structure.gap.${gap}.title`)}
                  href={PEOPLE_PATHS.structureGap(gap)}
                  hint={gap === 'WITHOUT_MANAGER' ? t('structure.gap.WITHOUT_MANAGER.top') : undefined}
                />
              ))}
              {state.data.org_units_without_head === null ? null : (
                <GapTile
                  count={state.data.org_units_without_head}
                  label={t('structure.gap.UNITS_WITHOUT_HEAD.title')}
                  href={PEOPLE_PATHS.org}
                  hint={t('structure.gap.UNITS_WITHOUT_HEAD.hint')}
                />
              )}
            </ul>
          </section>
        </div>
      )}
    </>
  );
}

const NUMBER_LINKS = {
  org_units: PEOPLE_PATHS.org,
  positions: PEOPLE_PATHS.positions,
  work_locations: PEOPLE_PATHS.workLocations,
} as const;

const tileClasses = cn('flex h-full flex-col gap-1 rounded-card border bg-card p-4 hover:bg-muted', focusRingClasses);

function NumberTile({ label, value, href }: { label: string; value: number; href: string }) {
  return (
    <li>
      <Link href={href} className={cn(tileClasses, 'border-border')}>
        <span className="text-sm text-muted-foreground">{label}</span>
        <span className="text-2xl font-semibold tabular-nums">{value}</span>
      </Link>
    </li>
  );
}

/** One gap: how many, said with an icon shape too (never colour alone), and where to fix it. */
function GapTile({ count, label, href, hint }: { count: number; label: string; href: string; hint?: ReactNode }) {
  const { t, i18n } = usePeopleTranslation();
  const Forward = i18n.dir() === 'rtl' ? ChevronLeftIcon : ChevronRightIcon;
  const clear = count === 0;
  return (
    <li>
      <Link href={href} className={cn(tileClasses, clear ? 'border-border' : 'border-warning-border')}>
        <span className="flex items-center justify-between gap-2">
          <span className="flex items-center gap-2 font-medium">
            {clear ? (
              <CircleCheckIcon className="size-4 shrink-0 text-success-fg" aria-hidden="true" />
            ) : (
              <CircleAlertIcon className="size-4 shrink-0 text-warning-fg" aria-hidden="true" />
            )}
            {label}
          </span>
          <Forward className="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
        </span>
        <span className="text-2xl font-semibold tabular-nums">{count}</span>
        <span className="text-sm text-muted-foreground">{clear ? t('structure.clear') : t('structure.toFix')}</span>
        {hint && !clear ? (
          <span className="mt-1 flex items-start gap-1 text-xs text-muted-foreground">
            <InfoIcon className="mt-0.5 size-3 shrink-0" aria-hidden="true" />
            {hint}
          </span>
        ) : null}
      </Link>
    </li>
  );
}
