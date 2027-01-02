import { CircleCheckIcon, CircleDotIcon, CircleMinusIcon, TriangleAlertIcon, XIcon } from 'lucide-react';
import { forwardRef } from 'react';
import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import { Field, type FieldControlProps, InlineMessage, Input } from '@/components/ui/field';
import { useDateFormatters } from '@/lib/date';
import { Badge, Ltr } from '@/modules/approvals/approvalsUi';
import { TIME_PATHS } from '../../paths';
import type { SheetBoardAction, SheetBoardIssue, SheetBoardState } from '../sheetTypes';
import { useSheetText } from '../sheetUi';
import { useSheetTranslation } from '../useSheetTranslation';
import { type Period, type Refusal, isMinuteKind, issueKey } from './boardModel';

/** The name of an action; a waiver on one issue says what it does to that kind. */
export function useActionLabel() {
  const { t } = useSheetTranslation();
  return (action: SheetBoardAction, issue?: SheetBoardIssue | null): string =>
    action === 'WAIVE' && issue ? t(`board.waive.${issue.kind}`) : t(`board.act.${action}`);
}

const STATE_LOOK = {
  OPEN: { tone: 'warning', icon: CircleDotIcon },
  APPLIED: { tone: 'info', icon: CircleCheckIcon },
  WAIVED: { tone: 'muted', icon: CircleMinusIcon },
} as const satisfies Record<SheetBoardState, { tone: 'warning' | 'info' | 'muted'; icon: unknown }>;

export function StateBadge({ state }: { state: SheetBoardState }) {
  const { t } = useSheetTranslation();
  const look = STATE_LOOK[state];
  return (
    <Badge tone={look.tone} icon={look.icon}>
      {t(`board.state.${state}`)}
    </Badge>
  );
}

/** One issue: who, which day, what happened, what was decided, and the actions its flags allow. */
export function BoardRow({
  issue,
  month,
  selected,
  onSelect,
  onAct,
  busy,
}: {
  issue: SheetBoardIssue;
  month: string;
  selected: boolean;
  /** Absent when the issue cannot be chosen (no action allowed). */
  onSelect?: (issue: SheetBoardIssue, on: boolean) => void;
  onAct: (action: SheetBoardAction, issue: SheetBoardIssue) => void;
  busy: boolean;
}) {
  const { t } = useSheetTranslation();
  const text = useSheetText();
  const dates = useDateFormatters();
  const label = useActionLabel();
  const subject = text.subject(issue);
  const name = text.name(issue.employee);
  const minutes = isMinuteKind(issue.kind);
  const facts = [...(minutes ? text.deviations(issue) : []), ...text.times(issue.check_in, issue.check_out)];
  const decision = issue.decision;

  return (
    <li data-row={issueKey(issue)} className="flex flex-col gap-3 border-t border-border px-4 py-3 first:border-t-0 sm:flex-row sm:items-start">
      <div className="flex min-w-0 grow items-start gap-3">
        {onSelect ? (
          <label className="-m-3 flex shrink-0 p-3.5">
            <input
              type="checkbox"
              className="size-4 accent-primary"
              checked={selected}
              aria-label={t('bulk.pick', { subject })}
              onChange={(event) => onSelect(issue, event.target.checked)}
            />
          </label>
        ) : null}
        <div className="flex min-w-0 flex-col gap-1">
          <p className="flex flex-wrap items-baseline gap-x-3 gap-y-0.5 text-sm">
            <bdi className="font-semibold">{name}</bdi>
            <Ltr>{issue.employee.employee_code}</Ltr>
            <span>{text.day(issue.work_date)}</span>
          </p>
          <p className="flex flex-wrap items-center gap-2 text-sm">
            <span className="font-medium">{t(`board.kind.${issue.kind}`)}</span>
            <StateBadge state={issue.state} />
          </p>
          {facts.length > 0 ? <p className="text-sm">{facts.join(' · ')}</p> : null}
          {issue.deduction_exempt ? <p className="text-xs text-muted-foreground">{t('effect.exempt')}</p> : null}
          {minutes && issue.state === 'APPLIED' ? (
            <p className="text-xs text-muted-foreground">
              {issue.deducted_minutes > 0 ? t('board.row.deducted', { value: text.duration(issue.deducted_minutes) }) : t('board.row.noDeduction')}
            </p>
          ) : null}
          {decision ? (
            <p className="text-xs text-muted-foreground">
              {t(`decision.${decision.decision}`, { minutes: text.duration(decision.accepted_minutes ?? 0) })}
              {'. '}
              {text.decidedBy(decision.decided_by, issue.employee, dates.instant(decision.decided_at))}
            </p>
          ) : null}
          {decision?.reason ? <p className="text-xs text-muted-foreground">{t('board.row.reason', { reason: decision.reason })}</p> : null}
          {issue.day_changed ? (
            <p className="flex items-start gap-1.5 text-xs text-warning-fg">
              <TriangleAlertIcon aria-hidden="true" className="mt-0.5 size-3.5 shrink-0" />
              {t('board.row.dayChanged')}
            </p>
          ) : null}
          {issue.own_record && issue.actions.length === 0 ? <p className="text-xs text-muted-foreground">{t('own.row')}</p> : null}
        </div>
      </div>
      <div className="flex shrink-0 flex-wrap items-center gap-2">
        {issue.actions.length > 0 ? (
          <div role="group" aria-label={t('board.row.actions', { subject })} className="flex flex-wrap gap-2">
            {issue.actions.map((action, index) => (
              <Button
                key={action}
                type="button"
                size="sm"
                className="max-sm:h-11"
                variant={index === 0 && action !== 'UNDO' ? 'default' : 'outline'}
                disabled={busy}
                onClick={() => onAct(action, issue)}
              >
                {label(action, issue)}
              </Button>
            ))}
          </div>
        ) : null}
        <Link
          href={TIME_PATHS.employeeMonth(issue.employee.id, month)}
          aria-label={t('board.row.open', { name })}
          className="flex min-h-(--control-height) items-center text-sm font-medium text-primary underline-offset-4 hover:underline"
        >
          {t('board.row.openShort')}
        </Link>
      </div>
    </li>
  );
}

/** One day or several days of the month; only whole valid periods reach the board. */
export function PeriodPicker({
  period,
  bounds,
  onChange,
  yesterday,
  whole,
}: {
  period: Period;
  /** The days that can be chosen: the month, up to its last day that is over. */
  bounds: Period;
  onChange: (period: Period) => void;
  /** Yesterday when it is inside the month. */
  yesterday: string | null;
  whole: Period;
}) {
  const { t } = useSheetTranslation();
  const single = period.from === period.to;
  const clamp = (value: string) => (value < bounds.from ? bounds.from : value > bounds.to ? bounds.to : value);
  const dateInput = (value: string, set: (value: string) => void) => (control: FieldControlProps) => (
    <Input
      {...control}
      type="date"
      dir="ltr"
      min={bounds.from}
      max={bounds.to}
      value={value}
      onChange={(event) => event.target.value && set(clamp(event.target.value))}
    />
  );

  return (
    <fieldset className="mb-4 flex flex-col gap-3">
      <legend className="mb-2 text-sm font-medium">{t('board.period.label')}</legend>
      <div className="flex flex-wrap items-center gap-2">
        <Button type="button" size="sm" variant={single ? 'secondary' : 'outline'} aria-pressed={single} onClick={() => onChange({ from: period.from, to: period.from })}>
          {t('board.period.day')}
        </Button>
        <Button
          type="button"
          size="sm"
          variant={single ? 'outline' : 'secondary'}
          aria-pressed={!single}
          onClick={() => (single ? onChange(whole) : undefined)}
        >
          {t('board.period.range')}
        </Button>
        {yesterday ? (
          <Button type="button" size="sm" variant="ghost" onClick={() => onChange({ from: yesterday, to: yesterday })}>
            {t('board.period.yesterday')}
          </Button>
        ) : null}
        <Button type="button" size="sm" variant="ghost" onClick={() => onChange(whole)}>
          {t('board.period.month')}
        </Button>
      </div>
      <div className="flex flex-wrap items-end gap-3">
        {single ? (
          <Field label={t('board.period.date')} className="w-full sm:w-48">
            {dateInput(period.from, (value) => onChange({ from: value, to: value }))}
          </Field>
        ) : (
          <>
            <Field label={t('board.period.from')} className="w-full sm:w-48">
              {dateInput(period.from, (value) => onChange({ from: value, to: period.to < value ? value : period.to }))}
            </Field>
            <Field label={t('board.period.to')} className="w-full sm:w-48">
              {dateInput(period.to, (value) => onChange({ from: period.from < value ? period.from : value, to: value }))}
            </Field>
          </>
        )}
      </div>
    </fieldset>
  );
}

/**
 * The answer of the last action (q687-7): how many were done, and each refused issue with its reason, a single
 * issue included. Stays until it is closed or the next action.
 */
export const Outcome = forwardRef<
  HTMLDivElement,
  { action: string; done: number; refusals: readonly Refusal[]; onDismiss: () => void }
>(function Outcome({ action, done, refusals, onDismiss }, ref) {
  const { t } = useSheetTranslation();
  const text = useSheetText();
  const refused = refusals.length;
  const summary =
    refused === 0
      ? t('board.outcome.allDone', { action, n: done })
      : done === 0
        ? t('board.outcome.noneDone', { action })
        : t('board.outcome.someRefused', { action, done, refused });
  return (
    <div ref={ref} tabIndex={-1} aria-label={t('board.outcome.label')} className="mb-4 outline-none" role="region">
      <InlineMessage tone={refused === 0 ? 'success' : done === 0 ? 'danger' : 'warning'} role="status">
        <div className="flex items-start gap-3">
          <div className="flex grow flex-col gap-2">
            <p className="font-medium">{summary}</p>
            {refused > 0 ? (
              <ul aria-label={t('board.outcome.refusedList')} className="flex flex-col gap-1.5">
                {refusals.map(({ issue, code }) => (
                  <li key={issueKey(issue)} className="text-sm">
                    <bdi className="font-medium">{text.subject(issue)}</bdi>
                    {' · '}
                    {t(`board.kind.${issue.kind}`)}
                    {': '}
                    {t(`board.refused.${code}`)}
                  </li>
                ))}
              </ul>
            ) : null}
          </div>
          <Button type="button" size="sm" variant="ghost" className="shrink-0" aria-label={t('board.outcome.dismiss')} onClick={onDismiss}>
            <XIcon aria-hidden="true" className="size-4" />
          </Button>
        </div>
      </InlineMessage>
    </div>
  );
});
