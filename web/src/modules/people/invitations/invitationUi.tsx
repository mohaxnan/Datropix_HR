import { CheckCheckIcon, ClockIcon, type LucideIcon, MailXIcon, TimerOffIcon } from 'lucide-react';
import { type Ref, useCallback } from 'react';
import { Button } from '@/components/ui/button';
import { InlineMessage, focusRingClasses } from '@/components/ui/field';
import { SaveFailureMessage } from '@/components/states';
import { useDateFormatters } from '@/lib/date';
import { cn } from '@/lib/utils';
import { Badge, useBilingual } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import type { BulkOutcome } from './invitationsApi';
import { type InvitationRow, type InvitationState, reasonKey } from './invitationsModel';

const LOOK: Record<InvitationState, { tone: 'success' | 'info' | 'warning' | 'muted'; icon: LucideIcon }> = {
  ACCEPTED: { tone: 'success', icon: CheckCheckIcon },
  WAITING: { tone: 'info', icon: ClockIcon },
  EXPIRED: { tone: 'warning', icon: TimerOffIcon },
  NEVER_INVITED: { tone: 'muted', icon: MailXIcon },
};

export function StateBadge({ state }: { state: InvitationState }) {
  const { t } = usePeopleTranslation();
  return (
    <Badge tone={LOOK[state].tone} icon={LOOK[state].icon}>
      {t(`invitations.state.${state}`)}
    </Badge>
  );
}

/** The name in the language of the app, else in the other one; a draft may have none yet. */
export function useRowName() {
  const { t } = usePeopleTranslation();
  const { locale } = useBilingual();
  return useCallback(
    (row: InvitationRow) => (locale === 'ar' ? row.name_ar || row.name_en : row.name_en || row.name_ar) || t('draft.list.noName'),
    [locale, t],
  );
}

/** What stands behind the state: until when, since when, or why nothing was sent. */
export function Details({ row }: { row: InvitationRow }) {
  const { t } = usePeopleTranslation();
  const dates = useDateFormatters();
  const lines: string[] = [];
  const { invite } = row;
  if (row.state === 'WAITING' && invite) lines.push(t('invitations.detail.until', { time: dates.instant(invite.expires_at) }));
  if (row.state === 'EXPIRED' && invite) lines.push(t('invitations.detail.expired', { time: dates.instant(invite.expires_at) }));
  if ((row.state === 'WAITING' || row.state === 'EXPIRED') && invite) lines.push(t('invitations.detail.sent', { time: dates.instant(invite.sent_at) }));
  if (row.state === 'NEVER_INVITED' && invite?.standing === 'REVOKED') lines.push(t('invitations.detail.cancelled'));
  if (row.state === 'NEVER_INVITED' && row.subject === 'EMPLOYEE' && !row.work_email) lines.push(t(row.has_personal_email ? 'invitations.detail.personalOnly' : 'invitations.detail.noEmail'));
  // He accepted, but his user is not tied to his file.
  if (row.state === 'ACCEPTED' && row.subject === 'EMPLOYEE' && !row.linked) lines.push(t('invitations.detail.notLinked'));
  if (row.subject === 'DRAFT') lines.push(t('invitations.detail.draft'));
  return lines.map((line) => (
    <span key={line} className="block">
      {line}
    </span>
  ));
}

/** The sign-in service does not answer (503): nothing was sent. */
export function ServiceDown() {
  const { t } = usePeopleTranslation();
  return (
    <InlineMessage tone="danger" role="alert">
      {t('invitations.serviceDown')}
    </InlineMessage>
  );
}

export type Done = { kind: 'send' | 'resend' | 'cancel'; outcome: BulkOutcome; names: ReadonlyMap<string, string> };

/** What came of an action: how many, and by name everybody it was not done for, with the reason. */
export function OutcomeMessage({ done, onDismiss, ref }: { done: Done; onDismiss: () => void; ref: Ref<HTMLDivElement> }) {
  const { t } = usePeopleTranslation();
  const { results, failure, unanswered } = done.outcome;
  const worked = results.filter((result) => result.outcome === 'DONE').length;
  const left = results.filter((result) => result.outcome !== 'DONE');
  const whole = left.length === 0 && !failure;
  return (
    <div ref={ref} tabIndex={-1} className={cn('mb-4 rounded-input', focusRingClasses)}>
      <InlineMessage tone={whole ? 'success' : 'warning'} role="status" className="flex flex-col items-start gap-2">
        {/* Without any answer nobody knows how many it was done for, so no number is said. */}
        {results.length > 0 ? <p className="font-medium">{t(`invitations.${done.kind === 'send' ? 'sent' : done.kind}.done`, { count: worked })}</p> : null}
        {left.length > 0 ? (
          <ul className="flex max-h-60 list-disc flex-col gap-1 overflow-y-auto ps-5">
            {left.map((result) => (
              <li key={result.id}>
                {t('invitations.leftOut', { name: `\u2068${done.names.get(result.id) ?? ''}\u2069`, reason: t(`invitations.reason.${reasonKey(result.code)}`) })}
              </li>
            ))}
          </ul>
        ) : null}
        {failure ? (
          <>
            <p>{t('invitations.unanswered', { count: unanswered })}</p>
            <SaveFailureMessage failure={failure} />
          </>
        ) : null}
        <Button type="button" variant="outline" size="sm" onClick={onDismiss}>
          {t('invitations.dismiss')}
        </Button>
      </InlineMessage>
    </div>
  );
}
