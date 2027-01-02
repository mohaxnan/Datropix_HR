import { type ReactNode, useEffect, useId, useState } from 'react';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { REASON_LIMITS, changeRefusal, dateBounds, dateError, reasonError, reasonRequired, toChangeInput } from './leaveChangeModel';
import { dayWords, formatDaysX100, wholeMonth } from './leaveModel';
import { leaveApi } from './leaveApi';
import type { LeaveChangeKind, LeaveChangePreview, LeavePayRun } from './leaveTypes';
import { Days } from './leaveUi';
import { useLeaveTranslation } from './useLeaveTranslation';

const PREVIEW_DELAY_MS = 300;

/** The leave a change is about, as every list of this module holds it. */
export interface ChangedLeave {
  id: string;
  leave_type_code: string;
  start_date: string;
  end_date: string;
}

type Effect = { status: 'idle' } | { status: 'loading' } | { status: 'ready'; data: LeaveChangePreview } | { status: 'failed'; failure: ApiFailure };

/**
 * One request to change an approved leave (T-0153): cancel it, return early, extend it or confirm the return. The leave is
 * read first, so the form opens only for what the server takes now. What the change does to the days, the balance and the
 * pay runs is the server's own preview; this form adds nothing to it.
 */
export function LeaveChangeDialog({
  leave,
  kind,
  own,
  employeeId,
  employeeName,
  typeName,
  onClose,
  onSent,
}: {
  leave: ChangedLeave;
  kind: LeaveChangeKind;
  /** The reader's own leave; otherwise it is sent for somebody else and always needs a reason. */
  own: boolean;
  employeeId: string;
  employeeName?: string;
  typeName: string;
  /** `stale`: the leave on the page behind may have changed. */
  onClose: (stale: boolean) => void;
  onSent: (message: string) => void;
}) {
  const { t } = useLeaveTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const today = useTodayCivilDate();
  const sheet = useApiLoad(() => leaveApi.changesOf(client, leave.id), [client, leave.id]);
  const [date, setDate] = useState('');
  const [reason, setReason] = useState('');
  const [errors, setErrors] = useState<{ date: string | null; reason: string | null }>({ date: null, reason: null });
  const [refused, setRefused] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);
  const [effect, setEffect] = useState<Effect>({ status: 'idle' });
  const [again, setAgain] = useState(0);
  /** What the days of an extension may still take, asked when the balance was not enough. */
  const [left, setLeft] = useState<number | null>(null);

  const bounds = dateBounds(kind, leave, today);
  const open = sheet.state.status === 'ready' && sheet.state.data.follow_ups.includes(kind);
  const askable = open && dateError(kind, date, leave, today) === null;
  const needsReason = reasonRequired(kind, own);

  useEffect(() => {
    if (!askable) {
      setEffect({ status: 'idle' });
      return;
    }
    let active = true;
    setEffect({ status: 'loading' });
    const timer = window.setTimeout(
      () => {
        void callApi(() => leaveApi.previewChange(client, leave.id, toChangeInput(kind, date, ''))).then((outcome) => {
          if (!active) return;
          if (outcome.ok) {
            setEffect({ status: 'ready', data: outcome.data });
            return;
          }
          const said = changeRefusal(kind, outcome.failure.details, own);
          if (said.whole) setRefused(said.whole);
          if (said.date) setErrors((prev) => ({ ...prev, date: said.date }));
          setEffect(said.whole || said.date ? { status: 'idle' } : { status: 'failed', failure: outcome.failure });
        });
      },
      kind === 'CANCEL' ? 0 : PREVIEW_DELAY_MS,
    );
    return () => {
      active = false;
      window.clearTimeout(timer);
    };
  }, [client, leave.id, kind, own, date, askable, again]);

  const short = errors.date === 'leave:error.INSUFFICIENT_BALANCE';
  useEffect(() => {
    setLeft(null);
    if (!short) return;
    let active = true;
    const query = { leave_type_code: leave.leave_type_code, start_date: leave.start_date, end_date: date, employee_id: employeeId };
    void callApi(() => leaveApi.dayCount(client, query)).then((outcome) => {
      if (active && outcome.ok) setLeft(outcome.data.available_x100 ?? null);
    });
    return () => {
      active = false;
    };
  }, [client, short, date, leave.leave_type_code, leave.start_date, employeeId]);

  async function submit(): Promise<boolean> {
    // What the preview refused about this very date stays said until the date changes.
    const found = { date: dateError(kind, date, leave, today) ?? errors.date, reason: reasonError(reason, needsReason) };
    setErrors(found);
    setFailure(null);
    if (found.date || found.reason) return true;
    // Nothing is sent before its effect was shown.
    if (effect.status !== 'ready') return false;
    setSaving(true);
    const outcome = await callApi(() => leaveApi.submitChange(client, leave.id, toChangeInput(kind, date, reason)));
    setSaving(false);
    if (outcome.ok) {
      onSent(t(`change.sent.${kind}`));
      return false;
    }
    const said = changeRefusal(kind, outcome.failure.details, own);
    setRefused(said.whole);
    setErrors({ date: said.date, reason: said.reason });
    if (!said.whole && !said.date && !said.reason) setFailure(outcome.failure);
    return said.date !== null || said.reason !== null;
  }

  const errorText = (key: string | null) =>
    key ? t(key, { ...REASON_LIMITS, start: dates.civil(leave.start_date), end: dates.civil(leave.end_date) }) : undefined;

  const dateProblem =
    short && left !== null ? t('change.refused.BALANCE_LEFT', { days: t('common.days', { ...dayWords(formatDaysX100(Math.max(0, left))) }) }) : errorText(errors.date);

  let body: ReactNode;
  if (sheet.state.status === 'loading') body = <LoadingState lines={4} />;
  else if (sheet.state.status === 'failed') body = <ApiFailureState failure={sheet.state.failure} onRetry={sheet.reload} headingLevel={3} />;
  else if (!open || refused) {
    body = (
      <InlineMessage tone="warning" role="alert">
        {t(refused ?? 'change.refused.NOT_OPEN')}
      </InlineMessage>
    );
  } else {
    const hints = [
      date && askable ? dates.civil(date) : null,
      kind === 'CONFIRM_RETURN' ? t('change.expected', { date: dates.civil(sheet.state.data.expected_return_date) }) : null,
    ].filter(Boolean);
    body = (
      <>
        {bounds ? (
          <Field label={t(`change.date.${kind}`)} required hint={hints.join(' · ') || undefined} error={dateProblem}>
            {(control) => (
              <Input
                {...control}
                name="change_date"
                type="date"
                dir="ltr"
                min={bounds.min}
                max={bounds.max ?? undefined}
                value={date}
                onChange={(event) => {
                  setDate(event.target.value);
                  setErrors((prev) => ({ ...prev, date: null }));
                }}
              />
            )}
          </Field>
        ) : null}
        <div role="status" aria-live="polite" className="empty:absolute">
          {effect.status === 'loading' ? <p className="text-sm text-muted-foreground">{t('change.counting')}</p> : null}
        </div>
        {effect.status === 'failed' ? <ApiFailureState failure={effect.failure} onRetry={() => setAgain((n) => n + 1)} headingLevel={3} /> : null}
        {effect.status === 'ready' ? <ChangeEffect effect={effect.data} own={own} /> : null}
        <Field
          label={t('change.reason')}
          required={needsReason}
          hint={t(own ? 'change.reasonHint' : 'change.reasonHintFor', REASON_LIMITS)}
          error={errorText(errors.reason)}
        >
          {(control) => (
            <textarea
              {...control}
              name="reason"
              rows={2}
              className="w-full rounded-input border border-input bg-card px-3 py-2 text-sm text-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background aria-invalid:border-danger-border"
              value={reason}
              onChange={(event) => {
                setReason(event.target.value);
                setErrors((prev) => ({ ...prev, reason: null }));
              }}
            />
          )}
        </Field>
      </>
    );
  }

  return (
    <FormDialog
      title={employeeName && !own ? `${t(`change.action.${kind}`)}: ${employeeName}` : t(`change.action.${kind}`)}
      description={t(`change.hint.${kind}`)}
      saving={saving}
      savingLabel={t('change.sending')}
      failure={failure}
      hasErrors={errors.date !== null || errors.reason !== null}
      stickyActions
      onClose={() => onClose(refused !== null || (sheet.state.status === 'ready' && !open))}
      onSubmit={submit}
      submitLabel={t('change.send')}
      dismissLabel={t('common.close')}
      submitDisabled={askable && effect.status !== 'ready'}
      hideSubmit={!open || refused !== null}
    >
      <p className="text-sm">{t('change.leave', { type: typeName, from: dates.civil(leave.start_date), to: dates.civil(leave.end_date) })}</p>
      {body}
    </FormDialog>
  );
}

/** Days, balance and pay runs, exactly as the preview gives them. */
function ChangeEffect({ effect, own }: { effect: LeaveChangePreview; own: boolean }) {
  const { t } = useLeaveTranslation();
  const dates = useDateFormatters();
  const headingId = useId();
  const runsId = useId();
  const { balance } = effect;
  const rows: Array<{ label: string; before: ReactNode; after: ReactNode }> = [
    {
      label: t('change.lastDay'),
      before: dates.civil(effect.end_date_before),
      after: effect.end_date_after ? dates.civil(effect.end_date_after) : t('change.noLeave'),
    },
    { label: t('change.leaveDays'), before: <Days x100={effect.days_before_x100} />, after: <Days x100={effect.days_after_x100} /> },
    ...(balance
      ? [{ label: t('change.balance'), before: <Days x100={balance.available_before_x100} />, after: <Days x100={balance.available_after_x100} /> }]
      : []),
  ];
  return (
    <section aria-labelledby={headingId} className="flex flex-col gap-3 rounded-input border border-border p-3 text-sm">
      <h3 id={headingId} className="font-medium">
        {t('change.effect')}
      </h3>
      <table className="w-full">
        <thead className="text-xs text-muted-foreground">
          <tr>
            <td />
            <th scope="col" className="py-1 text-start font-medium">{t('change.now')}</th>
            <th scope="col" className="py-1 text-start font-medium">{t('change.after')}</th>
          </tr>
        </thead>
        <tbody>
          {rows.map((row) => (
            <tr key={row.label} className="border-t border-border align-top">
              <th scope="row" className="py-2 pe-3 text-start font-normal text-muted-foreground">{row.label}</th>
              <td className="py-2 pe-3">{row.before}</td>
              <td className="py-2 font-medium">{row.after}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <p className="text-xs text-muted-foreground">
        {balance ? t('takeBack.balanceAsOf', { date: dates.civil(balance.as_of) }) : t('takeBack.noBalance')}
      </p>
      <div>
        <h4 id={runsId} className="mb-1 font-medium">
          {t('change.runs')}
        </h4>
        {effect.pay_runs.length === 0 ? (
          <p className="text-muted-foreground">{t('change.noRuns')}</p>
        ) : (
          <ul aria-labelledby={runsId} className="flex flex-col gap-2">
            {effect.pay_runs.map((run) => (
              <PayRunLine key={run.run_id} run={run} own={own} />
            ))}
          </ul>
        )}
      </div>
      {effect.kind === 'CANCEL' || effect.kind === 'EARLY_RETURN' ? (
        <InlineMessage tone="warning">{t(effect.kind === 'CANCEL' ? 'takeBack.absence' : 'change.absence')}</InlineMessage>
      ) : null}
      {effect.pay_may_differ ? <InlineMessage tone="warning">{t(`change.payMayDiffer.${own ? 'mine' : 'hr'}`)}</InlineMessage> : null}
    </section>
  );
}

function PayRunLine({ run, own }: { run: LeavePayRun; own: boolean }) {
  const { t } = useLeaveTranslation();
  const dates = useDateFormatters();
  const monthLabel = useMonthLabel();
  const month = wholeMonth(run.period_start, run.period_end);
  const period = month ? monthLabel(month) : t('takeBack.period', { from: dates.civil(run.period_start), to: dates.civil(run.period_end) });
  const step = run.status === 'LOCKED' ? 'LOCKED' : run.status === 'DRAFT' ? 'DRAFT' : 'CALCULATED';
  return (
    <li>
      <span className="font-medium">
        {period} · {t(`takeBack.runStatus.${run.status}`)}
      </span>
      <span className="block text-muted-foreground">{t(`change.run.${own ? 'mine' : 'hr'}.${step}`)}</span>
    </li>
  );
}
