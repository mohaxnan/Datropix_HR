import { PlusIcon, Trash2Icon } from 'lucide-react';
import { type FormEvent, useState } from 'react';
import { PageHeader } from '@/components/common/PageHeader';
import { LeaveUnsaved } from '@/components/common/LeaveUnsaved';
import { ApiFailureState, DeniedState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import type { AlertSettings } from './notificationsApi';
import { notificationsApi } from './notificationsApi';
import {
  ALWAYS_ON_KIND,
  LEAD_DAYS_MAX_COUNT,
  SWITCHABLE_KINDS,
  type SettingsDraft,
  type SettingsErrors,
  type SettingsFieldError,
  draftFrom,
  parseSettings,
  serverErrors,
} from './notificationsModel';
import { useNotificationsTranslation } from './useNotificationsTranslation';

/**
 * `/admin/alerts` — the company's proactive-alert thresholds (`/v1/alerts/settings`): lead days before an
 * expiry / contract end / probation end, the waits for unacknowledged custody and pending approvals, and
 * one on/off switch per daily-scan alert (`disabled_kinds`; the bank-account alert is fixed on).
 * Reading needs `platform.settings.read`, saving `platform.settings.update` (the server checks both).
 */
export function AlertSettingsPage() {
  const { t } = useNotificationsTranslation();
  const { can } = usePermissions();
  return (
    <>
      <PageHeader title={t('settings.title')} subtitle={t('settings.subtitle')} />
      {can(PERMISSION.settingsRead) ? <LoadedSettings mayEdit={can(PERMISSION.settingsUpdate)} /> : <DeniedState />}
    </>
  );
}

function LoadedSettings({ mayEdit }: { mayEdit: boolean }) {
  const client = useApiClient();
  const { state, reload, setData } = useApiLoad(() => notificationsApi.getSettings(client), [client]);
  if (state.status === 'loading') return <LoadingState lines={5} />;
  if (state.status === 'failed') return <ApiFailureState failure={state.failure} onRetry={reload} />;
  return <SettingsForm settings={state.data} mayEdit={mayEdit} onSaved={setData} />;
}

function SettingsForm({
  settings,
  mayEdit,
  onSaved,
}: {
  settings: AlertSettings;
  mayEdit: boolean;
  onSaved: (settings: AlertSettings) => void;
}) {
  const { t } = useNotificationsTranslation();
  const client = useApiClient();
  const [draft, setDraft] = useState<SettingsDraft>(() => draftFrom(settings));
  const [errors, setErrors] = useState<SettingsErrors | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);
  const [saved, setSaved] = useState(false);

  const message = (error: SettingsFieldError | null | undefined) => {
    if (!error) return undefined;
    if (error.code === 'range') return t('settings.errors.range', { min: error.min, max: error.max });
    return t(`settings.errors.${error.code}`);
  };

  function change(next: Partial<SettingsDraft>) {
    setDraft((prev) => ({ ...prev, ...next }));
    setSaved(false);
  }

  async function submit(event: FormEvent) {
    event.preventDefault();
    setFailure(null);
    setSaved(false);
    const parsed = parseSettings(draft);
    if (!parsed.ok) {
      setErrors(parsed.errors);
      return;
    }
    setErrors(null);
    setSaving(true);
    const outcome = await callApi(() => notificationsApi.updateSettings(client, parsed.body));
    setSaving(false);
    if (!outcome.ok) {
      const fields = serverErrors(outcome.failure.details, draft);
      if (fields) setErrors(fields);
      setFailure(outcome.failure);
      return;
    }
    // Show what the server stored (lead days come back in its order).
    setDraft(draftFrom(outcome.data));
    onSaved(outcome.data);
    setSaved(true);
  }

  const disabled = !mayEdit || saving;
  return (
    <form noValidate onSubmit={(event) => void submit(event)} className="flex max-w-xl flex-col gap-6">
      {mayEdit ? null : (
        <InlineMessage tone="info" role="status">
          <p>{t('settings.readOnly')}</p>
        </InlineMessage>
      )}
      <fieldset className="flex flex-col gap-3">
        <legend className="mb-1 text-sm font-medium">{t('settings.leadDays')}</legend>
        <p className="text-xs text-muted-foreground">{t('settings.leadDaysHint')}</p>
        {draft.leadDays.map((value, index) => (
          <div key={index} className="flex items-end gap-2">
            <Field label={t('settings.leadDayLabel', { n: index + 1 })} error={message(errors?.leadDays[index])} required className="flex-1">
              {(control) => (
                <Input
                  {...control}
                  inputMode="numeric"
                  value={value}
                  disabled={disabled}
                  onChange={(event) =>
                    change({ leadDays: draft.leadDays.map((v, i) => (i === index ? event.target.value : v)) })
                  }
                />
              )}
            </Field>
            {mayEdit && draft.leadDays.length > 1 ? (
              <Button
                type="button"
                variant="ghost"
                size="icon"
                aria-label={t('settings.removeLeadDay', { n: index + 1 })}
                disabled={saving}
                onClick={() => change({ leadDays: draft.leadDays.filter((_, i) => i !== index) })}
              >
                <Trash2Icon aria-hidden="true" />
              </Button>
            ) : null}
          </div>
        ))}
        {errors?.leadDaysList ? (
          <p role="alert" className="text-xs font-medium text-danger-fg">
            {message(errors.leadDaysList)}
          </p>
        ) : null}
        {mayEdit && draft.leadDays.length < LEAD_DAYS_MAX_COUNT ? (
          <div>
            <Button type="button" variant="outline" size="sm" disabled={saving} onClick={() => change({ leadDays: [...draft.leadDays, ''] })}>
              <PlusIcon aria-hidden="true" />
              {t('settings.addLeadDay')}
            </Button>
          </div>
        ) : null}
      </fieldset>

      <Field label={t('settings.custodyAckDays')} hint={t('settings.custodyAckDaysHint')} error={message(errors?.custodyAckDays)} required>
        {(control) => (
          <Input
            {...control}
            inputMode="numeric"
            value={draft.custodyAckDays}
            disabled={disabled}
            onChange={(event) => change({ custodyAckDays: event.target.value })}
          />
        )}
      </Field>
      <Field
        label={t('settings.approvalPendingDays')}
        hint={t('settings.approvalPendingDaysHint')}
        error={message(errors?.approvalPendingDays)}
        required
      >
        {(control) => (
          <Input
            {...control}
            inputMode="numeric"
            value={draft.approvalPendingDays}
            disabled={disabled}
            onChange={(event) => change({ approvalPendingDays: event.target.value })}
          />
        )}
      </Field>

      <fieldset className="flex flex-col gap-3">
        <legend className="mb-1 text-sm font-medium">{t('settings.kinds.title')}</legend>
        <p className="text-xs text-muted-foreground">{t('settings.kinds.hint')}</p>
        <ul className="flex flex-col gap-2">
          {SWITCHABLE_KINDS.map((kind) => {
            const id = `alert-kind-${kind}`;
            const on = !draft.disabledKinds.includes(kind);
            return (
              <li key={kind} className="flex items-center gap-3">
                <input
                  id={id}
                  type="checkbox"
                  role="switch"
                  checked={on}
                  disabled={disabled}
                  onChange={(event) =>
                    change({
                      disabledKinds: event.target.checked
                        ? draft.disabledKinds.filter((k) => k !== kind)
                        : [...draft.disabledKinds, kind],
                    })
                  }
                  className="size-5 shrink-0 accent-primary"
                />
                <label htmlFor={id} className="text-sm">
                  {t(`settings.kinds.${kind}`)}
                </label>
              </li>
            );
          })}
          <li className="flex items-start gap-3">
            <input
              id={`alert-kind-${ALWAYS_ON_KIND}`}
              type="checkbox"
              role="switch"
              checked
              disabled
              readOnly
              aria-describedby={`alert-kind-${ALWAYS_ON_KIND}-why`}
              className="mt-0.5 size-5 shrink-0 accent-primary"
            />
            <div className="flex flex-col gap-0.5">
              <label htmlFor={`alert-kind-${ALWAYS_ON_KIND}`} className="text-sm">
                {t(`settings.kinds.${ALWAYS_ON_KIND}`)}
              </label>
              <p id={`alert-kind-${ALWAYS_ON_KIND}-why`} className="text-xs text-muted-foreground">
                {t('settings.kinds.alwaysOn')}
              </p>
            </div>
          </li>
        </ul>
      </fieldset>

      <LeaveUnsaved when={JSON.stringify(draft) !== JSON.stringify(draftFrom(settings))} />
      {failure ? <SaveFailureMessage failure={failure} /> : null}
      <div role="status">
        {saved ? (
          <InlineMessage tone="success">
            <p>{t('settings.saved')}</p>
          </InlineMessage>
        ) : null}
      </div>
      {mayEdit ? (
        <div className="flex flex-wrap gap-2">
          <Button type="submit" disabled={saving}>
            {saving ? t('settings.saving') : t('settings.save')}
          </Button>
          <Button
            type="button"
            variant="outline"
            disabled={saving}
            onClick={() => {
              setDraft(draftFrom(settings));
              setErrors(null);
              setFailure(null);
            }}
          >
            {t('settings.reset')}
          </Button>
        </div>
      ) : null}
    </form>
  );
}
