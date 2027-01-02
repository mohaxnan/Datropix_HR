import { type ReactNode, useId } from 'react';
import { LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { usePick } from '@/modules/approvals/approvalsUi';
import { payrollApi } from '../payrollApi';
import { formatHours, formatSar } from '../payrollModel';
import type { EntryKind, EntryValuesThen, PayLine } from '../payrollTypes';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { isOutside } from '../EntryWayField';
import { type TrailLine, isMoved, trailOf } from './trailModel';
import { useKept } from './runData';

/** A figure keeps its own direction inside an Arabic sentence. */
const ltr = (text: string) => `\u2066${text}\u2069`;

/** Who entered and changed this amount, when, and why; the newest first. `version` changes with every change made here. */
export function EntryTrail({
  runId,
  employeeId,
  line,
  entryIds,
  version,
  calculated,
  lineLabel,
}: {
  runId: string;
  employeeId: string;
  line: Pick<PayLine, 'code' | 'kind'>;
  /** The entries the item is made of now. */
  entryIds: readonly string[];
  version: string;
  /** An amount the calculation brought in by itself: when, and how much. Null = nobody but a person writes it. */
  calculated: { at: string; amount: number } | null;
  lineLabel: (line: Pick<PayLine, 'code' | 'name_ar' | 'name_en'>) => string;
}) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const pick = usePick();
  const heading = useId();
  const { state, reload } = useApiLoad(() => payrollApi.entryHistory(client, runId, employeeId), [client, runId, employeeId, version]);
  const shown = useKept(state);

  const value = (kind: EntryKind, then: EntryValuesThen) =>
    kind === 'OVERTIME' ? t('entries.hours', { h: ltr(formatHours(then.overtime_minutes ?? 0)) }) : then.days ? t('payslip.days', { count: then.days }) : ltr(formatSar(then.amount ?? 0));
  const say = ({ what, kind, before, after, reason }: TrailLine) => {
    const text =
      what === 'added'
        ? t(after?.amount === null ? 'trail.added' : 'trail.addedAmount', { value: value(kind, after!) })
        : what === 'deleted'
          ? t(before?.amount === null ? 'trail.deleted' : 'trail.deletedAmount', { value: value(kind, before!) })
          : what === 'value'
            ? t('trail.changed', { before: value(kind, before!), after: value(kind, after!) })
            : what === 'name'
              ? t('trail.renamed', { before: lineLabel(before!), after: lineLabel(after!) })
              : what === 'way'
                ? t('trail.way', { way: t(`paySettings.items.pay.way.${after!.payment_way ?? 'IN_RUN'}`) })
                : t(`trail.${what}`);
    // The way it is paid, when it changed or is not the usual one (T-0280 S3f).
    const moved = before && after && isMoved(before, after);
    const way = t(`paySettings.items.pay.way.${(after ?? before)?.payment_way ?? 'IN_RUN'}`);
    const whole = what === 'way' ? text : moved ? [text, t('trail.way', { way })].join(t('common.comma')) : isOutside(after ?? before ?? {}) ? t('trail.withWay', { text, way }) : text;
    return reason ? `${whole}: ${reason}` : whole;
  };

  const lines: Array<{ key: string; who: string; at: string; text: ReactNode }> =
    shown.status === 'ready'
      ? trailOf(shown.data, line.code, line.kind === 'DEDUCTION' ? 'DEDUCTION' : 'EARNING', entryIds).map((one) => ({
          key: one.key,
          who: one.who ? pick(one.who.full_name_ar, one.who.full_name_en) : t(one.bySystem ? 'trail.system' : 'trail.someone'),
          at: one.at,
          text: say(one),
        }))
      : [];
  if (calculated) {
    lines.push({ key: 'calculated', who: t('trail.system'), at: calculated.at, text: t('trail.calculated', { value: ltr(formatSar(calculated.amount)) }) });
    lines.sort((a, b) => b.at.localeCompare(a.at));
  }

  return (
    <section aria-labelledby={heading}>
      <h3 id={heading} className="font-semibold">
        {t('trail.title')}
      </h3>
      {shown.status === 'loading' ? (
        <LoadingState lines={2} label={t('trail.loading')} />
      ) : (
        <>
          {shown.status === 'failed' ? (
            <InlineMessage tone="warning" role="alert" className="mt-2">
              <p>{t('trail.failed')}</p>
              <Button type="button" size="sm" variant="outline" className="mt-2 max-md:h-11" onClick={reload}>
                {t('trail.retry')}
              </Button>
            </InlineMessage>
          ) : lines.length === 0 ? (
            <p className="mt-2 text-sm text-muted-foreground">{t('trail.none')}</p>
          ) : null}
          {lines.length > 0 ? (
            <ol className="mt-2.5 flex flex-col gap-3.5 border-s-2 border-border ps-4 text-sm">
              {lines.map(({ key, who, at, text }) => (
                <li key={key}>
                  <p className="font-semibold wrap-anywhere">{who}</p>
                  <p className="text-muted-foreground">{dates.instant(at)}</p>
                  <p className="wrap-anywhere text-muted-foreground">{text}</p>
                </li>
              ))}
            </ol>
          ) : null}
        </>
      )}
    </section>
  );
}
