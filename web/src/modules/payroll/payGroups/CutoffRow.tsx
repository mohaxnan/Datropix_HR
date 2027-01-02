import { useState } from 'react';
import { ApiFailureState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useMonthLabel } from '@/modules/time/timeUi';
import { usePeriod } from '../landing/parts';
import { FactStrips } from '../paySettings/SettingsHead';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { type PayWindow, cutoffRefusal, oddLength } from './cutoffModel';
import { ChoiceRow } from './GroupSettingsCards';
import { type GroupSettings, PAY_DAYS } from './groupSettingsModel';
import { payGroupsApi } from './payGroupsApi';
import { SaveLine } from './SaveLine';
import type { Editing } from './useSavedPart';
import { WindowDialog } from './WindowDialog';

/** The last day whose attendance a month counts. What another day does to the next months stands here before it is saved. */
export function CutoffRow({ settings, editing, seen, onSeen, onSettings }: { settings: GroupSettings; editing: Editing<number | null>; /** The day whose preview was read; undefined: of none. */ seen: number | null | undefined; onSeen: (day: number | null) => void; onSettings: (after: GroupSettings) => void }) {
  const { t } = usePayrollTranslation();
  const say = (day: number | null) => (day === null ? t('paySettings.cutoff.none') : t('paySettings.payDay.monthly', { n: day }));
  const saved = settings.cutoff_day ?? null;
  const next = settings.next_window ? <NextWindow settings={settings} window={settings.next_window} onSettings={onSettings} /> : null;
  if (!settings.may_change) {
    return (
      <>
        <FactStrips facts={[{ label: t('paySettings.cutoff.name'), value: say(saved) }]} />
        {next}
      </>
    );
  }
  const refusal = editing.note?.kind === 'refused' ? cutoffRefusal(editing.note.failure) : null;
  const wrong = refusal ? t(`paySettings.cutoff.err.${refusal}`) : undefined;
  return (
    <>
      <ChoiceRow label={t('paySettings.cutoff.name')} value={editing.value === null ? '' : String(editing.value)} disabled={editing.saving} wrong={wrong} onChange={(value) => editing.change(value ? Number(value) : null)}>
        <option value="">{say(null)}</option>
        {PAY_DAYS.map((day) => (
          <option key={day} value={day}>
            {say(day)}
          </option>
        ))}
      </ChoiceRow>
      <p className="text-sm text-muted-foreground">{t('paySettings.cutoff.about')}</p>
      {editing.dirty && !editing.conflict ? <CutoffPreview groupId={settings.pay_group_id} day={editing.value} onSeen={onSeen} /> : next}
      <SaveLine editing={editing} of="setting" refused={wrong} waiting={seen !== editing.value} onSave={() => void editing.save()} now={<p>{say(editing.saved)}</p>} />
    </>
  );
}

/** The next three months with this day, as the server counts them. */
function CutoffPreview({ groupId, day, onSeen }: { groupId: string; day: number | null; onSeen: (day: number | null) => void }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const { state, reload } = useApiLoad(async () => {
    const answer = await payGroupsApi.cutoffPreview(client, groupId, day);
    if (answer.data) onSeen(day);
    return answer;
  }, [client, groupId, day]);
  if (state.status === 'failed') return <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={3} />;
  const items = state.status === 'ready' ? state.data.items : [];
  const odd = items[0] ? oddLength(items[0]) : null;
  return (
    <div role="status" aria-busy={state.status === 'loading' || undefined} className="rounded-card border border-border px-3.5 py-3 text-sm">
      {items[0] ? (
        <>
          <p className="font-semibold">{t('paySettings.cutoff.preview')}</p>
          <ul className="mt-1.5 flex flex-col gap-1">
            {items.map((one) => (
              <li key={one.month}>
                <WindowText window={one} />
              </li>
            ))}
          </ul>
          <p className="mt-2 text-muted-foreground">{t('paySettings.cutoff.salary')}</p>
          {odd ? (
            <InlineMessage tone="warning" className="mt-2">
              {t(`paySettings.cutoff.first.${odd}`, { count: items[0].days })}
            </InlineMessage>
          ) : null}
        </>
      ) : (
        <p className="text-muted-foreground">{t('paySettings.cutoff.counting')}</p>
      )}
    </div>
  );
}

/** "December 2026: from … to … (25 days)". */
export function WindowText({ window }: { window: PayWindow }) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const period = usePeriod();
  return (
    <>
      <span className="font-semibold">{monthLabel(window.month)}</span>: {period.full(window)} <span className="text-muted-foreground">({t('paySettings.cutoff.days', { count: window.days })})</span>
    </>
  );
}

/** The days of the open run, else of the next month, and the way to another last day for this month alone. */
function NextWindow({ settings, window, onSettings }: { settings: GroupSettings; window: PayWindow; onSettings: (after: GroupSettings) => void }) {
  const { t } = usePayrollTranslation();
  const [open, setOpen] = useState(false);
  return (
    <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2 text-sm">
      <p className="min-w-0">
        <span className="block text-muted-foreground">{t('paySettings.window.next')}</span>
        <WindowText window={window} />
        {window.set_by_hand ? <span className="block text-muted-foreground">{t('paySettings.window.byHand')}</span> : null}
      </p>
      {settings.may_change ? (
        <Button type="button" variant="outline" className="max-md:h-11" aria-haspopup="dialog" onClick={() => setOpen(true)}>
          {t('paySettings.window.change')}
        </Button>
      ) : null}
      {open ? (
        <WindowDialog
          settings={settings}
          onSettings={onSettings}
          onClose={() => setOpen(false)}
          onSaved={(after) => {
            setOpen(false);
            onSettings(after);
          }}
        />
      ) : null}
    </div>
  );
}
