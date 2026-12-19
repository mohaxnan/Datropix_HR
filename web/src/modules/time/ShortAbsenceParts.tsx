import { CircleCheckIcon, CircleMinusIcon, CircleXIcon, ClockIcon, type LucideIcon, Undo2Icon } from 'lucide-react';
import { useState } from 'react';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { Badge, FormDialog, useMyMembershipId } from '@/modules/approvals/approvalsUi';
import { WITHDRAW_REASON, mayWithdraw } from './shortAbsenceModel';
import { timeApi } from './timeApi';
import type { ShortAbsence, ShortAbsenceStatus } from './timeTypes';
import { ClockRange, useMyEmployee } from './timeUi';
import { useTimeTranslation } from './useTimeTranslation';

const LOOK: Record<ShortAbsenceStatus, { tone: 'info' | 'success' | 'danger' | 'muted'; icon: LucideIcon }> = {
  PENDING: { tone: 'info', icon: ClockIcon },
  APPROVED: { tone: 'success', icon: CircleCheckIcon },
  REJECTED: { tone: 'danger', icon: CircleXIcon },
  CANCELLED: { tone: 'muted', icon: CircleMinusIcon },
  WITHDRAWN: { tone: 'muted', icon: Undo2Icon },
};

/** Status = icon shape + words, never colour alone. */
export function ShortAbsenceStatusBadge({ status }: { status: ShortAbsenceStatus }) {
  const { t } = useTimeTranslation();
  const look = LOOK[status] ?? LOOK.PENDING;
  return (
    <Badge tone={look.tone} icon={look.icon}>
      {t(`short.status.${status}`)}
    </Badge>
  );
}

/** Whether this user is offered to take an approved one back. Until the server says who he is, he is not. */
export function useMayWithdraw(): (absence: ShortAbsence) => boolean {
  const { can } = usePermissions();
  const { state } = useMyEmployee();
  const who = {
    me: state.status === 'ready' ? (state.data.employee_id ?? '') : null,
    submits: can(PERMISSION.timeCorrectionSubmit),
    manages: can(PERMISSION.timeSheetManage),
  };
  return (absence) => mayWithdraw(absence, who, Date.now());
}

/**
 * Who took it back, when and why. The API names a membership only, so "you" or nobody. `words`: the short
 * absence's sentences or the overtime request's (both records carry the same withdrawal).
 */
export function WithdrawalNote({ absence, words = 'short' }: { absence: Pick<ShortAbsence, 'withdrawal'>; words?: 'short' | 'overtime' }) {
  const { t } = useTimeTranslation();
  const dates = useDateFormatters();
  const me = useMyMembershipId();
  const { withdrawal } = absence;
  if (!withdrawal) return null;
  const date = dates.instant(withdrawal.withdrawn_at);
  return (
    <>
      <p>{t(me !== null && withdrawal.withdrawn_by_membership_id === me ? `${words}.withdrawn.byYou` : `${words}.withdrawn.at`, { date })}</p>
      <p className="break-words">{t('short.withdrawn.reason', { reason: withdrawal.reason })}</p>
    </>
  );
}

const REFUSED = { OWN_RECORD: 'short.withdraw.begun', NOT_APPROVED: 'short.withdraw.notApproved' } as const;

/** Takes an APPROVED short absence back: what it changes, then the reason. */
export function WithdrawShortAbsenceDialog({
  absence,
  own,
  onClose,
  onWithdrawn,
}: {
  absence: ShortAbsence;
  own: boolean;
  /** `stale`: the answer shows that what is on the screen behind is out of date. */
  onClose: (stale: boolean) => void;
  onWithdrawn: (absence: ShortAbsence) => void;
}) {
  const { t } = useTimeTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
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
    const outcome = await callApi(() => timeApi.withdrawShortAbsence(client, absence.id, reason.trim()));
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
      title={t('short.withdraw.title')}
      description={
        <>
          {dates.civil(absence.work_date)} · <ClockRange from={absence.starts_at} to={absence.ends_at} />
        </>
      }
      saving={saving}
      failure={failure}
      hasErrors={error !== null}
      onClose={() => onClose(refused !== null)}
      onSubmit={submit}
      submitLabel={t('short.withdraw.confirm')}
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
            <p>{t('short.withdraw.effect')}</p>
            {own ? null : <p className="mt-1">{t('short.withdraw.told')}</p>}
          </InlineMessage>
          <Field label={t('short.withdraw.reason')} required hint={t(own ? 'short.withdraw.length' : 'short.withdraw.reasonHint', WITHDRAW_REASON)} error={error ?? undefined}>
            {(control) => <Input {...control} name="reason" autoComplete="off" value={reason} onChange={(event) => setReason(event.target.value)} />}
          </Field>
        </>
      )}
    </FormDialog>
  );
}
