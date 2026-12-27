import {
  CircleAlertIcon,
  CircleCheckIcon,
  CircleHelpIcon,
  CircleMinusIcon,
  CircleSlashIcon,
  ClockIcon,
  type LucideIcon,
  SendIcon,
  UserXIcon,
} from 'lucide-react';
import { useState } from 'react';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type LoadState, callApi } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { Badge, FormDialog, usePick } from '@/modules/approvals/approvalsUi';
import type { EmailLogEntry, EmailRecipientEmployee, EmailStatus, EmailSuppression, EmailSuppressionList } from './emailApi';
import { emailApi } from './emailApi';
import {
  type LogRefusal,
  type SendingKey,
  type SuppressedMember,
  explainDelivery,
  isMarked,
  mayResend,
  resendMustWait,
  resendRefusal,
  suppressedMembers,
  suppressionRefusal,
} from './emailLogModel';
import { useNotificationsTranslation } from './useNotificationsTranslation';

type Tone = 'success' | 'warning' | 'danger' | 'muted' | 'info';

const STATUS_LOOK: Record<EmailStatus, { tone: Tone; icon: LucideIcon }> = {
  QUEUED: { tone: 'info', icon: ClockIcon },
  SENDING: { tone: 'info', icon: SendIcon },
  SENT: { tone: 'success', icon: CircleCheckIcon },
  FAILED: { tone: 'danger', icon: CircleAlertIcon },
  OUTCOME_UNKNOWN: { tone: 'warning', icon: CircleHelpIcon },
  SKIPPED: { tone: 'muted', icon: CircleMinusIcon },
  SUPPRESSED: { tone: 'muted', icon: CircleSlashIcon },
};

/** Text + icon shape, never colour alone. */
export function EmailStatusBadge({ status }: { status: EmailStatus }) {
  const { t } = useNotificationsTranslation();
  const look = STATUS_LOOK[status] ?? STATUS_LOOK.FAILED;
  return (
    <Badge tone={look.tone} icon={look.icon}>
      {t(`email.log.status_${status}`)}
    </Badge>
  );
}

function usePersonName() {
  const { t } = useNotificationsTranslation();
  const pick = usePick();
  return (employee: EmailRecipientEmployee | null) => (employee ? pick(employee.full_name_ar, employee.full_name_en) : t('email.log.no_employee'));
}

/** One mail: who, what, its state in plain words, and the actions the server allows. */
export function LogRow({
  entry,
  suppressions,
  sendingKey,
  onResend,
  onMark,
}: {
  entry: EmailLogEntry;
  suppressions: readonly EmailSuppression[];
  sendingKey: SendingKey | null;
  onResend: () => void;
  onMark: () => void;
}) {
  const { t } = useNotificationsTranslation();
  const dates = useDateFormatters();
  const nameOf = usePersonName();
  const name = nameOf(entry.recipient.employee);
  const titleId = `email-log-${entry.id}`;
  return (
    <li aria-labelledby={titleId} className="flex flex-col gap-2 rounded-card border border-border bg-card p-4 text-sm">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
        <h3 id={titleId} className="font-semibold">
          {name}
          {entry.recipient.employee ? (
            <span className="ms-2 text-xs font-normal text-muted-foreground">
              <bdi dir="ltr">{entry.recipient.employee.employee_code}</bdi>
            </span>
          ) : null}
        </h3>
        <EmailStatusBadge status={entry.status} />
        <span className="text-xs text-muted-foreground">{t(`email.log.purpose_${entry.purpose}`)}</span>
        <time dateTime={entry.created_at} className="ms-auto text-xs text-muted-foreground">
          {dates.instant(entry.created_at)}
        </time>
      </div>
      {entry.kind_counts.length > 0 ? (
        <p>
          <span className="text-muted-foreground">{t('email.log.content')}: </span>
          {entry.kind_counts
            .map(({ kind, count }) => t('email.log.content_item', { kind: t(`email.kind.${kind}`, { defaultValue: t('email.log.unknown_kind') }), n: count }))
            .join(' · ')}
        </p>
      ) : null}
      <div className="flex flex-col gap-0.5">
        {explainDelivery(entry).map((line) => (
          <p key={line.key} className={entry.status === 'OUTCOME_UNKNOWN' && line.key === 'log.explain.unknown_help' ? 'text-warning-fg' : undefined}>
            {t(`email.${line.key}`, line.at ? { time: dates.instant(line.at) } : {})}
          </p>
        ))}
      </div>
      <p className="flex flex-wrap gap-x-3 text-xs text-muted-foreground">
        {entry.attempts > 0 ? <span>{t('email.log.attempts', { count: entry.attempts })}</span> : null}
        {entry.smtp_code !== null ? <span>{t('email.log.smtp_code', { code: entry.smtp_code })}</span> : null}
        {entry.resent_from ? <span>{t('email.log.resent_from')}</span> : null}
      </p>
      <div className="flex flex-wrap gap-2">
        {mayResend(entry) && resendMustWait(sendingKey) ? (
          <p className="text-sm text-muted-foreground">{t('email.log.resend_wait')}</p>
        ) : mayResend(entry) ? (
          <Button type="button" size="sm" variant="outline" onClick={onResend}>
            <SendIcon aria-hidden="true" />
            {t('email.log.resend')}
            <span className="sr-only"> — {name}</span>
          </Button>
        ) : null}
        {!isMarked(suppressions, entry.recipient.membership_id) ? (
          <Button type="button" size="sm" variant="ghost" onClick={onMark}>
            <UserXIcon aria-hidden="true" />
            {t('email.suppress.mark')}
            <span className="sr-only"> — {name}</span>
          </Button>
        ) : null}
      </div>
    </li>
  );
}

/** The members who get no e-mail, one row per member with every reason, and "resume e-mail". */
export function SuppressedList({
  state,
  onRetry,
  onClear,
}: {
  state: LoadState<EmailSuppressionList>;
  onRetry: () => void;
  onClear: (member: SuppressedMember) => void;
}) {
  const { t } = useNotificationsTranslation();
  const dates = useDateFormatters();
  const nameOf = usePersonName();
  return (
    <section aria-labelledby="email-suppressed" className="flex flex-col gap-3">
      <h2 id="email-suppressed" className="text-base font-semibold">
        {t('email.suppress.title')}
      </h2>
      <p className="text-sm text-muted-foreground">{t('email.suppress.desc')}</p>
      {state.status === 'loading' ? <LoadingState lines={3} /> : null}
      {state.status === 'failed' ? <ApiFailureState failure={state.failure} onRetry={onRetry} headingLevel={3} /> : null}
      {state.status === 'ready' && state.data.items.length === 0 ? <p className="text-sm">{t('email.suppress.empty')}</p> : null}
      {state.status === 'ready' && state.data.items.length > 0 ? (
        <ul className="flex flex-col gap-2">
          {suppressedMembers(state.data.items).map((member) => {
            const name = nameOf(member.employee);
            return (
              <li key={member.membershipId} className="flex flex-col gap-1 rounded-card border border-border bg-card p-4 text-sm">
                <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
                  <h3 className="font-semibold">{name}</h3>
                  <time dateTime={member.since} className="ms-auto text-xs text-muted-foreground">
                    {t('email.suppress.since', { time: dates.instant(member.since) })}
                  </time>
                </div>
                {member.reasons.map((reason) => (
                  <p key={reason}>
                    <span className="font-medium">{t(`email.suppress.reason_${reason}`)}</span> — {t(`email.suppress.reason_${reason}_help`)}
                  </p>
                ))}
                <div>
                  <Button type="button" size="sm" variant="outline" onClick={() => onClear(member)}>
                    {t('email.suppress.clear')}
                    <span className="sr-only"> — {name}</span>
                  </Button>
                </div>
              </li>
            );
          })}
        </ul>
      ) : null}
    </section>
  );
}

/** A refusal with its own sentence, else the standard failure message. */
function useRefusal(classify: (failure: ApiFailure) => LogRefusal | null) {
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const refusal = failure ? classify(failure) : null;
  return { failure: refusal ? null : failure, refusal, setFailure };
}

function RefusalNote({ refusal }: { refusal: LogRefusal | null }) {
  const { t } = useNotificationsTranslation();
  if (!refusal) return null;
  return (
    <InlineMessage tone="danger" role="alert">
      <p>{t(`email.error.${refusal}`)}</p>
    </InlineMessage>
  );
}

/**
 * "Send again": a new mail with the same content. For OUTCOME_UNKNOWN the first one may have arrived, so the person
 * may get it twice: said in the dialog. 409 ALREADY_RESENT / NOT_RESENDABLE and 404 say why and re-read the log on close.
 */
export function ResendDialog({ entry, onClose, onDone, onStale }: { entry: EmailLogEntry; onClose: () => void; onDone: () => void; onStale: () => void }) {
  const { t } = useNotificationsTranslation();
  const client = useApiClient();
  const nameOf = usePersonName();
  const [saving, setSaving] = useState(false);
  const { failure, refusal, setFailure } = useRefusal(resendRefusal);
  async function submit() {
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() => emailApi.resend(client, entry.id));
    setSaving(false);
    if (outcome.ok) onDone();
    else setFailure(outcome.failure);
    return false;
  }
  const unknown = entry.status === 'OUTCOME_UNKNOWN';
  return (
    <FormDialog
      title={t('email.log.resend_title')}
      description={
        unknown
          ? `${t('email.log.resend_body', { name: nameOf(entry.recipient.employee) })} ${t('email.log.resend_body_unknown')}`
          : t('email.log.resend_body', { name: nameOf(entry.recipient.employee) })
      }
      saving={saving}
      failure={failure}
      hasErrors={false}
      onClose={refusal ? onStale : onClose}
      onSubmit={submit}
      submitLabel={t('email.log.resend_confirm')}
      hideSubmit={refusal !== null}
    >
      {unknown ? (
        <InlineMessage tone="warning">
          <p>{t('email.log.resend_body_unknown')}</p>
        </InlineMessage>
      ) : null}
      <p className="text-sm text-muted-foreground">{t('email.log.resend_once')}</p>
      <RefusalNote refusal={refusal} />
    </FormDialog>
  );
}

/** HR_MARKED: no e-mail at all to this member, whatever his address, until HR clears it. */
export function MarkDialog({
  entry,
  onClose,
  onDone,
}: {
  entry: EmailLogEntry;
  onClose: () => void;
  onDone: (membershipId: string, his: EmailSuppression[]) => void;
}) {
  const { t } = useNotificationsTranslation();
  const client = useApiClient();
  const nameOf = usePersonName();
  const [saving, setSaving] = useState(false);
  const { failure, refusal, setFailure } = useRefusal((one) => suppressionRefusal(one, 'mark'));
  async function submit() {
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() => emailApi.suppress(client, entry.recipient.membership_id));
    setSaving(false);
    if (outcome.ok) onDone(entry.recipient.membership_id, outcome.data.items);
    else setFailure(outcome.failure);
    return false;
  }
  return (
    <FormDialog
      title={t('email.suppress.mark_title', { name: nameOf(entry.recipient.employee) })}
      description={t('email.suppress.mark_confirm')}
      saving={saving}
      failure={failure}
      hasErrors={false}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('email.suppress.mark_submit')}
      submitVariant="destructive"
      hideSubmit={refusal !== null}
    >
      <RefusalNote refusal={refusal} />
    </FormDialog>
  );
}

/** Clears every open reason of the member. A permanent refusal held for his current address only. */
export function ClearDialog({
  member,
  onClose,
  onDone,
  onStale,
}: {
  member: SuppressedMember;
  onClose: () => void;
  onDone: (membershipId: string) => void;
  onStale: () => void;
}) {
  const { t } = useNotificationsTranslation();
  const client = useApiClient();
  const nameOf = usePersonName();
  const [saving, setSaving] = useState(false);
  const { failure, refusal, setFailure } = useRefusal((one) => suppressionRefusal(one, 'clear'));
  async function submit() {
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() => emailApi.clearSuppression(client, member.membershipId));
    setSaving(false);
    if (outcome.ok) onDone(member.membershipId);
    else setFailure(outcome.failure);
    return false;
  }
  return (
    <FormDialog
      title={t('email.suppress.clear_title', { name: nameOf(member.employee) })}
      description={t('email.suppress.clear_confirm')}
      saving={saving}
      failure={failure}
      hasErrors={false}
      onClose={refusal ? onStale : onClose}
      onSubmit={submit}
      submitLabel={t('email.suppress.clear_submit')}
      hideSubmit={refusal !== null}
    >
      {member.reasons.includes('PERMANENT_REFUSAL') ? (
        <InlineMessage tone="warning">
          <p>{t('email.suppress.clear_refused_warning')}</p>
        </InlineMessage>
      ) : null}
      {member.reasons.length > 1 ? <p className="text-sm">{t('email.suppress.clear_all_reasons')}</p> : null}
      <RefusalNote refusal={refusal} />
    </FormDialog>
  );
}
