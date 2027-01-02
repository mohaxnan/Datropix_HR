import { CalendarCheckIcon, CircleCheckIcon, CircleDotIcon, CircleMinusIcon, TriangleAlertIcon } from 'lucide-react';
import { type ReactNode, useEffect, useState } from 'react';
import { Link } from '@/app/router';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { Badge, FormDialog } from '@/modules/approvals/approvalsUi';
import { TIME_PATHS } from '../../paths';
import { sheetApi } from '../sheetApi';
import type { SheetKey, SheetReadyChange, SheetReadyDays } from '../sheetTypes';
import { useSheetText } from '../sheetUi';
import { useSheetTranslation } from '../useSheetTranslation';
import { type DayReadiness, type Period, readinessOf, skippedDays } from './boardModel';

const LOOK = {
  READY: { tone: 'success', icon: CircleCheckIcon },
  MARKED_OPEN: { tone: 'warning', icon: TriangleAlertIcon },
  OPEN: { tone: 'warning', icon: CircleDotIcon },
  NONE: { tone: 'muted', icon: CircleMinusIcon },
} as const satisfies Record<DayReadiness, { tone: 'success' | 'warning' | 'muted'; icon: unknown }>;

const READY_ERRORS: ReadonlySet<string> = new Set(['OUT_OF_REACH', 'NOT_JUDGED', 'SHEET_CONFIRMED']);

type Answer =
  | { kind: 'marked'; change: SheetReadyChange }
  | { kind: 'cleared'; change: SheetReadyChange }
  | { kind: 'refused'; code: string }
  | { kind: 'failed'; failure: ApiFailure };

/**
 * «جاهزية الأيام للرواتب»: every judged day of the month and whether it is ready; HR who reaches everyone marks or
 * clears the days the board shows. A day with open rows is skipped and says why (q687-3: the monthly sheet counts
 * rows this board does not list).
 */
export function ReadyDays({
  sheetKey,
  period,
  markable,
  canMark,
  version,
  onShowDay,
  onConfirmed,
}: {
  sheetKey: SheetKey;
  /** The days the board shows. */
  period: Period;
  /** The part of them that is over; null when none is. */
  markable: Period | null;
  /** The permission, an open sheet and reach over everyone. */
  canMark: boolean;
  /** Changes after each action on the board: the days are read again. */
  version: number;
  onShowDay: (date: string) => void;
  onConfirmed: () => void;
}) {
  const { t } = useSheetTranslation();
  const client = useApiClient();
  const text = useSheetText();
  const dates = useDateFormatters();
  const ready = useApiLoad(() => sheetApi.readyDays(client, sheetKey), [client, sheetKey.entity, sheetKey.month, sheetKey.group]);
  const [current, setCurrent] = useState<SheetReadyDays | null>(null);
  const [answer, setAnswer] = useState<Answer | null>(null);
  const [busy, setBusy] = useState(false);
  /** u695-5: clearing asks first, naming how many marks it ends. */
  const [asking, setAsking] = useState(false);
  const { reload } = ready;

  useEffect(() => {
    if (version > 0) reload();
    // eslint-disable-next-line react-hooks/exhaustive-deps -- only a new action reads the days again
  }, [version]);
  useEffect(() => {
    if (ready.state.status === 'ready') setCurrent(ready.state.data);
  }, [ready.state]);

  async function change(kind: 'mark' | 'clear') {
    const range = kind === 'mark' ? markable : period;
    if (!range) return;
    setBusy(true);
    setAnswer(null);
    const outcome = await callApi(() =>
      kind === 'mark' ? sheetApi.markReady(client, sheetKey, range.from, range.to) : sheetApi.clearReady(client, sheetKey, range.from, range.to),
    );
    setBusy(false);
    if (outcome.ok) {
      setCurrent(outcome.data.readiness);
      setAnswer({ kind: kind === 'mark' ? 'marked' : 'cleared', change: outcome.data });
      return;
    }
    const code = outcome.failure.details[0]?.code ?? '';
    if (code === 'SHEET_CONFIRMED') onConfirmed();
    setAnswer(READY_ERRORS.has(code) ? { kind: 'refused', code } : { kind: 'failed', failure: outcome.failure });
  }

  // The answer of a mark or a clear first, then the last read (never a blank between the read and the effect).
  const shown = current ?? (ready.state.status === 'ready' ? ready.state.data : null);
  let body: ReactNode;
  if (shown === null && ready.state.status === 'failed') body = <ApiFailureState failure={ready.state.failure} onRetry={reload} headingLevel={3} />;
  else if (shown === null) body = <LoadingState lines={3} />;
  else if (shown.days.length === 0) {
    body = <EmptyState icon={CalendarCheckIcon} title={t('board.ready.none')} description={t('board.empty.notJudged')} headingLevel={3} />;
  } else {
    const readiness = shown;
    body = (
      <>
        <p role="status" className="text-sm font-medium">
          {t('board.ready.counts', { ready: readiness.ready_days, open: readiness.open_days })}
        </p>
        {readiness.open_days > 0 ? <p className="text-xs text-muted-foreground">{t('board.ready.openHint')}</p> : null}
        <ul aria-label={t('board.ready.days')} className="grid grid-cols-1 gap-2 sm:grid-cols-2 lg:grid-cols-3">
          {readiness.days.map((day) => {
            const state = readinessOf(day);
            const look = LOOK[state];
            const inView = day.date >= period.from && day.date <= period.to;
            return (
              <li
                key={day.date}
                className={inView ? 'flex flex-col gap-1 rounded-card border border-primary px-3 py-2' : 'flex flex-col gap-1 rounded-card border border-border px-3 py-2'}
              >
                <span className="text-sm">{text.day(day.date)}</span>
                <span className="flex flex-wrap items-center gap-2">
                  <Badge tone={look.tone} icon={look.icon}>
                    {t(`board.ready.day.${state}`, { n: day.open_items })}
                  </Badge>
                </span>
                {day.marked && day.marked_by ? (
                  <span className="text-xs text-muted-foreground">
                    {t('board.ready.markedBy', { name: text.name(day.marked_by) })}
                    {day.marked_at ? ` · ${dates.instant(day.marked_at)}` : null}
                  </span>
                ) : null}
              </li>
            );
          })}
        </ul>
      </>
    );
  }

  const skipped = answer?.kind === 'marked' ? skippedDays(answer.change) : [];
  const markedInView = shown ? shown.days.filter((day) => day.marked && day.date >= period.from && day.date <= period.to).length : 0;

  return (
    <section aria-labelledby="board-ready" className="mt-8 flex flex-col gap-3">
      <h2 id="board-ready" className="text-base font-semibold">
        {t('board.ready.title')}
      </h2>
      <p className="text-sm text-muted-foreground">{t('board.ready.intro')}</p>
      {canMark ? (
        <div className="flex flex-col gap-2">
          <p className="text-sm">{t('board.ready.period', { from: dates.civil(period.from), to: dates.civil(period.to) })}</p>
          {markable && markable.to !== period.to ? <p className="text-xs text-muted-foreground">{t('board.ready.notJudged')}</p> : null}
          <div className="flex flex-wrap gap-2">
            <Button type="button" size="sm" className="max-sm:h-11" disabled={busy || !markable} onClick={() => void change('mark')}>
              {t('board.ready.mark')}
            </Button>
            <Button type="button" size="sm" variant="outline" className="max-sm:h-11" disabled={busy || markedInView === 0} onClick={() => setAsking(true)}>
              {t('board.ready.clear')}
            </Button>
          </div>
        </div>
      ) : null}
      {answer?.kind === 'refused' ? (
        <InlineMessage tone="danger" role="alert">
          {t(`board.ready.error.${answer.code}`)}
        </InlineMessage>
      ) : answer?.kind === 'failed' ? (
        <SaveFailureMessage failure={answer.failure} />
      ) : answer ? (
        <InlineMessage tone={skipped.length > 0 ? 'warning' : 'success'} role="status">
          <p className="font-medium">
            {answer.kind === 'cleared'
              ? t('board.ready.cleared', { n: answer.change.changed })
              : answer.change.changed > 0
                ? t('board.ready.marked', { n: answer.change.changed })
                : t('board.ready.nothingMarked')}
          </p>
          {skipped.length > 0 ? (
            <div className="mt-2 flex flex-col gap-2">
              <p className="font-medium">{t('board.ready.skippedTitle', { n: skipped.length })}</p>
              <p>{t('board.ready.skippedWhy')}</p>
              <ul className="flex flex-col gap-1">
                {skipped.map((day) => (
                  <li key={day.date} className="flex flex-wrap items-center gap-x-3 gap-y-1">
                    <span>{t('board.ready.skippedDay', { day: text.day(day.date), n: day.open })}</span>
                    <Button type="button" size="sm" variant="link" className="h-auto px-0" onClick={() => onShowDay(day.date)}>
                      {t('board.ready.showDay', { day: text.day(day.date) })}
                    </Button>
                  </li>
                ))}
              </ul>
              <Link href={TIME_PATHS.sheet(sheetKey.entity, sheetKey.month, sheetKey.group)} className="font-medium text-primary underline-offset-4 hover:underline">
                {t('board.sheetLink')}
              </Link>
            </div>
          ) : null}
        </InlineMessage>
      ) : null}
      {body}
      {asking ? (
        <FormDialog
          title={t('board.ready.clearTitle')}
          description={t('board.ready.clearBody', { n: markedInView, from: dates.civil(period.from), to: dates.civil(period.to) })}
          saving={busy}
          failure={null}
          hasErrors={false}
          onClose={() => setAsking(false)}
          onSubmit={async () => {
            await change('clear');
            setAsking(false);
            return false;
          }}
          submitLabel={t('board.ready.clearConfirm')}
          submitVariant="destructive"
        />
      ) : null}
    </section>
  );
}
