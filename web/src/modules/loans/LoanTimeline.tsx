import { ApiFailureState, LoadingState } from '@/components/states';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { formatSar } from '@/modules/payroll/payrollModel';
import { loansApi } from './loansApi';
import { useMonthLabel } from './loansUi';
import type { LoanTimelineEntry } from './loanTypes';
import { useLoansTranslation } from './useLoansTranslation';

/** One event in words, from the values the server gives. */
export function useSentence(): (entry: LoanTimelineEntry, all: readonly LoanTimelineEntry[]) => string {
  const { t } = useLoansTranslation();
  const dates = useDateFormatters();
  const monthLabel = useMonthLabel();
  const event = (entry: LoanTimelineEntry): string =>
    t(`timeline.${entry.kind}`, {
      text: entry.text ?? '—',
      month: entry.month ? monthLabel(entry.month) : '—',
      to: entry.to_month ? monthLabel(entry.to_month) : '—',
      amount: entry.amount === null ? '—' : formatSar(entry.amount),
      before: entry.amount_before == null ? '—' : formatSar(entry.amount_before),
      count: entry.count ?? 0,
      defaultValue: t('timeline.OTHER'),
    });
  return (entry, all) => {
    // A loan that was forgiven in part or whole is closed, never repaid.
    if (entry.kind === 'COMPLETED' && all.some(({ kind }) => kind === 'FORGIVEN')) return t('timeline.closed');
    if (entry.kind === 'FORGIVEN' && entry.month === entry.to_month) return t((entry.count ?? 1) > 1 ? 'timeline.forgivenMonth' : 'timeline.forgivenOne', { count: entry.count ?? 1, amount: entry.amount === null ? '—' : formatSar(entry.amount), month: entry.month ? monthLabel(entry.month) : '—' });
    if (entry.kind === 'PAYOUT_DUE_CHANGED') {
      const { due_before: was, due_after: now } = entry;
      return t(now ? (was ? 'timeline.PAYOUT_DUE_CHANGED' : 'timeline.dueSet') : 'timeline.dueGone', { before: was ? dates.civil(was) : '—', after: now ? dates.civil(now) : '—' });
    }
    const { installment_before: before, installment_after: after } = entry;
    if (before == null || after == null || before === after) return event(entry);
    return `${event(entry)} ${t('timeline.installment', { before: formatSar(before), after: formatSar(after) })}`;
  };
}

/** What happened to the loan, oldest first. `revision` grows with every change made on the page. */
export function LoanTimeline({ id, revision }: { id: string; revision: number }) {
  const { t } = useLoansTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const sentence = useSentence();
  const { state, reload } = useApiLoad(() => loansApi.timeline(client, id), [client, id, revision]);
  return (
    <section aria-labelledby="loan-timeline">
      <h2 id="loan-timeline" className="mb-2 text-base font-semibold">
        {t('timeline.title')}
      </h2>
      {state.status === 'loading' ? (
        <LoadingState lines={4} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} />
      ) : (
        <ol aria-labelledby="loan-timeline" className="flex flex-col gap-3 border-s border-border ps-4 text-sm">
          {state.data.items.map((entry, index) => (
            <li key={index}>
              <p>{sentence(entry, state.data.items)}</p>
              {entry.reason ? <p className="text-muted-foreground">{t('change.because', { reason: entry.reason })}</p> : null}
              <p className="text-xs text-muted-foreground">{dates.instant(entry.at)}</p>
            </li>
          ))}
        </ol>
      )}
    </section>
  );
}
