import { useState } from 'react';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { mayWithdrawOvertime } from './overtimeRequestModel';
import { WITHDRAW_REASON } from './shortAbsenceModel';
import { timeApi } from './timeApi';
import type { OvertimeRequest } from './timeTypes';
import { useDuration, useMyEmployee } from './timeUi';
import { useTimeTranslation } from './useTimeTranslation';

/** Whether this user is offered to take an approved overtime request back. Until the server says who he is, he is not. */
export function useMayWithdrawOvertime(): (request: OvertimeRequest) => boolean {
  const { can } = usePermissions();
  const { state } = useMyEmployee();
  const today = useTodayCivilDate();
  const who = {
    me: state.status === 'ready' ? (state.data.employee_id ?? '') : null,
    submits: can(PERMISSION.timeCorrectionSubmit),
    manages: can(PERMISSION.timeSheetManage),
  };
  return (request) => mayWithdrawOvertime(request, who, today);
}

const REFUSED = { OWN_RECORD: 'overtime.withdraw.begun', NOT_APPROVED: 'overtime.withdraw.notApproved' } as const;

/** Takes an APPROVED overtime request back: what it changes, then the reason. */
export function WithdrawOvertimeDialog({
  request,
  own,
  onClose,
  onWithdrawn,
}: {
  request: OvertimeRequest;
  own: boolean;
  /** `stale`: the answer shows that what is on the screen behind is out of date. */
  onClose: (stale: boolean) => void;
  onWithdrawn: (request: OvertimeRequest) => void;
}) {
  const { t } = useTimeTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const duration = useDuration();
  const [reason, setReason] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [refused, setRefused] = useState<keyof typeof REFUSED | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);

  async function submit(): Promise<boolean> {
    const length = [...reason.trim()].length;
    const wrong = length < WITHDRAW_REASON.min || length > WITHDRAW_REASON.max ? t('short.withdraw.length', WITHDRAW_REASON) : null;
    setError(wrong);
    setFailure(null);
    if (wrong) return true;
    setSaving(true);
    const outcome = await callApi(() => timeApi.withdrawOvertimeRequest(client, request.id, reason.trim()));
    setSaving(false);
    if (outcome.ok) {
      onWithdrawn(outcome.data);
      return false;
    }
    const { details } = outcome.failure;
    if (details.some((detail) => detail.field === 'reason')) {
      setError(t('short.withdraw.length', WITHDRAW_REASON));
      return true;
    }
    const code = details.map((detail) => detail.code).find((found): found is keyof typeof REFUSED => Object.hasOwn(REFUSED, found));
    if (code) setRefused(code);
    else setFailure(outcome.failure);
    return false;
  }

  return (
    <FormDialog
      title={t('overtime.withdraw.title')}
      description={`${dates.civil(request.work_date)} · ${duration(request.minutes)}`}
      saving={saving}
      failure={failure}
      hasErrors={error !== null}
      onClose={() => onClose(refused !== null)}
      onSubmit={submit}
      submitLabel={t('overtime.withdraw.confirm')}
      submitVariant="destructive"
      dismissLabel={t(refused ? 'short.withdraw.close' : 'short.withdraw.keep')}
      hideSubmit={refused !== null}
    >
      {refused ? (
        <InlineMessage tone="warning" role="alert">
          {t(REFUSED[refused])}
        </InlineMessage>
      ) : (
        <>
          <InlineMessage tone="warning">
            <p>{t('overtime.withdraw.effect')}</p>
            {own ? null : <p className="mt-1">{t('short.withdraw.told')}</p>}
          </InlineMessage>
          <Field
            label={t('short.withdraw.reason')}
            required
            hint={t(own ? 'short.withdraw.length' : 'short.withdraw.reasonHint', WITHDRAW_REASON)}
            error={error ?? undefined}
          >
            {(control) => <Input {...control} name="reason" autoComplete="off" value={reason} onChange={(event) => setReason(event.target.value)} />}
          </Field>
        </>
      )}
    </FormDialog>
  );
}
