import { ChevronDownIcon, CircleAlertIcon } from 'lucide-react';
import { useId, useState } from 'react';
import { LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import type { LoadState } from '@/lib/apiResult';
import { cn } from '@/lib/utils';
import type { OrgUnit, OrgUnitWithoutHead } from './peopleTypes';
import { Badge, useBilingual } from './peopleUi';
import { usePeopleTranslation } from './usePeopleTranslation';

/** Longer lists start closed: the count stays in view and the chart is not pushed off the screen. */
const OPEN_UP_TO = 5;

/**
 * The units whose own head cannot approve (T-0171): why, and which unit above answers the «department
 * head» step for them. Shows nothing when every unit has a head who can approve.
 */
export function UnitsWithoutHead({
  state,
  onRetry,
  units,
  onSetHead,
}: {
  state: LoadState<{ items: OrgUnitWithoutHead[] }>;
  onRetry: () => void;
  units: readonly OrgUnit[];
  /** Null = the user may not change units. */
  onSetHead: ((unit: OrgUnit) => void) | null;
}) {
  const { t } = usePeopleTranslation();
  const { pick } = useBilingual();
  const id = useId();
  // Null until the user opens or closes it himself.
  const [chosen, setChosen] = useState<boolean | null>(null);

  if (state.status === 'loading') return <LoadingState lines={1} label={t('org.headless.loading')} className="mb-4" />;
  if (state.status === 'failed') {
    return (
      <InlineMessage tone="warning" role="status" className="mb-4">
        {t('org.headless.failed')}{' '}
        {state.failure.kind === 'denied' ? null : (
          <Button type="button" size="sm" variant="outline" onClick={onRetry}>
            {t('org.headless.retry')}
          </Button>
        )}
      </InlineMessage>
    );
  }
  const { items } = state.data;
  if (items.length === 0) return null;
  const open = chosen ?? items.length <= OPEN_UP_TO;
  return (
    <section aria-labelledby={`${id}-title`} className="mb-4 rounded-card border border-warning-border bg-card p-4">
      <h2 id={`${id}-title`} className="text-base font-semibold">
        <button
          type="button"
          aria-expanded={open}
          aria-controls={`${id}-list`}
          onClick={() => setChosen(!open)}
          className="inline-flex min-h-(--control-height-sm) items-center gap-2 rounded-input text-start outline-none focus-visible:ring-2 focus-visible:ring-ring"
        >
          <CircleAlertIcon className="size-4 shrink-0 text-warning-fg" aria-hidden="true" />
          {t('org.headless.title', { n: items.length })}
          <ChevronDownIcon className={cn('size-4 shrink-0 transition-transform', !open && 'ltr:-rotate-90 rtl:rotate-90')} aria-hidden="true" />
        </button>
      </h2>
      <div id={`${id}-list`} hidden={!open}>
        <p className="mt-1 text-sm text-muted-foreground">{t('org.headless.help')}</p>
        <ul className="mt-2 flex flex-col divide-y divide-border">
          {items.map((item) => {
            const name = pick(item.name_ar, item.name_en);
            const unit = units.find((candidate) => candidate.id === item.org_unit_id);
            const covering = units.find((candidate) => candidate.id === item.covered_by_org_unit_id);
            return (
              <li key={item.org_unit_id} className="flex flex-wrap items-center gap-x-4 gap-y-2 py-3 last:pb-0">
                <div className="flex min-w-0 grow basis-48 flex-col gap-1 text-sm">
                  <span className="flex flex-wrap items-center gap-2">
                    <span className="font-medium">{name}</span>
                    <Badge tone="warning" icon={CircleAlertIcon}>
                      {t(`org.headIssue.${item.issue}`)}
                    </Badge>
                  </span>
                  <span className="text-xs text-muted-foreground">
                    {!item.covered_by_org_unit_id
                      ? t('org.headless.uncovered')
                      : covering
                        ? t('org.headless.coveredBy', { name: pick(covering.name_ar, covering.name_en) })
                        : t('org.headless.covered')}
                    {' · '}
                    {t('org.employees', { n: item.active_employee_count })}
                  </span>
                </div>
                {onSetHead && unit ? (
                  <Button type="button" size="sm" variant="outline" onClick={() => onSetHead(unit)}>
                    <span aria-hidden="true">{t('org.headless.setHead')}</span>
                    <span className="sr-only">{t('org.headless.setHeadOf', { name })}</span>
                  </Button>
                ) : null}
              </li>
            );
          })}
        </ul>
      </div>
    </section>
  );
}
