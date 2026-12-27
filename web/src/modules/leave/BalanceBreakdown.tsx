import { addDays } from '@datropix/date-utils';
import { InlineMessage } from '@/components/ui/field';
import { useDateFormatters } from '@/lib/date';
import {
  type BreakdownLine,
  bookedNextYearShown,
  breakdownLines,
  lapseShown,
  tierPay,
} from './balanceBreakdownModel';
import { dayWords, formatDaysX100 } from './leaveModel';
import type { LeaveBalanceBreakdown, LeaveTierLeft } from './leaveTypes';
import { useLeaveTranslation } from './useLeaveTranslation';

/**
 * "+21", "−5" (true minus sign), kept left-to-right inside Arabic text; the opening balance shows no plus. Screen
 * readers often skip both signs, so the sign is said in a word for them and the mark itself is hidden (u683-3).
 */
function Signed({ line }: { line: BreakdownLine }) {
  const { t } = useLeaveTranslation();
  const text = formatDaysX100(Math.abs(line.x100));
  const sign = line.x100 < 0 ? '\u2212' : line.key === 'opening' || line.x100 === 0 ? '' : '+';
  return (
    <>
      {sign ? <span className="sr-only">{t(sign === '+' ? 'breakdown.plus' : 'breakdown.minus')} </span> : null}
      <bdi dir="ltr" className="tabular-nums">
        {sign ? <span aria-hidden="true">{sign}</span> : null}
        {text}
      </bdi>
    </>
  );
}

/** "5 days" (plural form from the number) as a plain string for a sentence. */
function useDaysText() {
  const { t } = useLeaveTranslation();
  return (x100: number) => t('common.days', { ...dayWords(formatDaysX100(x100)) });
}

/**
 * The breakdown of an annual (ACCRUAL) balance for the leave year today falls in (T-0252 S4): the year, how the
 * available balance is made up (opening, earned, taken, booked, pending), the part booked in the next year, the balance
 * expected at year end, and — only when above zero — what the year-end rule would take.
 */
export function BalanceBreakdownRows({
  breakdown,
  pendingX100,
  availableX100,
}: {
  breakdown: LeaveBalanceBreakdown;
  pendingX100: number;
  availableX100: number;
}) {
  const { t } = useLeaveTranslation();
  const dates = useDateFormatters();
  const daysText = useDaysText();
  const lines = breakdownLines(breakdown, pendingX100);
  const label = (line: BreakdownLine) =>
    line.key === 'opening' ? t('breakdown.opening', { date: dates.civil(breakdown.year_start) }) : t(`breakdown.${line.key}`);
  return (
    <>
      <p className="mt-2 text-xs text-muted-foreground">
        {t('breakdown.year', { from: dates.civil(breakdown.year_start), to: dates.civil(breakdown.year_last_day) })}
      </p>
      <dl className="mt-3 grid grid-cols-2 gap-x-4 gap-y-1 text-xs">
        {lines.map((line) => (
          <div key={line.key} className="contents">
            <dt className="text-muted-foreground">{label(line)}</dt>
            <dd className="text-end">
              <Signed line={line} />
            </dd>
          </div>
        ))}
        <div className="contents font-semibold">
          <dt className="border-t border-border pt-1">{t('breakdown.available')}</dt>
          <dd className="border-t border-border pt-1 text-end tabular-nums">
            <bdi dir="ltr">{formatDaysX100(availableX100)}</bdi>
          </dd>
        </div>
      </dl>
      {bookedNextYearShown(breakdown) ? (
        <p className="mt-2 text-xs text-muted-foreground">
          {t('breakdown.bookedNextYear', {
            days: daysText(breakdown.booked_next_year_x100),
            date: dates.civil(addDays(breakdown.year_last_day, 1)),
          })}
        </p>
      ) : null}
      <dl className="mt-3 grid grid-cols-2 gap-x-4 gap-y-1 border-t border-border pt-2 text-xs">
        <dt className="text-muted-foreground">{t('breakdown.projected', { date: dates.civil(breakdown.year_last_day) })}</dt>
        <dd className="text-end tabular-nums">
          <bdi dir="ltr">{formatDaysX100(breakdown.projected_year_end_x100)}</bdi>
        </dd>
      </dl>
      <p className="mt-1 text-xs text-muted-foreground">{t('breakdown.projectedHint')}</p>
      {lapseShown(breakdown) ? (
        <InlineMessage tone="warning" className="mt-2 px-3 py-2 text-xs">
          {t('breakdown.lapse', { days: daysText(breakdown.projected_lapse_x100), date: dates.civil(breakdown.year_last_day) })}
        </InlineMessage>
      ) : null}
    </>
  );
}

/** What is left of each sick pay tier in the sick year, in tier order (T-0252 S4). */
export function SickTiersLeft({ tiers }: { tiers: readonly LeaveTierLeft[] }) {
  const { t } = useLeaveTranslation();
  const daysText = useDaysText();
  if (tiers.length === 0) return null;
  const payLabel = (payBp: number) => {
    const pay = tierPay(payBp);
    return pay.kind === 'part' ? t('tiers.part', { percent: pay.percent }) : t(`tiers.${pay.kind}`);
  };
  return (
    <div className="mt-3 border-t border-border pt-2">
      <p className="text-xs font-medium">{t('tiers.title')}</p>
      <dl className="mt-1 grid grid-cols-2 gap-x-4 gap-y-1 text-xs">
        {tiers.map((tier, index) => (
          // Two tiers may share a pay rate; their order is their identity.
          <div key={`${index}-${tier.pay_bp}`} className="contents">
            <dt className="text-muted-foreground">{payLabel(tier.pay_bp)}</dt>
            <dd className="text-end">
              {t('tiers.left', { remaining: formatDaysX100(tier.left_x100), total: daysText(tier.days * 100) })}
            </dd>
          </div>
        ))}
      </dl>
    </div>
  );
}
