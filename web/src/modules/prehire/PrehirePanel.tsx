import { CircleCheckIcon, CircleMinusIcon, ClipboardCheckIcon, ClockIcon, type LucideIcon, MailIcon, PencilLineIcon, SendIcon, UserCheckIcon, CircleXIcon } from 'lucide-react';
import { useEffect, useState } from 'react';
import { Link } from '@/app/router';
import { LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { Badge, Ltr, useBilingual } from '@/modules/people/peopleUi';
import { usePeopleTranslation } from '@/modules/people/usePeopleTranslation';
import { CancelDialog, InviteDialog, ResendDialog } from './InviteDialogs';
import { PREHIRE_PATHS } from './paths';
import { type PrehireStatusResponse, prehireApi } from './prehireApi';
import { type Progress, actionsOf, progressOf } from './prehireModel';

const LOOK: Readonly<Record<Progress, { tone: 'success' | 'warning' | 'danger' | 'muted' | 'info'; icon: LucideIcon }>> = {
  NOT_SENT: { tone: 'muted', icon: CircleMinusIcon },
  WAITING: { tone: 'info', icon: MailIcon },
  LINK_ENDED: { tone: 'warning', icon: ClockIcon },
  FILLING: { tone: 'info', icon: PencilLineIcon },
  SUBMITTED: { tone: 'success', icon: CircleCheckIcon },
  HIRED: { tone: 'success', icon: UserCheckIcon },
  CLOSED: { tone: 'muted', icon: CircleXIcon },
};

export function ProgressBadge({ progress }: { progress: Progress }) {
  const { t } = usePeopleTranslation();
  const look = LOOK[progress];
  return (
    <Badge tone={look.tone} icon={look.icon}>
      {t(`prehire.state.${progress}`)}
    </Badge>
  );
}

type Open = 'invite' | 'resend' | 'cancel' | null;

/**
 * On a saved draft (T-0264 S1): send it to the new hire to fill the chosen parts himself, and where that stands.
 * Read with `getPrehireStatus` (`people.employee.write` over the whole company): a writer of only some employees
 * gets 403, and the panel says who can send it instead of failing the draft page. Once he sent his file the panel
 * leads to HR's review (S2); `onProgress` tells the draft page where it stands (a joined draft is not finished there).
 */
export function PrehirePanel({ draftId, onProgress }: { draftId: string; onProgress?: (progress: Progress | null) => void }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const { state, reload, setData } = useApiLoad(() => prehireApi.status(client, draftId), [client, draftId]);
  const [open, setOpen] = useState<Open>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const progress = state.status === 'ready' ? progressOf(state.data) : null;
  useEffect(() => onProgress?.(progress), [onProgress, progress]);

  function done(next: PrehireStatusResponse, message: string) {
    setOpen(null);
    setData(next);
    setNotice(message);
  }

  return (
    <section aria-labelledby={`prehire-${draftId}`} className="flex flex-col gap-3 rounded-card border border-border bg-card p-4">
      <h2 id={`prehire-${draftId}`} className="text-base font-semibold">
        {t('prehire.panel.title')}
      </h2>
      <div role="status" aria-live="polite">
        {notice ? <InlineMessage tone="success">{notice}</InlineMessage> : null}
      </div>
      {state.status === 'loading' ? (
        <LoadingState lines={2} />
      ) : state.status === 'failed' ? (
        state.failure.kind === 'denied' ? (
          <p className="text-sm text-muted-foreground">{t('prehire.panel.denied')}</p>
        ) : (
          <InlineMessage tone="warning" role="alert" className="flex flex-wrap items-center gap-3">
            <span className="flex-1">{t('prehire.panel.failed')}</span>
            <Button type="button" size="sm" variant="outline" onClick={reload}>
              {t('prehire.panel.retry')}
            </Button>
          </InlineMessage>
        )
      ) : (
        <PanelBody draftId={draftId} status={state.data} formatInstant={dates.instant} onOpen={setOpen} />
      )}

      {state.status === 'ready' && open === 'invite' ? (
        <InviteDialog
          draftId={draftId}
          status={state.data}
          onClose={() => setOpen(null)}
          onSent={(next) => done(next, t('prehire.panel.sent', { email: next.invite?.email ?? '' }))}
        />
      ) : null}
      {state.status === 'ready' && open === 'resend' ? (
        <ResendDialog
          draftId={draftId}
          email={state.data.invite?.email ?? ''}
          onClose={() => setOpen(null)}
          onDone={(next) => done(next, t('prehire.panel.resent'))}
        />
      ) : null}
      {state.status === 'ready' && open === 'cancel' ? (
        <CancelDialog draftId={draftId} joined={state.data.space?.joined ?? false} onClose={() => setOpen(null)} onDone={(next) => done(next, t('prehire.panel.cancelled'))} />
      ) : null}
    </section>
  );
}

function PanelBody({
  draftId,
  status,
  formatInstant,
  onOpen,
}: {
  draftId: string;
  status: PrehireStatusResponse;
  formatInstant: (instant: string) => string;
  onOpen: (open: Open) => void;
}) {
  const { t } = usePeopleTranslation();
  const { locale } = useBilingual();
  const progress = progressOf(status);
  const actions = actionsOf(progress);
  const { space, invite } = status;
  const sections = space ? new Intl.ListFormat(locale, { type: 'conjunction' }).format(space.sections.map((section) => t(`prehire.section.${section}`))) : '';
  return (
    <div className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center gap-2">
        <ProgressBadge progress={progress} />
        <span className="text-sm text-muted-foreground">{t(`prehire.panel.text.${progress}`)}</span>
      </div>
      {space ? (
        <dl className="grid grid-cols-1 gap-x-6 gap-y-1 text-sm sm:grid-cols-2">
          {invite ? (
            <>
              <dt className="text-muted-foreground">{t('prehire.panel.sentTo')}</dt>
              <dd>
                <Ltr>{invite.email}</Ltr>
              </dd>
            </>
          ) : null}
          {invite && (progress === 'WAITING' || progress === 'LINK_ENDED') ? (
            <>
              <dt className="text-muted-foreground">{t(progress === 'WAITING' ? 'prehire.panel.until' : 'prehire.panel.ended')}</dt>
              <dd>{formatInstant(invite.revoked_at ?? invite.expires_at)}</dd>
            </>
          ) : null}
          <dt className="text-muted-foreground">{t('prehire.panel.sections')}</dt>
          <dd>{sections}</dd>
          {space.privacy_accepted_at ? (
            <>
              <dt className="text-muted-foreground">{t('prehire.panel.notice')}</dt>
              <dd>{formatInstant(space.privacy_accepted_at)}</dd>
            </>
          ) : null}
          {space.submitted_at ? (
            <>
              <dt className="text-muted-foreground">{t('prehire.panel.submittedAt')}</dt>
              <dd>{formatInstant(space.submitted_at)}</dd>
            </>
          ) : null}
          {space.returned_at && progress === 'FILLING' ? (
            <>
              <dt className="text-muted-foreground">{t('prehire.panel.returnedAt')}</dt>
              <dd>{formatInstant(space.returned_at)}</dd>
            </>
          ) : null}
        </dl>
      ) : null}
      {progress === 'NOT_SENT' ? <p className="text-sm text-muted-foreground">{t('prehire.panel.how')}</p> : null}
      <div className="flex flex-wrap gap-2">
        {progress === 'SUBMITTED' ? (
          <Button asChild>
            <Link href={PREHIRE_PATHS.review(draftId)}>
              <ClipboardCheckIcon aria-hidden="true" />
              {t('prehire.panel.review')}
            </Link>
          </Button>
        ) : null}
        {actions.invite ? (
          <Button type="button" onClick={() => onOpen('invite')}>
            <SendIcon aria-hidden="true" />
            {t(progress === 'CLOSED' ? 'prehire.panel.inviteAgain' : 'prehire.panel.invite')}
          </Button>
        ) : null}
        {actions.resend ? (
          <Button type="button" variant="outline" onClick={() => onOpen('resend')}>
            {t('prehire.panel.resend')}
          </Button>
        ) : null}
        {actions.change ? (
          <Button type="button" variant="outline" onClick={() => onOpen('invite')}>
            {t('prehire.panel.change')}
          </Button>
        ) : null}
        {actions.cancel ? (
          <Button type="button" variant="outline" onClick={() => onOpen('cancel')}>
            {t('prehire.panel.cancel')}
          </Button>
        ) : null}
      </div>
    </div>
  );
}
