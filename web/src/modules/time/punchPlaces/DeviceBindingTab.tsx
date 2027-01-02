import { useState } from 'react';
import { Link } from '@/app/router';
import { LeaveUnsaved } from '@/components/common/LeaveUnsaved';
import { ApiFailureState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { approvalsApi } from '@/modules/approvals/approvalsApi';
import { DEVICE_BINDING_TYPE_CODE, approvesWithoutPerson } from '@/modules/approvals/approvalsTypes';
import { Notice } from '@/modules/approvals/approvalsUi';
import { APPROVALS_PATHS } from '@/modules/approvals/paths';
import { useTimeTranslation } from '../useTimeTranslation';
import type { DeviceBindingMode } from './punchPlacesApi';

/** The company setting this tab edits (backend `tenancy::settings::DEVICE_BINDING_MODE`). */
export const DEVICE_BINDING_KEY = 'time.device_binding.mode';
export const DEVICE_BINDING_MODES: readonly DeviceBindingMode[] = ['OFF', 'BLOCK_PUNCH', 'BLOCK_APP'];
const modeOf = (value: unknown): DeviceBindingMode | null =>
  DEVICE_BINDING_MODES.find((mode) => mode === value) ?? null;

/**
 * Tab «ربط الجوال» (T-0242 W1 part waiting for S3, spec ux/18 §6.1): the company's binding mode as three radio cards,
 * what binding can and cannot do, and the approval chain of a new-phone request. The setting is changed only with
 * `time.device.manage`: the server says so per key (`can_change`); without it the mode is shown as text.
 */
export function DeviceBindingTab() {
  const { t } = useTimeTranslation();
  const client = useApiClient();
  const settings = useApiLoad(() => client.GET('/v1/tenancy/settings'), [client]);
  const [draft, setDraft] = useState<DeviceBindingMode | null>(null);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  if (settings.state.status === 'loading') return <LoadingState lines={4} />;
  if (settings.state.status === 'failed') return <ApiFailureState failure={settings.state.failure} onRetry={settings.reload} />;
  const row = settings.state.data.settings.find((setting) => setting.key === DEVICE_BINDING_KEY);
  const saved = modeOf(row?.value);
  if (!row || !saved) return <InlineMessage tone="warning">{t('punchPlaces.devices.unknown')}</InlineMessage>;
  const chosen = draft ?? saved;

  async function save() {
    setSaving(true);
    setFailure(null);
    setNotice(null);
    const outcome = await callApi(() => client.PATCH('/v1/tenancy/settings', { body: { changes: [{ key: DEVICE_BINDING_KEY, value: chosen }] } }));
    setSaving(false);
    if (!outcome.ok) {
      setFailure(outcome.failure);
      return;
    }
    settings.setData(outcome.data);
    setDraft(null);
    setNotice(t('punchPlaces.devices.saved'));
  }

  return (
    <div className="flex max-w-3xl flex-col gap-4">
      <LeaveUnsaved when={chosen !== saved} />
      <Notice text={notice} />
      {row.can_change ? (
        <form
          className="flex flex-col gap-3"
          onSubmit={(event) => {
            event.preventDefault();
            void save();
          }}
        >
          <fieldset className="flex flex-col gap-2 rounded-card border border-border p-4">
            <legend className="px-1 text-sm font-semibold">{t('punchPlaces.devices.legend')}</legend>
            <div className="grid grid-cols-1 gap-2">
              {DEVICE_BINDING_MODES.map((mode) => (
                <label
                  key={mode}
                  className="flex cursor-pointer items-start gap-3 rounded-card border border-border p-3 text-sm has-checked:border-primary has-checked:bg-accent has-focus-visible:ring-2 has-focus-visible:ring-ring"
                >
                  <input
                    type="radio"
                    name="device_binding_mode"
                    className="mt-0.5 size-4 accent-primary"
                    checked={chosen === mode}
                    aria-labelledby={`binding-${mode}-title`}
                    aria-describedby={`binding-${mode}-effect`}
                    disabled={saving}
                    onChange={() => setDraft(mode)}
                  />
                  <span className="flex flex-col gap-1">
                    <span id={`binding-${mode}-title`} className="font-medium">
                      {t(`punchPlaces.devices.mode.${mode}.title`)}
                    </span>
                    <span id={`binding-${mode}-effect`} className="text-xs text-muted-foreground">
                      {t(`punchPlaces.devices.mode.${mode}.effect`)}
                    </span>
                  </span>
                </label>
              ))}
            </div>
          </fieldset>
          {failure ? <SaveFailureMessage failure={failure} /> : null}
          <div>
            <Button type="submit" disabled={saving || chosen === saved}>
              {saving ? t('punchPlaces.saving') : t('punchPlaces.devices.save')}
            </Button>
          </div>
        </form>
      ) : (
        <section aria-labelledby="binding-read" className="flex flex-col gap-1 rounded-card border border-border p-4 text-sm">
          <h2 id="binding-read" className="font-semibold">
            {t('punchPlaces.devices.legend')}
          </h2>
          <p className="font-medium">{t(`punchPlaces.devices.mode.${saved}.title`)}</p>
          <p className="text-muted-foreground">{t(`punchPlaces.devices.mode.${saved}.effect`)}</p>
          <p className="text-muted-foreground">{t('punchPlaces.devices.readOnly')}</p>
        </section>
      )}
      <ul className="flex list-disc flex-col gap-1 ps-5 text-sm text-muted-foreground">
        <li>{t('punchPlaces.devices.webNote')}</li>
        <li>{t('punchPlaces.devices.appNote')}</li>
        <li>{t('punchPlaces.devices.limit')}</li>
      </ul>
      <ChainLine />
    </div>
  );
}

/** Who approves a new phone: the company's chain of the built-in request type, opened in the request designer. */
function ChainLine() {
  const { t } = useTimeTranslation();
  const client = useApiClient();
  const types = useApiLoad(() => approvalsApi.listRequestTypes(client), [client]);
  const found = types.state.status === 'ready' ? types.state.data.items.find((type) => type.code === DEVICE_BINDING_TYPE_CODE) : undefined;
  return (
    <section aria-labelledby="binding-chain" className="flex flex-col gap-1 rounded-card border border-border p-4 text-sm">
      <h2 id="binding-chain" className="font-semibold">
        {t('punchPlaces.devices.chainTitle')}
      </h2>
      <p>{t('punchPlaces.devices.chain')}</p>
      {found ? <ChainAutoWarning typeId={found.id} /> : null}
      {types.state.status === 'loading' ? null : (
        <Link
          href={found ? APPROVALS_PATHS.type(found.id, 'paths') : APPROVALS_PATHS.types}
          className="inline-flex min-h-11 items-center self-start text-primary underline-offset-4 hover:underline"
        >
          {t('punchPlaces.devices.chainLink')}
        </Link>
      )}
    </section>
  );
}

/**
 * Hardening S3-10: a published path of the new-phone request that the system approves alone makes binding mean
 * nothing. Said here, before the phone app goes live. A path list the caller may not read says nothing (the link stays).
 */
function ChainAutoWarning({ typeId }: { typeId: string }) {
  const { t } = useTimeTranslation();
  const client = useApiClient();
  const chains = useApiLoad(() => approvalsApi.listChains(client, typeId), [client, typeId]);
  if (chains.state.status !== 'ready') return null;
  const auto = chains.state.data.items.some((chain) => chain.active && approvesWithoutPerson(chain.steps));
  return auto ? <InlineMessage tone="warning">{t('punchPlaces.devices.chainAuto')}</InlineMessage> : null;
}
