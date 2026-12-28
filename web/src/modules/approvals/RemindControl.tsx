import { instantToCivilDate } from '@datropix/date-utils';
import { intlLocaleTag } from '@datropix/i18n';
import { BellRingIcon } from 'lucide-react';
import { useRef, useState } from 'react';
import { currentLocale } from '@/app/i18n';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { approvalsApi } from './approvalsApi';
import { shortRef } from './approvalsForms';
import { useApprovalsTranslation } from './useApprovalsTranslation';

export interface ReminderState {
  can_remind?: boolean;
  last_reminded_at?: string | null;
}

type Refusal = 'alreadySent' | 'notWaiting' | 'nobody' | 'gone';
type Answer = { kind: 'sent'; count: number } | { kind: Refusal } | { kind: 'failed'; failure: ApiFailure };

/** What the server's refusal means; null = any other failure. */
function refusal(failure: ApiFailure): Refusal | null {
  const codes = failure.details.map((detail) => detail.code);
  if (codes.includes('ALREADY_SENT_TODAY')) return 'alreadySent';
  if (codes.includes('NOT_WAITING')) return 'notWaiting';
  if (codes.includes('NOBODY_TO_REMIND')) return 'nobody';
  return failure.code === 'NOT_FOUND' ? 'gone' : null;
}

/** "Reminded today 10:05" / "Last reminder 3 December": by whoever, the automatic one included. */
function LastReminder({ at }: { at: string }) {
  const { t, i18n } = useApprovalsTranslation();
  const dates = useDateFormatters();
  const today = useTodayCivilDate();
  const day = instantToCivilDate(at);
  const time = new Intl.DateTimeFormat(intlLocaleTag(currentLocale(i18n)), { hour: 'numeric', minute: '2-digit', timeZone: 'Asia/Riyadh' });
  return (
    <p className="text-xs text-muted-foreground">
      {day === today ? t('remind.today', { time: time.format(new Date(at)) }) : t('remind.last', { date: dates.civil(day) })}
    </p>
  );
}

/**
 * «Remind»: tells whoever the request waits for, at most once a day (T-0206). The server says whether it can be
 * pressed (`can_remind`). Refused because one went out today: the request is read again for the time of it.
 */
export function RemindControl({
  id,
  who,
  reminder,
  lastShown = false,
  onChange,
  onStale,
}: {
  id: string;
  /** Whom it waits for, for the button's name. */
  who: string;
  reminder: ReminderState;
  /** The last reminder stands above already, with who sent it. */
  lastShown?: boolean;
  onChange: (next: ReminderState) => void;
  /** Shows the present state after a refusal that means the request moved on. */
  onStale: () => void;
}) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const [busy, setBusy] = useState(false);
  const [answer, setAnswer] = useState<Answer | null>(null);
  const answerRef = useRef<HTMLDivElement>(null);
  const last = reminder.last_reminded_at ?? null;

  async function send() {
    setBusy(true);
    setAnswer(null);
    const outcome = await callApi(() => approvalsApi.remind(client, id));
    if (outcome.ok) {
      onChange({ can_remind: false, last_reminded_at: outcome.data.sent_at });
      setAnswer({ kind: 'sent', count: outcome.data.recipient_count });
    } else {
      const kind = refusal(outcome.failure);
      if (kind === 'alreadySent') {
        const now = await callApi(() => approvalsApi.getRequest(client, id));
        onChange({ can_remind: false, last_reminded_at: now.ok ? now.data.last_reminded_at : last });
      } else if (kind) {
        onChange({ can_remind: false, last_reminded_at: last });
      }
      setAnswer(kind ? { kind } : { kind: 'failed', failure: outcome.failure });
    }
    setBusy(false);
    // The pressed button is gone or was disabled: the answer takes the focus, not the top of the page.
    requestAnimationFrame(() => answerRef.current?.focus());
  }

  return (
    <div className="flex flex-col items-start gap-1.5 empty:hidden">
      {reminder.can_remind ? (
        <Button
          type="button"
          size="sm"
          variant="outline"
          className="max-sm:h-11"
          disabled={busy}
          aria-label={busy ? undefined : t('remind.row', { who, number: shortRef(id) })}
          onClick={() => void send()}
        >
          <BellRingIcon aria-hidden="true" />
          {busy ? t('remind.sending') : t('remind.action')}
        </Button>
      ) : null}
      <div
        ref={answerRef}
        role="status"
        tabIndex={-1}
        className="rounded-input text-sm outline-none focus-visible:ring-2 focus-visible:ring-ring"
      >
        {answer === null ? null : answer.kind === 'sent' ? (
          <p className="text-success-fg">{t('remind.sent', { count: answer.count })}</p>
        ) : answer.kind === 'failed' ? (
          <SaveFailureMessage failure={answer.failure} />
        ) : (
          <p>{t(`remind.${answer.kind}`)}</p>
        )}
      </div>
      {answer?.kind === 'notWaiting' || answer?.kind === 'gone' ? (
        <Button type="button" size="sm" variant="outline" className="max-sm:h-11" onClick={onStale}>
          {t('remind.refresh')}
        </Button>
      ) : null}
      {last && !lastShown ? <LastReminder at={last} /> : null}
    </div>
  );
}
