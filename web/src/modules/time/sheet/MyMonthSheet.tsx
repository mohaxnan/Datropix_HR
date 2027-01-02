import { CircleCheckIcon, ClockIcon } from 'lucide-react';
import { LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import type { LoadState } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { Badge } from '@/modules/approvals/approvalsUi';
import { isCorrectable } from '../timeModel';
import { useMonthLabel } from '../timeUi';
import { ownDays } from './sheetEntities';
import { costsNothing, hasMinutes } from './sheetModel';
import { SheetTotalsList } from './SheetTotalsList';
import type { MyAttendanceMonth, MyAttendanceMonthItem } from './sheetTypes';
import { useSheetText } from './sheetUi';
import { useSheetTranslation } from './useSheetTranslation';

/** What a correction request says when the month is already confirmed. */
export function useLateCorrectionNote(): string {
  const { t } = useSheetTranslation();
  return t('me.late');
}

/**
 * The employee's own month above his calendar (spec ux/15 §11): whether his sheet is confirmed, the days he
 * should look at, what was decided and why. Nobody else's data, no manager's opinion, no company policy.
 */
export function MyMonthSheet({
  state,
  onRetry,
  onCorrect,
}: {
  state: LoadState<MyAttendanceMonth>;
  onRetry: () => void;
  /** undefined = he may not ask for corrections. */
  onCorrect?: (date: string) => void;
}) {
  const { t } = useSheetTranslation();
  const dates = useDateFormatters();
  const text = useSheetText();
  const monthLabel = useMonthLabel();
  if (state.status === 'loading') return <LoadingState lines={2} />;
  if (state.status === 'failed') {
    // No right to it, or no employee record: the page itself says what there is to say.
    if (state.failure.kind === 'denied' || state.failure.code === 'NOT_FOUND') return null;
    return (
      <InlineMessage tone="warning" className="mb-4">
        <span className="flex flex-wrap items-center gap-3">
          {t('me.failed')}
          <Button type="button" size="sm" variant="outline" className="text-foreground" onClick={onRetry}>
            {t('me.retry')}
          </Button>
        </span>
      </InlineMessage>
    );
  }
  const month = state.data;
  const confirmed = month.status === 'CONFIRMED';
  const open = month.days.filter((day) => day.state === 'OPEN');
  const decided = month.days.filter((day) => day.state === 'DECIDED' && !costsNothing(day));
  /** Once a day however many rows it has. */
  const covered = [...new Map(month.days.filter((day) => (day.excused_minutes ?? 0) > 0).map((day) => [day.work_date, day])).values()];

  /** What was found on days that cost him nothing (T-0284). */
  const exempt = month.days.filter((day) => costsNothing(day) && day.state !== 'OPEN' && (day.type !== 'POLICY' || hasMinutes(day)));

  const facts = (day: MyAttendanceMonthItem) => {
    const what =
      day.type === 'POLICY'
        ? text.deviations(day)
        : [day.type === 'OVERTIME' ? `${t('type.OVERTIME')} ${text.duration(day.overtime_minutes)}` : t(`type.${day.type}`)];
    return [...what, ...text.times(day.check_in, day.check_out)].join(' · ');
  };
  const waits = (day: MyAttendanceMonthItem) =>
    day.type === 'OVERTIME' || day.type === 'NO_PATTERN' ? t('me.waitsHr') : day.type === 'LEAVE_PENDING' || day.type === 'CORRECTION_PENDING' ? t('me.waitsRequest') : null;

  return (
    <section aria-labelledby="my-sheet" className="mb-6 flex flex-col gap-4 rounded-card border border-border bg-card p-4">
      <div className="flex flex-wrap items-center gap-3">
        <h2 id="my-sheet" className="text-base font-semibold">
          {t('me.title')}
        </h2>
        <Badge tone={confirmed ? 'success' : 'info'} icon={confirmed ? CircleCheckIcon : ClockIcon}>
          {t(confirmed ? 'status.confirmed' : 'status.open')}
        </Badge>
      </div>
      <div className="flex flex-col gap-1 text-sm">
        <p>{confirmed ? t('me.confirmed', { date: month.confirmed_at ? dates.instant(month.confirmed_at) : '' }) : t('me.open')}</p>
        {ownDays(month.month, month) ? <p>{t('me.days', { from: dates.civil(month.from), to: dates.civil(month.to) })}</p> : null}
        {month.without_effect ? <p>{t('me.withoutEffect')}</p> : null}
        {month.left_out ? <p>{t('me.leftOut', { reason: month.left_out_reason ?? '' })}</p> : null}
      </div>
      {open.length > 0 ? (
        <div>
          <h3 className="mb-2 text-sm font-semibold">{t('me.needs')}</h3>
          <ul className="flex flex-col divide-y divide-border rounded-input border border-border text-sm">
            {open.map((day) => (
              <li key={`${day.work_date}|${day.type}`} className="flex flex-wrap items-center justify-between gap-3 px-4 py-2">
                <span className="min-w-0">
                  <span className="block font-medium">{text.day(day.work_date)}</span>
                  <span className="block">{facts(day)}</span>
                  {waits(day) ? <span className="block text-xs text-muted-foreground">{waits(day)}</span> : null}
                </span>
                {onCorrect && (day.type === 'ABSENCE' || day.type === 'MISSING_PUNCH') && isCorrectable(day.day_status) ? (
                  <Button
                    type="button"
                    size="sm"
                    variant="outline"
                    className="max-sm:h-11"
                    aria-label={t('act.for', { action: t('me.ask'), subject: text.day(day.work_date) })}
                    onClick={() => onCorrect(day.work_date)}
                  >
                    {t('me.ask')}
                  </Button>
                ) : null}
              </li>
            ))}
          </ul>
        </div>
      ) : confirmed || month.computed_to === null ? null : (
        <p className="text-sm">{t('me.nothing')}</p>
      )}
      {covered.length > 0 ? (
        <div>
          <h3 className="mb-2 text-sm font-semibold">{t('short.mine')}</h3>
          <ul className="flex flex-col divide-y divide-border rounded-input border border-border text-sm">
            {covered.map((day) => (
              <li key={day.work_date} className="px-4 py-2">
                <span className="block font-medium">{text.day(day.work_date)}</span>
                <span className="block">
                  {[t('short.covered', { value: text.duration(day.excused_minutes ?? 0) }), ...text.times(day.check_in, day.check_out)].join(' · ')}
                </span>
              </li>
            ))}
          </ul>
        </div>
      ) : null}
      {exempt.length > 0 ? (
        <div>
          <h3 className="mb-1 text-sm font-semibold">{t('me.exempt')}</h3>
          <p className="mb-2 text-xs text-muted-foreground">{t('me.exemptNote')}</p>
          <ul aria-label={t('me.exempt')} className="flex flex-col divide-y divide-border rounded-input border border-border text-sm">
            {exempt.map((day) => (
              <li key={`${day.work_date}|${day.type}`} className="px-4 py-2">
                <span className="block font-medium">{text.day(day.work_date)}</span>
                <span className="block">{facts(day)}</span>
              </li>
            ))}
          </ul>
        </div>
      ) : null}
      {decided.length > 0 ? (
        <div>
          <h3 className="mb-2 text-sm font-semibold">{t('me.decided')}</h3>
          <ul className="flex flex-col divide-y divide-border rounded-input border border-border text-sm">
            {decided.map((day) => (
              <li key={`${day.work_date}|${day.type}`} className="px-4 py-2">
                <span className="block font-medium">{text.day(day.work_date)}</span>
                <span className="block">{facts(day)}</span>
                {day.decision ? (
                  <span className="block">
                    {t('row.decision', { value: t(`decision.${day.decision}`, { minutes: text.duration(day.accepted_minutes ?? 0) }) })}
                  </span>
                ) : null}
                {day.reason ? <span className="block break-words text-xs text-muted-foreground">{t('row.reason', { reason: day.reason })}</span> : null}
              </li>
            ))}
          </ul>
        </div>
      ) : null}
      {confirmed && !month.without_effect && !month.left_out ? <SheetTotalsList totals={month.totals} title={t('me.totals')} id="my-sheet-totals" /> : null}
      {month.differences.length > 0 ? (
        <div>
          <h3 className="mb-2 text-sm font-semibold">{t('me.differences')}</h3>
          <ul className="flex flex-col divide-y divide-border rounded-input border border-border text-sm">
            {month.differences.map((difference, index) => (
              <li key={`${difference.work_date}|${index}`} className="px-4 py-2">
                <span className="block font-medium">{text.day(difference.work_date)}</span>
                <span className="block">{t('diff.was', { value: text.dayValue(difference.before) })}</span>
                <span className="block">{t('diff.now', { value: text.dayValue(difference.after) })}</span>
                <span className="block text-xs text-muted-foreground">{t('diff.addedTo', { month: monthLabel(difference.added_to_month) })}</span>
              </li>
            ))}
          </ul>
        </div>
      ) : null}
      {confirmed ? <p className="text-xs text-muted-foreground">{t('me.live')}</p> : null}
    </section>
  );
}
