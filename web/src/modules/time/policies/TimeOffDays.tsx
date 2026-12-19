import type { Schemas } from '@datropix/api-client';
import { useState } from 'react';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { useScheduleTranslation } from '../useScheduleTranslation';
import { TIME_OFF_DAYS, TIME_OFF_DAYS_KEY, wholeOfText } from './policyModel';

/** The stored value of the setting, or the default while the company kept it (or the list cannot be read). */
function daysOf(settings: ReadonlyArray<{ key: string; value?: unknown }> | null): number | null {
  if (!settings) return null;
  const value = settings.find((setting) => setting.key === TIME_OFF_DAYS_KEY)?.value;
  return typeof value === 'number' && Number.isInteger(value) ? value : TIME_OFF_DAYS.fallback;
}

/**
 * How long time off given instead of overtime pay may be used: one number for the whole company
 * (`time.overtime_time_off_valid_days`, 1–365, default 90). The balance itself is not built yet (T-0237 slice 2):
 * the box says so, so nobody expects it to work today.
 */
export function TimeOffDays({ canChange }: { canChange: boolean }) {
  const { t } = useScheduleTranslation();
  const client = useApiClient();
  const settings = useApiLoad(() => client.GET('/v1/tenancy/settings'), [client]);
  const [open, setOpen] = useState(false);
  const days = settings.state.status === 'ready' ? daysOf(settings.state.data.settings) : null;

  return (
    <section aria-labelledby="time-off-days" className="mb-4 flex flex-col gap-2 rounded-card border border-border bg-card px-4 py-3 text-sm">
      <h2 id="time-off-days" className="font-medium">
        {t('policies.timeOff.title')}
      </h2>
      <p>
        {settings.state.status === 'loading'
          ? t('policies.timeOff.reading')
          : days === null
            ? t('policies.timeOff.unknown')
            : t('policies.timeOff.value', { n: days })}
      </p>
      <InlineMessage tone="warning">{t('policies.timeOff.notYet')}</InlineMessage>
      {canChange && days !== null ? (
        <div>
          <Button type="button" size="sm" variant="outline" onClick={() => setOpen(true)}>
            {t('policies.timeOff.change')}
          </Button>
        </div>
      ) : null}
      {open && days !== null ? (
        <TimeOffDaysDialog
          days={days}
          onClose={() => setOpen(false)}
          onSaved={(next) => {
            setOpen(false);
            settings.setData(next);
          }}
        />
      ) : null}
    </section>
  );
}

type SettingsList = Schemas['CompanySettingsResponse'];

function TimeOffDaysDialog({ days, onClose, onSaved }: { days: number; onClose: () => void; onSaved: (settings: SettingsList) => void }) {
  const { t } = useScheduleTranslation();
  const client = useApiClient();
  const [text, setText] = useState(String(days));
  const [error, setError] = useState<string | undefined>();
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);

  async function submit(): Promise<boolean> {
    setFailure(null);
    const value = wholeOfText(text);
    if (value === null || Number.isNaN(value) || value < TIME_OFF_DAYS.min || value > TIME_OFF_DAYS.max) {
      setError(t('policies.timeOff.range'));
      return true;
    }
    setSaving(true);
    const outcome = await callApi(() => client.PATCH('/v1/tenancy/settings', { body: { changes: [{ key: TIME_OFF_DAYS_KEY, value }] } }));
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data);
      return false;
    }
    if (outcome.failure.details.some((detail) => detail.field.endsWith(TIME_OFF_DAYS_KEY) || detail.code === 'OUT_OF_RANGE')) {
      setError(t('policies.timeOff.range'));
      return true;
    }
    setFailure(outcome.failure);
    return false;
  }

  return (
    <FormDialog
      title={t('policies.timeOff.title')}
      description={t('policies.timeOff.help')}
      saving={saving}
      failure={failure}
      hasErrors={Boolean(error)}
      onClose={onClose}
      onSubmit={submit}
    >
      <Field label={t('policies.timeOff.label')} required hint={t('policies.timeOff.range')} error={error}>
        {(control) => (
          <Input
            {...control}
            name="time_off_days"
            inputMode="numeric"
            dir="ltr"
            autoComplete="off"
            className="max-w-32"
            value={text}
            onChange={(event) => {
              setText(event.target.value);
              setError(undefined);
            }}
          />
        )}
      </Field>
    </FormDialog>
  );
}
