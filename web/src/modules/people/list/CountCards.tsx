import { CheckIcon, InfoIcon } from 'lucide-react';
import { useId, useState } from 'react';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type LoadState, useApiLoad } from '@/lib/apiResult';
import { cn } from '@/lib/utils';
import { CARDS, CARD_COUNT, type Card, type EmployeeCounts, type EmployeeFilters, activeCard, countsQuery, withinDays } from '../listModel';
import { peopleApi } from '../peopleApi';
import { useBilingual } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';

/**
 * The counts of the quick cards (D2): asked again only when the request changes, so pressing a card
 * keeps the other numbers. While a new answer loads, the last one stays (dimmed).
 */
export function useListCounts(filters: EmployeeFilters) {
  const client = useApiClient();
  const query = countsQuery(filters);
  const key = JSON.stringify(query);
  const { state, reload } = useApiLoad(() => peopleApi.countEmployees(client, query), [client, key]);
  const [last, setLast] = useState<EmployeeCounts | null>(null);
  const now = state.status === 'ready' ? state.data : state.status === 'failed' ? null : last;
  if (now !== last) setLast(now);
  return { state, last: now, reload };
}

const HINTS: Partial<Record<Card, string>> = {
  NEW: 'list.cards.NEW_hint',
  NOTICE: 'list.cards.NOTICE_hint',
  DOCUMENTS: 'list.cards.DOCUMENTS_hint',
  NEVER_SIGNED_IN: 'list.cards.NEVER_SIGNED_IN_hint',
};

const rowClasses = 'flex snap-x gap-2 overflow-x-auto pb-1 md:flex-wrap md:overflow-visible';

/** The eight cards: one toggle each; the pressed one is derived from the filters (D1). */
export function CountCards({
  filters,
  counts,
  onPress,
}: {
  filters: EmployeeFilters;
  counts: { state: LoadState<EmployeeCounts>; last: EmployeeCounts | null; reload: () => void };
  onPress: (card: Card) => void;
}) {
  const { t } = usePeopleTranslation();
  const { pick } = useBilingual();
  const titleId = useId();
  const pressed = activeCard(filters);
  const { state, last } = counts;

  if (state.status === 'failed') {
    // 403 = no right to the list at all: the page shows that; nothing to count.
    if (state.failure.kind === 'denied') return null;
    return (
      <InlineMessage tone="warning" className="flex flex-wrap items-center gap-3">
        <p>{t('list.cards.failed')}</p>
        <Button type="button" variant="outline" size="sm" onClick={counts.reload}>
          {t('state.error.retry', { ns: 'common' })}
        </Button>
      </InlineMessage>
    );
  }
  if (!last) {
    return (
      <div className={rowClasses} aria-hidden="true" data-testid="count-skeleton">
        {CARDS.map((card) => (
          <div key={card} className="h-16 min-w-28 shrink-0 animate-pulse rounded-card bg-muted" />
        ))}
      </div>
    );
  }
  const busy = state.status === 'loading';
  return (
    <div className="flex flex-col gap-2">
      <p id={titleId} className="sr-only">
        {t('list.cards.label')}
      </p>
      <div role="group" aria-labelledby={titleId} aria-busy={busy || undefined} className={cn(rowClasses, busy && 'opacity-60')}>
        {CARDS.map((card) => {
          const on = pressed === card;
          const hint = HINTS[card];
          const hintId = `${titleId}-${card}`;
          return (
            <button
              key={card}
              type="button"
              aria-pressed={on}
              aria-describedby={hint ? hintId : undefined}
              onClick={() => onPress(card)}
              className={cn(
                'flex min-h-11 min-w-28 shrink-0 snap-start flex-col items-start gap-1 rounded-card border px-3 py-2 text-start outline-none focus-visible:ring-2 focus-visible:ring-ring',
                on ? 'border-2 border-primary bg-accent text-accent-foreground' : 'border-border bg-card hover:bg-accent',
              )}
            >
              <span className="flex items-center gap-1 text-xs font-medium text-muted-foreground">
                {on ? <CheckIcon className="size-3.5 text-primary" aria-hidden="true" /> : null}
                {t(`list.cards.${card}`)}
                <span className="sr-only">{pick('،', ',')}</span>
              </span>{' '}
              <span className="text-lg font-semibold tabular-nums">{last[CARD_COUNT[card]]}</span>
            </button>
          );
        })}
      </div>
      {/* Outside the buttons, so the hints describe them without becoming part of their names. */}
      <div className="sr-only">
        {CARDS.flatMap((card) => {
          const hint = HINTS[card];
          return hint ? [<span key={card} id={`${titleId}-${card}`}>{t(hint, { days: withinDays(filters) })}</span>] : [];
        })}
      </div>
      {last.limited ? <LimitedNote /> : null}
    </div>
  );
}

/** Said once under the cards when the reader sees only part of the company. */
export function LimitedNote() {
  const { t } = usePeopleTranslation();
  return (
    <p className="flex items-center gap-1.5 text-sm text-muted-foreground">
      <InfoIcon className="size-4 shrink-0" aria-hidden="true" />
      {t('list.limited')}
    </p>
  );
}
