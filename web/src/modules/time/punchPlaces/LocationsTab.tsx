import { CrosshairIcon, MapPinIcon, MapPinOffIcon, PencilIcon, Trash2Icon } from 'lucide-react';
import { useState } from 'react';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FormDialog, Notice, usePick } from '@/modules/approvals/approvalsUi';
import { type WorkLocation, jobApi } from '@/modules/people/job/jobApi';
import { callNoContent } from '../scheduleUi';
import { useTimeTranslation } from '../useTimeTranslation';
import { punchPlacesApi } from './punchPlacesApi';
import { type Errors, type FenceForm, RADIUS, fenceFormOf, positionText, readFenceRefusal, toFenceInput, validateFence } from './punchPlacesModel';
import { ConfirmDialog } from './punchPlacesUi';

/**
 * Tab 1 — the geofence of each work location (T-0242 §3): centre and radius (50–5000 m), set, moved or removed.
 * Archived locations never match a punch. Changing a fence affects new punches only.
 */
export function LocationsTab() {
  const { t } = useTimeTranslation();
  const client = useApiClient();
  const pick = usePick();
  const canWrite = usePermissions().can(PERMISSION.employeeWrite);
  const list = useApiLoad(() => jobApi.listWorkLocations(client), [client]);
  const [editing, setEditing] = useState<WorkLocation | null>(null);
  const [removing, setRemoving] = useState<WorkLocation | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  if (list.state.status === 'loading') return <LoadingState lines={4} />;
  if (list.state.status === 'failed') return <ApiFailureState failure={list.state.failure} onRetry={list.reload} />;
  const items = list.state.data.items;

  return (
    <>
      <InlineMessage tone="info" className="mb-4">
        <p>{t('punchPlaces.fence.intro')}</p>
        <p className="mt-1">{t('punchPlaces.fence.noMap')}</p>
      </InlineMessage>
      <InlineMessage tone="warning" className="mb-4">
        {t('punchPlaces.fence.homeWarning')}
      </InlineMessage>
      <Notice text={notice} />
      {items.length === 0 ? (
        <EmptyState icon={MapPinIcon} title={t('punchPlaces.fence.emptyTitle')} description={t('punchPlaces.fence.empty')} />
      ) : (
        <ul aria-label={t('punchPlaces.fence.list')} className="flex flex-col divide-y divide-border rounded-card border border-border bg-card">
          {items.map((location) => {
            const name = pick(location.name_ar, location.name_en);
            const archived = location.status === 'ARCHIVED';
            const fence = location.fence ?? null;
            return (
              <li key={location.id} aria-label={name} className="flex flex-col gap-2 px-4 py-3 text-sm sm:flex-row sm:items-center sm:gap-4">
                <div className="flex min-w-0 flex-col gap-1">
                  <p className="font-medium text-foreground">
                    {name}
                    {location.city ? <span className="font-normal text-muted-foreground"> · {location.city}</span> : null}
                  </p>
                  {fence ? (
                    <p className="text-muted-foreground">
                      {t('punchPlaces.fence.set', { radius: fence.radius_m })}{' '}
                      <span dir="ltr" className="font-mono tabular-nums">
                        {fence.latitude}, {fence.longitude}
                      </span>
                    </p>
                  ) : (
                    <p className="text-muted-foreground">{t('punchPlaces.fence.none')}</p>
                  )}
                  {archived ? <p className="text-muted-foreground">{t('punchPlaces.fence.archived')}</p> : null}
                </div>
                {canWrite && !archived ? (
                  <div className="flex flex-wrap gap-1 sm:ms-auto">
                    <Button type="button" variant="outline" onClick={() => setEditing(location)}>
                      {fence ? <PencilIcon aria-hidden="true" /> : <MapPinIcon aria-hidden="true" />}
                      {fence ? t('punchPlaces.fence.change') : t('punchPlaces.fence.add')}
                      {' '}
                      <span className="sr-only">{name}</span>
                    </Button>
                    {fence ? (
                      <Button type="button" variant="ghost" onClick={() => setRemoving(location)}>
                        <Trash2Icon aria-hidden="true" />
                        {t('punchPlaces.fence.remove')}
                        {' '}
                        <span className="sr-only">{name}</span>
                      </Button>
                    ) : null}
                  </div>
                ) : null}
              </li>
            );
          })}
        </ul>
      )}
      {editing ? (
        <FenceDialog
          location={editing}
          onClose={() => setEditing(null)}
          onSaved={(saved) => {
            setEditing(null);
            setNotice(t('punchPlaces.fence.saved', { name: pick(saved.name_ar, saved.name_en) }));
            list.reload();
          }}
        />
      ) : null}
      {removing ? (
        <ConfirmDialog
          title={t('punchPlaces.fence.removeTitle', { name: pick(removing.name_ar, removing.name_en) })}
          action={t('punchPlaces.fence.removeDo')}
          onClose={() => setRemoving(null)}
          onConfirm={async () => {
            const failure = await callNoContent(() => punchPlacesApi.clearFence(client, removing.id, removing.version ?? 1));
            if (failure) return failure;
            setRemoving(null);
            setNotice(t('punchPlaces.fence.removed', { name: pick(removing.name_ar, removing.name_en) }));
            list.reload();
            return null;
          }}
        >
          <p>{t('punchPlaces.fence.removeConfirm')}</p>
        </ConfirmDialog>
      ) : null}
    </>
  );
}

type Locating = { status: 'idle' } | { status: 'reading' } | { status: 'failed'; reason: 'denied' | 'unavailable' | 'timeout' | 'unsupported' };

/** Set or move the fence of one location: typed coordinates or this browser's position, and the radius. */
function FenceDialog({ location, onClose, onSaved }: { location: WorkLocation; onClose: () => void; onSaved: (saved: WorkLocation) => void }) {
  const { t } = useTimeTranslation();
  const client = useApiClient();
  const pick = usePick();
  const [form, setForm] = useState<FenceForm>(() => fenceFormOf(location.fence));
  const [errors, setErrors] = useState<Errors>({});
  const [general, setGeneral] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);
  const [locating, setLocating] = useState<Locating>({ status: 'idle' });

  function update(patch: Partial<FenceForm>, ...fields: string[]) {
    setForm((previous) => ({ ...previous, ...patch }));
    setErrors((previous) => Object.fromEntries(Object.entries(previous).filter(([field]) => !fields.includes(field))));
    setGeneral(null);
  }

  /** Read only when asked (a click), once, never watched; the position goes into the two fields and nowhere else. */
  function readMyPosition() {
    if (!('geolocation' in navigator)) {
      setLocating({ status: 'failed', reason: 'unsupported' });
      return;
    }
    setLocating({ status: 'reading' });
    navigator.geolocation.getCurrentPosition(
      (position) => {
        update({ latitude: positionText(position.coords.latitude), longitude: positionText(position.coords.longitude) }, 'latitude', 'longitude');
        setLocating({ status: 'idle' });
      },
      (error) => {
        const reason = error.code === error.PERMISSION_DENIED ? 'denied' : error.code === error.TIMEOUT ? 'timeout' : 'unavailable';
        setLocating({ status: 'failed', reason });
      },
      { enableHighAccuracy: true, timeout: 15_000, maximumAge: 0 },
    );
  }

  async function submit(): Promise<boolean> {
    setFailure(null);
    setGeneral(null);
    const found = validateFence(form);
    setErrors(found);
    if (Object.keys(found).length > 0) return true;
    setSaving(true);
    const outcome = await callApi(() => punchPlacesApi.setFence(client, location.id, toFenceInput(form, location.version ?? 1)));
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data);
      return false;
    }
    const refusal = readFenceRefusal(outcome.failure.details);
    setErrors(refusal.errors);
    setGeneral(refusal.general);
    if (Object.keys(refusal.errors).length === 0 && !refusal.general) setFailure(outcome.failure);
    return Object.keys(refusal.errors).length > 0;
  }

  const error = (field: string) => (errors[field] ? t(errors[field]!, { min: RADIUS.min, max: RADIUS.max }) : undefined);
  const name = pick(location.name_ar, location.name_en);

  return (
    <FormDialog
      title={location.fence ? t('punchPlaces.fence.changeTitle', { name }) : t('punchPlaces.fence.addTitle', { name })}
      description={t('punchPlaces.fence.dialogHelp')}
      saving={saving}
      failure={failure}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={onClose}
      onSubmit={submit}
    >
      {general ? (
        <InlineMessage tone="danger" role="alert">
          {t(general)}
        </InlineMessage>
      ) : null}
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
        <Field label={t('punchPlaces.fence.latitude')} required hint={t('punchPlaces.fence.latitudeHint')} error={error('latitude')}>
          {(control) => (
            <Input
              {...control}
              name="latitude"
              inputMode="decimal"
              dir="ltr"
              autoComplete="off"
              value={form.latitude}
              onChange={(event) => update({ latitude: event.target.value }, 'latitude')}
            />
          )}
        </Field>
        <Field label={t('punchPlaces.fence.longitude')} required hint={t('punchPlaces.fence.longitudeHint')} error={error('longitude')}>
          {(control) => (
            <Input
              {...control}
              name="longitude"
              inputMode="decimal"
              dir="ltr"
              autoComplete="off"
              value={form.longitude}
              onChange={(event) => update({ longitude: event.target.value }, 'longitude')}
            />
          )}
        </Field>
      </div>
      <div className="flex flex-col gap-1">
        <div>
          <Button type="button" variant="outline" disabled={locating.status === 'reading'} onClick={readMyPosition}>
            <CrosshairIcon aria-hidden="true" />
            {locating.status === 'reading' ? t('punchPlaces.fence.locating') : t('punchPlaces.fence.useMine')}
          </Button>
        </div>
        <p className="text-xs text-muted-foreground">{t('punchPlaces.fence.useMineHint')}</p>
        {locating.status === 'failed' ? (
          <InlineMessage tone="warning" role="alert">
            <span className="inline-flex items-center gap-2">
              <MapPinOffIcon aria-hidden="true" className="size-4 shrink-0" />
              {t(`punchPlaces.fence.locate.${locating.reason}`)}
            </span>
          </InlineMessage>
        ) : null}
      </div>
      <Field
        className="max-w-60"
        label={t('punchPlaces.fence.radius')}
        required
        hint={t('punchPlaces.fence.radiusHint', { min: RADIUS.min, max: RADIUS.max, proposed: RADIUS.proposed })}
        error={error('radius_m')}
      >
        {(control) => (
          <Input
            {...control}
            name="radius_m"
            inputMode="numeric"
            dir="ltr"
            autoComplete="off"
            value={form.radius}
            onChange={(event) => update({ radius: event.target.value }, 'radius_m')}
          />
        )}
      </Field>
      <p className="text-xs text-muted-foreground">{t('punchPlaces.fence.newPunchesOnly')}</p>
    </FormDialog>
  );
}
