import { LockIcon } from 'lucide-react';
import { useId, useRef, useState } from 'react';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { callApi, useApiLoad } from '@/lib/apiResult';
import { useMeTranslation } from '../useMeTranslation';
import { punchApi } from './punchApi';
import { type MyPunchReminders, type PunchReminderMutes, hidesCard, reminderLines } from './punchModel';

/**
 * The punch reminders the company sends him (T-0265), on the punch card. He may switch off «before the start» and
 * «before the end» for himself; the other two follow the company, so they are shown locked with the reason instead of a
 * switch he would look for. A switch saves at once. Nothing shows when the company sends none.
 */
export function PunchReminders() {
  const { t } = useMeTranslation();
  const client = useApiClient();
  const { state, reload, setData } = useApiLoad(() => punchApi.reminders(client), [client]);
  const id = useId();
  /** What a running save will store; the switches show it until the answer comes. */
  const [saving, setSaving] = useState<PunchReminderMutes | null>(null);
  const inFlight = useRef(false);
  const [outcome, setOutcome] = useState<'on' | 'off' | 'saveError' | null>(null);

  if (state.status === 'loading') return null;
  if (state.status === 'failed') {
    if (hidesCard(state.failure)) return null;
    return (
      <div className="flex flex-wrap items-center gap-3 border-t border-border pt-3">
        <p role="alert" className="text-sm text-danger-fg">
          {t('punch.reminders.loadError')}
        </p>
        <Button type="button" size="sm" variant="outline" onClick={reload}>
          {t('punch.retry')}
        </Button>
      </div>
    );
  }

  const data: MyPunchReminders = state.data;
  const lines = reminderLines({ ...data, muted: saving ?? data.muted });
  if (lines.length === 0) return null;

  async function change(key: keyof PunchReminderMutes, on: boolean) {
    // aria-disabled (not disabled) while saving keeps the focus on the switch.
    if (inFlight.current) return;
    inFlight.current = true;
    const muted = { ...data.muted, [key]: !on };
    setSaving(muted);
    setOutcome(null);
    const answer = await callApi(() => punchApi.setMutes(client, muted));
    inFlight.current = false;
    setSaving(null);
    if (answer.ok) setData(answer.data);
    setOutcome(answer.ok ? (on ? 'on' : 'off') : 'saveError');
  }

  return (
    <section aria-labelledby={`${id}-title`} className="flex flex-col gap-2 border-t border-border pt-3">
      <h3 id={`${id}-title`} className="text-sm font-medium">
        {t('punch.reminders.title')}
      </h3>
      <p className="text-xs text-muted-foreground">{t('punch.reminders.hint')}</p>
      <ul className="flex flex-col gap-1">
        {lines.map((line) => {
          const text = t(`punch.reminders.${line.key}`, { minutes: t('punch.reminders.minutes', { count: line.minutes }) });
          return (
            <li key={line.key}>
              {line.mutable ? (
                <label className="flex min-h-(--control-height) items-center gap-3 text-sm">
                  <input
                    type="checkbox"
                    role="switch"
                    checked={line.on}
                    aria-disabled={saving !== null || undefined}
                    onChange={(event) => void change(line.key, event.target.checked)}
                    className="size-5 shrink-0 accent-primary"
                  />
                  {text}
                </label>
              ) : (
                <div className="flex min-h-(--control-height) items-center gap-3 text-sm">
                  <LockIcon aria-hidden="true" className="size-5 shrink-0 text-muted-foreground" />
                  <div className="flex flex-col">
                    <span>{text}</span>
                    <span className="text-xs text-muted-foreground">{t('punch.reminders.locked')}</span>
                  </div>
                </div>
              )}
            </li>
          );
        })}
      </ul>
      <div role="status">{outcome === 'on' || outcome === 'off' ? <p className="text-sm text-success-fg">{t(`punch.reminders.${outcome}`)}</p> : null}</div>
      {outcome === 'saveError' ? (
        <InlineMessage tone="danger" role="alert">
          {t('punch.reminders.saveError')}
        </InlineMessage>
      ) : null}
    </section>
  );
}
