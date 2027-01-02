import { type ReactNode, useId, useState } from 'react';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { useMonthLabel, useMyEmployee } from '@/modules/time/timeUi';
import { leaveApi } from './leaveApi';
import { CANCEL_REASON_MAX, CANCEL_REASON_MIN, type CancelRefusal, cancelReasonError, cancelRefusal, wholeMonth } from './leaveModel';
import type { LeaveCancellationPreview, LeavePayRun, LeaveRequest } from './leaveTypes';
import { Days, type useLeaveTypes } from './leaveUi';
import { useLeaveTranslation } from './useLeaveTranslation';

const LIMITS = { min: CANCEL_REASON_MIN, max: CANCEL_REASON_MAX };

/**
 * Who is offered to take an approved leave back (T-0221): the holder of `leave.type.manage`, never for his
 * own leave. Until the server says which employee he is, nothing is offered.
 */
export function useMayCancelLeave(): (request: LeaveRequest) => boolean {
  const manages = usePermissions().can(PERMISSION.leaveManage);
  const { state } = useMyEmployee();
  return (request) => manages && request.status === 'APPROVED' && state.status === 'ready' && state.data.employee_id !== request.employee_id;
}

/** HR takes back an approved leave that was entered wrongly: what it changes first, then the reason. */
export function CancelLeaveDialog({
  request,
  employeeName,
  leaveTypes,
  onClose,
  onCancelled,
}: {
  request: LeaveRequest;
  employeeName?: string;
  leaveTypes: ReturnType<typeof useLeaveTypes>;
  /** `stale`: the server's answer shows that the leave on the screen behind may have changed. */
  onClose: (stale: boolean) => void;
  onCancelled: (message: string) => void;
}) {
  const { t } = useLeaveTranslation();
  const client = useApiClient();
  const preview = useApiLoad(() => leaveApi.previewCancellation(client, request.id), [client, request.id]);
  const [reason, setReason] = useState('');
  const [reasonError, setReasonError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [refusedOnce, setRefusedOnce] = useState(false);

  const { state } = preview;
  const effect = state.status === 'ready' ? state.data : null;
  const open = effect !== null && effect.refusal === null;
  const previewRefusal = state.status === 'failed' ? cancelRefusal(state.failure.details) : null;

  async function submit(): Promise<boolean> {
    const wrong = cancelReasonError(reason);
    setReasonError(wrong);
    setFailure(null);
    setBusy(false);
    if (wrong) return true;
    setSaving(true);
    const outcome = await callApi(() => leaveApi.cancelApproved(client, request.id, reason.trim()));
    setSaving(false);
    if (outcome.ok) {
      const again = effect?.pay_runs.some((run) => run.status !== 'DRAFT' && run.status !== 'LOCKED');
      onCancelled(t(again ? 'takeBack.doneRuns' : 'takeBack.done'));
      return false;
    }
    if (outcome.failure.details.some((detail) => detail.field === 'reason')) {
      setReasonError('leave:takeBack.refused.LENGTH');
      return true;
    }
    const refusal = cancelRefusal(outcome.failure.details);
    if (refusal === 'PAYROLL_BUSY') setBusy(true);
    else if (refusal) {
      // The leave or its month changed meanwhile: the effect is read again and says what is true now.
      setRefusedOnce(true);
      preview.reload();
    } else setFailure(outcome.failure);
    return false;
  }

  let body: ReactNode;
  if (state.status === 'loading') {
    body = (
      <>
        <p role="status" className="text-sm text-muted-foreground">
          {t('takeBack.loading')}
        </p>
        <LoadingState lines={4} />
      </>
    );
  } else if (state.status === 'failed') {
    body = previewRefusal ? <Refused code={previewRefusal} /> : <ApiFailureState failure={state.failure} onRetry={preview.reload} headingLevel={3} />;
  } else {
    const accrual = leaveTypes.list.some((type) => type.code === request.leave_type_code && type.balance_rule === 'ACCRUAL');
    body = (
      <>
        {state.data.refusal ? <Refused code={state.data.refusal} /> : null}
        <Effect effect={state.data} typeName={leaveTypes.name(request.leave_type_code)} accrual={accrual} />
      </>
    );
  }

  return (
    <FormDialog
      title={employeeName ? t('takeBack.titleFor', { name: employeeName }) : t('takeBack.title')}
      description={t('takeBack.hint')}
      saving={saving}
      savingLabel={t('takeBack.saving')}
      failure={failure}
      hasErrors={reasonError !== null}
      onClose={() => onClose(refusedOnce || previewRefusal === 'NOT_APPROVED')}
      onSubmit={submit}
      submitLabel={t('takeBack.confirm')}
      submitVariant="destructive"
      dismissLabel={open ? t('takeBack.keep') : t('common.close')}
      hideSubmit={!open}
    >
      {body}
      {open ? (
        <>
          <InlineMessage tone="warning">{t('takeBack.absence')}</InlineMessage>
          <Field
            label={t('takeBack.reason')}
            hint={t('takeBack.reasonHint', LIMITS)}
            required
            error={reasonError ? t(reasonError, LIMITS) : undefined}
          >
            {(control) => <Input {...control} name="reason" autoComplete="off" value={reason} onChange={(event) => setReason(event.target.value)} />}
          </Field>
          {busy ? <Refused code="PAYROLL_BUSY" /> : null}
        </>
      ) : null}
    </FormDialog>
  );
}

function Refused({ code }: { code: CancelRefusal }) {
  const { t } = useLeaveTranslation();
  return (
    <InlineMessage tone="warning" role="alert">
      {/* Nobody takes his own leave back, so this is always said to HR. */}
      {t(code === 'SETTLED' ? 'settled.hr' : `takeBack.refused.${code}`)}
    </InlineMessage>
  );
}

/** The leave, the balance before and after, and the pay runs with a day of it. */
function Effect({ effect, typeName, accrual }: { effect: LeaveCancellationPreview; typeName: string; accrual: boolean }) {
  const { t } = useLeaveTranslation();
  const dates = useDateFormatters();
  const headingId = useId();
  const { balance, days } = effect;
  // With a locked run nothing will happen, so there is no "after" to show.
  const shown = effect.refusal ? null : balance;
  const rows: Array<{ label: string; value: ReactNode }> = [
    { label: t('col.type'), value: typeName },
    // What the leave took from the balance: half a day for a half-day leave (T-0253).
    { label: t('col.days'), value: <Days x100={effect.days_x100 ?? days * 100} /> },
    { label: t('col.from'), value: dates.civil(effect.start_date) },
    { label: t('col.to'), value: dates.civil(effect.end_date) },
    ...(shown
      ? [
          { label: t('takeBack.balanceBefore'), value: <Days x100={shown.available_before_x100} /> },
          { label: t('takeBack.balanceAfter'), value: <strong className="font-semibold"><Days x100={shown.available_after_x100} /></strong> },
        ]
      : []),
  ];
  return (
    <>
      <dl className="grid grid-cols-2 gap-x-6 gap-y-3 rounded-input border border-border p-3">
        {rows.map(({ label, value }) => (
          <div key={label} className="flex flex-col gap-1">
            <dt className="text-xs font-medium text-muted-foreground">{label}</dt>
            <dd className="text-sm">{value}</dd>
          </div>
        ))}
      </dl>
      {shown ? (
        <p className="text-xs text-muted-foreground">
          {t('takeBack.balanceAsOf', { date: dates.civil(shown.as_of) })}
          {accrual && shown.available_after_x100 - shown.available_before_x100 < days * 100 ? ` · ${t('takeBack.balanceLess')}` : null}
        </p>
      ) : effect.refusal ? null : (
        <p className="text-sm text-muted-foreground">{t('takeBack.noBalance')}</p>
      )}
      <section aria-labelledby={headingId} className="text-sm">
        <h3 id={headingId} className="mb-2 font-medium">
          {t('takeBack.runs')}
        </h3>
        {effect.pay_runs.length === 0 ? (
          <p className="text-muted-foreground">{t('takeBack.noRuns')}</p>
        ) : (
          <ul className="flex flex-col gap-2">
            {effect.pay_runs.map((run) => (
              <RunLine key={run.run_id} run={run} />
            ))}
          </ul>
        )}
      </section>
    </>
  );
}

function RunLine({ run }: { run: LeavePayRun }) {
  const { t } = useLeaveTranslation();
  const dates = useDateFormatters();
  const monthLabel = useMonthLabel();
  const month = wholeMonth(run.period_start, run.period_end);
  const period = month ? monthLabel(month) : t('takeBack.period', { from: dates.civil(run.period_start), to: dates.civil(run.period_end) });
  return (
    <li>
      <span className="font-medium">
        {period} · {t(`takeBack.runStatus.${run.status}`)}
      </span>
      <span className="block text-muted-foreground">{t(`takeBack.runNext.${run.status}`)}</span>
    </li>
  );
}
