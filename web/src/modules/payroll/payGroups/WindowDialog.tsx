import { useState } from 'react';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { monthRange } from '@/modules/leave/leaveModel';
import { useMonthLabel } from '@/modules/time/timeUi';
import { usePeriod } from '../landing/parts';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { cutoffReleased, windowDays, windowRefusal } from './cutoffModel';
import type { GroupSettings } from './groupSettingsModel';
import { payGroupsApi } from './payGroupsApi';
import { isStale, isUnknown } from './teamModel';

interface Props {
  settings: GroupSettings;
  /** The settings as the server has them now; the dialog stays open. */
  onSettings: (now: GroupSettings) => void;
  onSaved: (after: GroupSettings) => void;
  onClose: () => void;
}

/**
 * Another last day for one month of the group, the one its settings name: of the open run, else the next without a run. The
 * first day follows from the month before, so it is shown and not chosen.
 */
export function WindowDialog({ settings, onSettings, onSaved, onClose }: Props) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const monthLabel = useMonthLabel();
  const period = usePeriod();
  const window = settings.next_window!;
  const month = window.month;
  const range = monthRange(month);
  const [to, setTo] = useState(window.to);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [changed, setChanged] = useState(false);
  const refusal = windowRefusal(failure);
  const inMonth = to >= range.from && to <= range.to;
  const days = inMonth ? windowDays(window.from, to) : 0;

  async function save(next: string | null): Promise<boolean> {
    if (saving) return false;
    if (next !== null && !inMonth) return true;
    if (next !== null && next === window.to) {
      onClose();
      return false;
    }
    setSaving(true);
    setFailure(null);
    setChanged(false);
    const outcome = await callApi(() => payGroupsApi.setWindow(client, settings.pay_group_id, month, { to: next, expected_version: settings.version }));
    if (outcome.ok) {
      onSaved(outcome.data);
      return false;
    }
    if (isStale(outcome.failure) || isUnknown(outcome.failure)) {
      // Somebody else saved, or the answer was lost: what is there now decides.
      const now = await callApi(() => payGroupsApi.settings(client, settings.pay_group_id));
      if (now.ok) {
        const there = now.data.next_window;
        if (there?.month === month && (next === null ? !there.set_by_hand : there.set_by_hand && there.to === next)) {
          onSaved(now.data);
          return false;
        }
        if (now.data.version !== settings.version) {
          setSaving(false);
          setChanged(true);
          onSettings(now.data);
          return false;
        }
      }
    }
    setSaving(false);
    setFailure(outcome.failure);
    return windowRefusal(outcome.failure) === 'OUT_OF_RANGE';
  }

  return (
    <FormDialog
      title={t('paySettings.window.title', { month: monthLabel(month) })}
      description={t('paySettings.window.about')}
      saving={saving}
      failure={refusal ? null : failure}
      hasErrors={false}
      onClose={onClose}
      onSubmit={() => save(to)}
      submitLabel={t('paySettings.window.save')}
    >
      {changed ? (
        <InlineMessage tone="warning" role="alert">
          {t('paySettings.window.changed')}
        </InlineMessage>
      ) : null}
      {refusal && refusal !== 'OUT_OF_RANGE' ? (
        <InlineMessage tone="danger" role="alert">
          {t(`paySettings.window.err.${refusal}`)}
        </InlineMessage>
      ) : null}
      <dl className="text-sm">
        <dt className="text-muted-foreground">{t('paySettings.window.from')}</dt>
        <dd className="font-semibold">{period.date(window.from)}</dd>
      </dl>
      <Field label={t('paySettings.window.to')} required hint={days > 0 ? t('paySettings.window.length', { count: days, from: period.date(window.from) }) : undefined} error={!inMonth || refusal === 'OUT_OF_RANGE' ? t('paySettings.window.err.OUT_OF_RANGE', { month: monthLabel(month) }) : undefined}>
        {(control) => <Input {...control} type="date" min={range.from} max={range.to} value={to} onChange={(event) => { setTo(event.target.value); setFailure(null); }} />}
      </Field>
      <p className="text-sm text-muted-foreground">{t('paySettings.window.effect')}</p>
      {window.set_by_hand ? (
        <Button type="button" variant="outline" className="self-start max-md:h-11" disabled={saving} onClick={() => void save(null)}>
          {settings.cutoff_day ? t('paySettings.window.back', { n: settings.cutoff_day }) : t('paySettings.window.backMonth')}
        </Button>
      ) : null}
    </FormDialog>
  );
}

/** Opened from a run or a month of the group: its settings are read first. They take a change for one month only, the one they name. */
export function MonthWindowDialog({ groupId, month, onSaved, onClose }: { groupId: string; month: string; onSaved: (after: GroupSettings) => void; onClose: () => void }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const monthLabel = useMonthLabel();
  const { state, reload, setData } = useApiLoad(() => payGroupsApi.settings(client, groupId), [client, groupId]);
  const settings = state.status === 'ready' ? state.data : null;
  if (settings?.may_change && settings.next_window?.month === month) return <WindowDialog settings={settings} onSettings={setData} onSaved={onSaved} onClose={onClose} />;
  return (
    <FormDialog title={t('paySettings.window.title', { month: monthLabel(month) })} saving={false} failure={null} hasErrors={false} onClose={onClose} onSubmit={() => false} dismissLabel={t('common.close')} hideSubmit>
      {state.status === 'loading' ? (
        <LoadingState lines={3} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={3} />
      ) : (
        <InlineMessage tone="info">{t(settings?.may_change ? 'paySettings.window.passed' : 'paySettings.window.denied')}</InlineMessage>
      )}
    </FormDialog>
  );
}

/** The last day of one month can be changed by this reader in this build; the server decides in the end. */
export const windowOffered = (run: { attendance_window?: { from: string; to: string }; period_start: string; period_end: string } | null): boolean =>
  cutoffReleased() || (!!run?.attendance_window && (run.attendance_window.from !== run.period_start || run.attendance_window.to !== run.period_end));
