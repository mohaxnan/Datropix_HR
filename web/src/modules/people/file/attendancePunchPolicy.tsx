import { MapPinIcon } from 'lucide-react';
import { useState } from 'react';
import { ApiFailureState, LoadingState, StatePanel } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { Notice, usePick } from '@/modules/approvals/approvalsUi';
import { policiesApi } from '@/modules/time/policies/policiesApi';
import { type EffectivePunchPolicy, punchPlacesApi } from '@/modules/time/punchPlaces/punchPlacesApi';
import { PunchPlacesRefusal } from '@/modules/time/punchPlaces/punchPlacesUi';
import { useTimeTranslation } from '@/modules/time/useTimeTranslation';
import { EmployeeDevicesPanel } from './attendanceDevices';

/** Employee file → attendance (T-0242): where he may punch himself, and his punch phones (W3). */
export function EmployeePunchPolicy({ employeeId }: { employeeId: string }) {
  return (
    <div className="flex flex-col gap-4">
      <PunchPolicySection employeeId={employeeId} />
      <EmployeeDevicesPanel employeeId={employeeId} />
    </div>
  );
}

/**
 * Employee file → attendance: the location policy that applies to him now and where it comes from (T-0242 S1:
 * OVERRIDE, ORDER, DEFAULT or BUILT_IN), with the places he may punch at by name (no coordinates here: a fence centre
 * may be a private place, security s607-5). HR with `time.shift.manage` sets a policy for him by name or removes it.
 * Reading needs `time.attendance.read` covering him: out of reach the server answers 404, shown as "not available".
 */
function PunchPolicySection({ employeeId }: { employeeId: string }) {
  const { t } = useTimeTranslation();
  const client = useApiClient();
  const pick = usePick();
  const canManage = usePermissions().can(PERMISSION.timeShiftManage);
  const effective = useApiLoad(() => punchPlacesApi.effective(client, employeeId), [client, employeeId]);
  const [changing, setChanging] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [busy, setBusy] = useState(false);

  if (effective.state.status === 'loading') return <LoadingState lines={3} />;
  if (effective.state.status === 'failed') {
    const failed = effective.state.failure;
    if (failed.code === 'NOT_FOUND') {
      return <StatePanel icon={MapPinIcon} title={t('punchPlaces.employee.notFoundTitle')} description={t('punchPlaces.employee.notFound')} />;
    }
    return <ApiFailureState failure={failed} onRetry={effective.reload} headingLevel={3} />;
  }
  const policy = effective.state.data;

  async function clear(current: EffectivePunchPolicy) {
    if (current.override_version === null) return;
    setBusy(true);
    setFailure(null);
    setNotice(null);
    const outcome = await callApi(() => punchPlacesApi.clearOverride(client, employeeId, current.override_version!));
    setBusy(false);
    if (!outcome.ok) {
      setFailure(outcome.failure);
      effective.reload();
      return;
    }
    effective.setData(outcome.data);
    setNotice(t('punchPlaces.employee.cleared'));
  }

  return (
    <section aria-labelledby="punch-policy-title" className="flex flex-col gap-4 rounded-card border border-border bg-card p-4">
      <h3 id="punch-policy-title" className="text-base font-semibold">
        {t('punchPlaces.employee.title')}
      </h3>
      <Notice text={notice} />
      {failure ? <PunchPlacesRefusal failure={failure} /> : null}
      <dl className="grid grid-cols-1 gap-x-6 gap-y-2 text-sm sm:grid-cols-3">
        <dt className="text-muted-foreground">{t('punchPlaces.employee.policy')}</dt>
        <dd className="font-medium sm:col-span-2">{policy.policy ? policy.policy.name : t('punchPlaces.employee.builtIn')}</dd>
        <dt className="text-muted-foreground">{t('punchPlaces.employee.source')}</dt>
        <dd className="sm:col-span-2">{t(`punchPlaces.employee.sources.${policy.source}`)}</dd>
        <dt className="text-muted-foreground">{t('punchPlaces.employee.mode')}</dt>
        <dd className="sm:col-span-2">{t(`punchPlaces.modes.${policy.mode}`)}</dd>
        {policy.mode === 'BLOCKED' ? null : (
          <>
            <dt className="text-muted-foreground">{t('punchPlaces.employee.channels')}</dt>
            <dd className="sm:col-span-2">{policy.channels.map((channel) => t(`punchPlaces.channels.${channel}`)).join(t('punchPlaces.listSeparator'))}</dd>
          </>
        )}
      </dl>
      {policy.no_place_today ? (
        <InlineMessage tone="warning">{t('punchPlaces.employee.noPlaceToday')}</InlineMessage>
      ) : null}
      {policy.mode !== 'BLOCKED' && policy.mode !== 'ANYWHERE' ? (
        policy.locations.length === 0 ? (
          policy.no_place_today ? null : <InlineMessage tone="warning">{t('punchPlaces.employee.noPlaces')}</InlineMessage>
        ) : (
          <div className="flex flex-col gap-1">
            <h4 className="text-sm font-medium">{t('punchPlaces.employee.places')}</h4>
            <ul aria-label={t('punchPlaces.employee.places')} className="flex flex-col gap-1 text-sm">
              {policy.locations.map((place) => (
                <li key={`${place.id}-${place.side}`}>
                  {pick(place.name_ar, place.name_en)} · {t(`punchPlaces.sides.${place.side}`)} · {t('punchPlaces.employee.radius', { radius: place.radius_m })}
                </li>
              ))}
            </ul>
          </div>
        )
      ) : null}
      {canManage ? (
        changing ? (
          <ChooseOverride
            employeeId={employeeId}
            current={policy}
            onClose={() => setChanging(false)}
            onSaved={(saved) => {
              setChanging(false);
              effective.setData(saved);
              setNotice(t('punchPlaces.employee.saved', { name: saved.policy?.name ?? '' }));
            }}
          />
        ) : (
          <div className="flex flex-wrap gap-2">
            <Button type="button" variant="outline" disabled={busy} onClick={() => setChanging(true)}>
              {t('punchPlaces.employee.change')}
            </Button>
            {policy.source === 'OVERRIDE' ? (
              <Button type="button" variant="ghost" disabled={busy} onClick={() => void clear(policy)}>
                {busy ? t('punchPlaces.working') : t('punchPlaces.employee.clear')}
              </Button>
            ) : null}
          </div>
        )
      ) : null}
    </section>
  );
}

/** Pick one location policy for him by name; it wins over the order until removed. */
function ChooseOverride({
  employeeId,
  current,
  onClose,
  onSaved,
}: {
  employeeId: string;
  current: EffectivePunchPolicy;
  onClose: () => void;
  onSaved: (saved: EffectivePunchPolicy) => void;
}) {
  const { t } = useTimeTranslation();
  const client = useApiClient();
  const policies = useApiLoad(() => policiesApi.list(client, 'PUNCH_LOCATION'), [client]);
  const [chosen, setChosen] = useState(current.source === 'OVERRIDE' ? (current.policy?.id ?? '') : '');
  const [error, setError] = useState<string | undefined>(undefined);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);

  async function save() {
    setFailure(null);
    if (!chosen) {
      setError(t('punchPlaces.employee.choose'));
      return;
    }
    setSaving(true);
    const outcome = await callApi(() => punchPlacesApi.setOverride(client, employeeId, chosen, current.override_version));
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data);
      return;
    }
    if (outcome.failure.details.some((detail) => detail.field === 'policy_id')) setError(t('punchPlaces.refused.POLICY_UNKNOWN'));
    else setFailure(outcome.failure);
  }

  return (
    <form
      className="flex flex-col gap-3 rounded-card border border-border p-4"
      onSubmit={(event) => {
        event.preventDefault();
        void save();
      }}
    >
      <p className="text-sm text-muted-foreground">{t('punchPlaces.employee.changeHelp')}</p>
      {policies.state.status === 'failed' ? <ApiFailureState failure={policies.state.failure} onRetry={policies.reload} headingLevel={3} /> : null}
      <Field label={t('punchPlaces.employee.pick')} required error={error}>
        {(control) => (
          <Select
            {...control}
            name="policy_id"
            value={chosen}
            onChange={(event) => {
              setChosen(event.target.value);
              setError(undefined);
            }}
          >
            <option value="">{policies.state.status === 'loading' ? t('punchPlaces.loading') : t('punchPlaces.employee.choose')}</option>
            {policies.state.status === 'ready'
              ? policies.state.data.items.map((item) => (
                  <option key={item.id} value={item.id}>
                    {item.name}
                  </option>
                ))
              : null}
          </Select>
        )}
      </Field>
      {failure ? <PunchPlacesRefusal failure={failure} /> : null}
      <div className="flex flex-wrap gap-2">
        <Button type="submit" disabled={saving}>
          {saving ? t('punchPlaces.saving') : t('punchPlaces.employee.save')}
        </Button>
        <Button type="button" variant="outline" disabled={saving} onClick={onClose}>
          {t('punchPlaces.cancel')}
        </Button>
      </div>
    </form>
  );
}
