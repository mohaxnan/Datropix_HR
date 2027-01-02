import { CircleCheckIcon, CircleMinusIcon, CircleXIcon, ClockIcon, type LucideIcon, Undo2Icon } from 'lucide-react';
import { useId, useState } from 'react';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { Badge, FormDialog, useMyMembershipId } from '@/modules/approvals/approvalsUi';
import { WITHDRAW_REASON, becomesExcused, excuseProblemKey, figureRows, isWholeDay, leftOfLimit, mayWithdraw, remainingLimits, staysAbsent } from './shortAbsenceModel';
import { timeApi } from './timeApi';
import type { ExcusePolicyProblem, ExcuseRemaining, ShortAbsence, ShortAbsenceDayEffect, ShortAbsenceExcusePolicy, ShortAbsencePreview, ShortAbsenceStatus } from './timeTypes';
import { ClockRange, useDuration, useMonthLabel, useMyEmployee } from './timeUi';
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

/** When he is away: the hours, or that it is the whole work day. */
export function ShortAbsenceTime({ absence }: { absence: Pick<ShortAbsence, 'kind' | 'starts_at' | 'ends_at'> }) {
  const { t } = useTimeTranslation();
  return isWholeDay(absence) ? <span>{t('short.kind.FULL_DAY')}</span> : <ClockRange from={absence.starts_at} to={absence.ends_at} />;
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

/**
 * Why the employee's excuse policy refuses the request (T-0237 slice 2). A limit refusal also says what is left of
 * that limit before this request; `remaining` is the preview's, null when it could not be read. `kind`: the part of
 * the day the hours are, to name it when that part is what the policy refuses.
 */
export function ExcuseProblemMessage({
  problem,
  remaining,
  kind,
}: {
  problem: ExcusePolicyProblem;
  remaining: ExcuseRemaining | null | undefined;
  kind?: ShortAbsencePreview['kind'];
}) {
  const { t } = useTimeTranslation();
  const duration = useDuration();
  const left = leftOfLimit(problem, remaining);
  return (
    <InlineMessage tone="danger" role="alert">
      <p>{t(excuseProblemKey(problem, kind))}</p>
      {left ? (
        <p className="mt-1 font-medium">
          {left.value === 0
            ? t(`short.policy.nothingLeft.${problem}`)
            : t(`short.policy.leftNow.${problem}`, left.unit === 'minutes' ? { value: duration(left.value) } : { n: left.value })}
        </p>
      ) : null}
    </InlineMessage>
  );
}

/** The excuse policy the request is checked against: its name and what it leaves of this kind of reason. */
export function ExcusePolicyFacts({ policy }: { policy: ShortAbsenceExcusePolicy }) {
  const { t } = useTimeTranslation();
  const duration = useDuration();
  // No policy id: the company has no excuse policy yet, so nothing is limited and there is nothing to name.
  if (policy.policy_id === null) return null;
  const limits = remainingLimits(policy.remaining);
  return (
    <section aria-label={t('short.policy.title')} className="flex flex-col gap-1 rounded-card border border-border bg-muted px-3 py-2 text-sm">
      {policy.name ? <p className="font-medium">{t('short.policy.name', { name: policy.name })}</p> : null}
      {limits.length === 0 ? (
        <p>{t('short.policy.noLimits')}</p>
      ) : (
        <>
          <p>{t('short.policy.before')}</p>
          <ul className="list-disc ps-5">
            {limits.map(({ limit, unit, value }) => (
              <li key={limit}>{t(`short.policy.left.${limit}`, unit === 'minutes' ? { value: duration(value) } : { n: value })}</li>
            ))}
          </ul>
          <p className="text-xs text-muted-foreground">{t('short.policy.apart')}</p>
        </>
      )}
    </section>
  );
}

/**
 * What approving a short absence changes, in minutes (T-0237 slice 2): the day without the request and with it
 * approved, and the month so far. The requester reads it before sending, the approver before deciding; on a decided
 * request these are the figures kept with the decision. Minutes only: payroll prices what is deducted.
 */
export function DayEffectFigures({ effect, month }: { effect: ShortAbsenceDayEffect; month: string }) {
  const { t } = useTimeTranslation();
  const duration = useDuration();
  const monthLabel = useMonthLabel();
  const dates = useDateFormatters();
  const headingId = useId();
  const rows = figureRows(effect);
  const label = { late_minutes: 'late', early_leave_minutes: 'early', short_minutes: 'short', allowed_minutes: 'allowed', deducted_minutes: 'deducted' } as const;
  return (
    <section aria-labelledby={headingId} className="flex flex-col gap-2 rounded-input border border-border p-3 text-sm">
      <h3 id={headingId} className="font-semibold">
        {t('short.figures.title')}
      </h3>
      {rows ? (
        <div className="overflow-x-auto">
          <table className="w-full border-collapse text-start">
            <thead>
              <tr className="border-b border-border text-xs text-muted-foreground">
                <th scope="col" className="py-1 pe-3 text-start font-medium">
                  {t('short.figures.item')}
                </th>
                <th scope="col" className="py-1 pe-3 text-start font-medium">
                  {t('short.figures.before')}
                </th>
                <th scope="col" className="py-1 text-start font-medium">
                  {t('short.figures.after')}
                </th>
              </tr>
            </thead>
            <tbody>
              {rows.map(({ figure, before, after }) => (
                <tr key={figure} className="border-b border-border last:border-b-0">
                  <th scope="row" className="py-1 pe-3 text-start font-normal">
                    {t(`short.figures.${label[figure]}`)}
                  </th>
                  <td className="py-1 pe-3">{duration(before)}</td>
                  <td className="py-1 font-semibold">{duration(after)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      ) : (
        <p>{t('short.figures.notOver')}</p>
      )}
      {staysAbsent(effect) ? <InlineMessage tone="warning">{t('short.figures.absent')}</InlineMessage> : null}
      {becomesExcused(effect) ? <InlineMessage tone="info">{t('short.figures.excused')}</InlineMessage> : null}
      <dl className="grid grid-cols-1 gap-x-6 gap-y-2 sm:grid-cols-2">
        <div>
          <dt className="text-xs text-muted-foreground">{t('short.figures.monthExcuse', { month: monthLabel(month) })}</dt>
          <dd>{duration(effect.month_excuse_minutes)}</dd>
        </div>
        <div>
          <dt className="text-xs text-muted-foreground">{t('short.figures.monthLate', { month: monthLabel(month) })}</dt>
          <dd>{duration(effect.month_late_minutes)}</dd>
        </div>
      </dl>
      <p className="text-xs text-muted-foreground">
        {t('short.figures.minutesNote')} {t('short.figures.asOf', { date: dates.instant(effect.as_of) })}
      </p>
    </section>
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
          {dates.civil(absence.work_date)} · <ShortAbsenceTime absence={absence} />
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
            <p>{t(isWholeDay(absence) ? 'short.withdraw.effectWhole' : 'short.withdraw.effect')}</p>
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
