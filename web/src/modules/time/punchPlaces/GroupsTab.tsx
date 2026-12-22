import { MapIcon, PencilIcon, PlusIcon, Trash2Icon } from 'lucide-react';
import { useState } from 'react';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { CheckboxField, FormDialog, Notice, usePick } from '@/modules/approvals/approvalsUi';
import { type WorkLocation, jobApi } from '@/modules/people/job/jobApi';
import { callNoContent } from '../scheduleUi';
import { useTimeTranslation } from '../useTimeTranslation';
import { type PunchLocationGroup, punchPlacesApi } from './punchPlacesApi';
import {
  type Errors,
  GROUP_NAME_MAX,
  type GroupForm,
  type GroupList,
  groupFormOf,
  groupLists,
  readGroupRefusal,
  toGroupInput,
  toggled,
  validateGroup,
} from './punchPlacesModel';
import { ConfirmDialog } from './punchPlacesUi';

/**
 * Tab 3 — location groups (T-0242 S1): a named set of work locations for LOCATION_GROUP policies, one list for check-in
 * and check-out, or two. A group a policy names cannot be deleted (409 IN_USE).
 */
export function GroupsTab() {
  const { t } = useTimeTranslation();
  const client = useApiClient();
  const pick = usePick();
  const canManage = usePermissions().can(PERMISSION.timeShiftManage);
  const list = useApiLoad(() => punchPlacesApi.listGroups(client), [client]);
  const [editing, setEditing] = useState<PunchLocationGroup | 'new' | null>(null);
  const [removing, setRemoving] = useState<PunchLocationGroup | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const add = canManage ? (
    <Button type="button" onClick={() => setEditing('new')} className="w-full sm:w-auto">
      <PlusIcon aria-hidden="true" />
      {t('punchPlaces.groups.add')}
    </Button>
  ) : null;

  if (list.state.status === 'loading') return <LoadingState lines={4} />;
  if (list.state.status === 'failed') return <ApiFailureState failure={list.state.failure} onRetry={list.reload} />;
  const items = list.state.data.items;

  return (
    <>
      <div className="mb-4 flex flex-col gap-3 sm:flex-row sm:items-start sm:justify-between">
        <InlineMessage tone="info" className="sm:max-w-2xl">
          {t('punchPlaces.groups.intro')}
        </InlineMessage>
        {items.length > 0 ? add : null}
      </div>
      <Notice text={notice} />
      {items.length === 0 ? (
        <EmptyState icon={MapIcon} title={t('punchPlaces.groups.emptyTitle')} description={t('punchPlaces.groups.empty')} action={add} />
      ) : (
        <ul aria-label={t('punchPlaces.groups.list')} className="flex flex-col divide-y divide-border rounded-card border border-border bg-card">
          {items.map((group) => {
            const name = pick(group.name_ar, group.name_en);
            return (
              <li key={group.id} aria-label={name} className="flex flex-col gap-2 px-4 py-3 text-sm sm:flex-row sm:items-center sm:gap-4">
                <div className="flex min-w-0 flex-col gap-1">
                  <p className="font-medium text-foreground">{name}</p>
                  <p className="text-muted-foreground">
                    {group.separate_in_out
                      ? t('punchPlaces.groups.separateCount', { in: group.check_in_location_ids.length, out: group.check_out_location_ids.length })
                      : t('punchPlaces.groups.oneCount', { n: group.location_ids.length })}
                    {' · '}
                    {t('punchPlaces.groups.usedBy', { n: group.policy_count })}
                  </p>
                </div>
                {canManage ? (
                  <div className="flex flex-wrap gap-1 sm:ms-auto">
                    <Button type="button" size="icon" variant="ghost" aria-label={t('punchPlaces.groups.edit', { name })} onClick={() => setEditing(group)}>
                      <PencilIcon aria-hidden="true" />
                    </Button>
                    <Button type="button" size="icon" variant="ghost" aria-label={t('punchPlaces.groups.delete', { name })} onClick={() => setRemoving(group)}>
                      <Trash2Icon aria-hidden="true" />
                    </Button>
                  </div>
                ) : null}
              </li>
            );
          })}
        </ul>
      )}
      {editing ? (
        <GroupDialog
          group={editing === 'new' ? null : editing}
          onClose={() => setEditing(null)}
          onSaved={(saved) => {
            setEditing(null);
            setNotice(t('punchPlaces.groups.saved', { name: pick(saved.name_ar, saved.name_en) }));
            list.reload();
          }}
        />
      ) : null}
      {removing ? (
        <ConfirmDialog
          title={t('punchPlaces.groups.deleteTitle', { name: pick(removing.name_ar, removing.name_en) })}
          action={t('punchPlaces.groups.deleteDo')}
          blocked={removing.policy_count > 0}
          onClose={() => setRemoving(null)}
          onConfirm={async () => {
            const failure = await callNoContent(() => punchPlacesApi.removeGroup(client, removing.id, removing.version));
            if (failure) {
              list.reload();
              return failure;
            }
            setRemoving(null);
            setNotice(t('punchPlaces.groups.deleted', { name: pick(removing.name_ar, removing.name_en) }));
            list.reload();
            return null;
          }}
        >
          <p>{removing.policy_count > 0 ? t('punchPlaces.refused.IN_USE') : t('punchPlaces.groups.deleteConfirm')}</p>
        </ConfirmDialog>
      ) : null}
    </>
  );
}

function GroupDialog({ group, onClose, onSaved }: { group: PunchLocationGroup | null; onClose: () => void; onSaved: (saved: PunchLocationGroup) => void }) {
  const { t } = useTimeTranslation();
  const client = useApiClient();
  const pick = usePick();
  const locations = useApiLoad(() => jobApi.listWorkLocations(client), [client]);
  const [form, setForm] = useState<GroupForm>(() => groupFormOf(group));
  const [errors, setErrors] = useState<Errors>({});
  const [general, setGeneral] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);

  function update(patch: Partial<GroupForm>, ...fields: string[]) {
    setForm((previous) => ({ ...previous, ...patch }));
    setErrors((previous) => Object.fromEntries(Object.entries(previous).filter(([field]) => !fields.includes(field))));
    setGeneral(null);
  }

  async function submit(): Promise<boolean> {
    setFailure(null);
    setGeneral(null);
    const found = validateGroup(form);
    setErrors(found);
    if (Object.keys(found).length > 0) return true;
    setSaving(true);
    const body = toGroupInput(form, group?.version);
    const outcome = await callApi(() => (group ? punchPlacesApi.updateGroup(client, group.id, body) : punchPlacesApi.createGroup(client, body)));
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data);
      return false;
    }
    const refusal = readGroupRefusal(outcome.failure.details);
    setErrors(refusal.errors);
    setGeneral(refusal.general);
    if (Object.keys(refusal.errors).length === 0 && !refusal.general) setFailure(outcome.failure);
    return Object.keys(refusal.errors).length > 0;
  }

  const error = (field: string) => (errors[field] ? t(errors[field]!, { max: GROUP_NAME_MAX }) : undefined);
  // Active places can be chosen; an archived one already in the group stays listed (it never matches a punch).
  const offered = (all: readonly WorkLocation[]) =>
    all.filter((location) => location.status === 'ACTIVE' || groupLists(form.separate_in_out).some((list) => form[list].includes(location.id)));

  return (
    <FormDialog
      title={group ? t('punchPlaces.groups.editTitle', { name: pick(group.name_ar, group.name_en) }) : t('punchPlaces.groups.add')}
      description={t('punchPlaces.groups.dialogHelp')}
      saving={saving}
      failure={failure}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={onClose}
      onSubmit={submit}
      wide
      stickyActions
    >
      {general ? (
        <InlineMessage tone="danger" role="alert">
          {t(general)}
        </InlineMessage>
      ) : null}
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
        <Field label={t('punchPlaces.groups.nameAr')} required error={error('name_ar')}>
          {(control) => (
            <Input {...control} name="name_ar" dir="rtl" maxLength={GROUP_NAME_MAX} value={form.name_ar} onChange={(event) => update({ name_ar: event.target.value }, 'name_ar')} />
          )}
        </Field>
        <Field label={t('punchPlaces.groups.nameEn')} required error={error('name_en')}>
          {(control) => (
            <Input {...control} name="name_en" dir="ltr" maxLength={GROUP_NAME_MAX} value={form.name_en} onChange={(event) => update({ name_en: event.target.value }, 'name_en')} />
          )}
        </Field>
      </div>
      <div className="flex flex-col gap-1">
        <CheckboxField
          name="separate_in_out"
          label={t('punchPlaces.groups.separate')}
          checked={form.separate_in_out}
          onChange={(separate_in_out) => {
            // Switching carries the chosen places over, so nothing typed is lost.
            const one = [...new Set([...form.location_ids, ...form.check_in_location_ids, ...form.check_out_location_ids])];
            update(
              separate_in_out
                ? { separate_in_out, check_in_location_ids: form.check_in_location_ids.length ? form.check_in_location_ids : one, check_out_location_ids: form.check_out_location_ids.length ? form.check_out_location_ids : one }
                : { separate_in_out, location_ids: one },
              'location_ids',
              'check_in_location_ids',
              'check_out_location_ids',
            );
          }}
        />
        <p className="ps-6 text-xs text-muted-foreground">{t('punchPlaces.groups.separateHint')}</p>
      </div>
      {locations.state.status === 'loading' ? <LoadingState lines={2} /> : null}
      {locations.state.status === 'failed' ? <ApiFailureState failure={locations.state.failure} onRetry={locations.reload} headingLevel={3} /> : null}
      {locations.state.status === 'ready'
        ? groupLists(form.separate_in_out).map((list) => (
            <PlaceList
              key={list}
              list={list}
              places={offered(locations.state.status === 'ready' ? locations.state.data.items : [])}
              chosen={form[list]}
              error={error(list)}
              onChange={(ids) => update({ [list]: ids } as Partial<GroupForm>, list)}
            />
          ))
        : null}
    </FormDialog>
  );
}

function PlaceList({
  list,
  places,
  chosen,
  error,
  onChange,
}: {
  list: GroupList;
  places: readonly WorkLocation[];
  chosen: readonly string[];
  error: string | undefined;
  onChange: (ids: string[]) => void;
}) {
  const { t } = useTimeTranslation();
  const pick = usePick();
  const active = places.filter((place) => place.status === 'ACTIVE');
  return (
    <fieldset className="flex flex-col gap-2 rounded-card border border-border p-4">
      <legend className="px-1 text-sm font-semibold">{t(`punchPlaces.groups.listName.${list}`)}</legend>
      <div className="flex flex-wrap gap-2">
        <Button type="button" variant="outline" size="sm" onClick={() => onChange([...new Set([...chosen, ...active.map((place) => place.id)])])}>
          {t('punchPlaces.groups.addAll')}
        </Button>
        <Button type="button" variant="ghost" size="sm" disabled={chosen.length === 0} onClick={() => onChange([])}>
          {t('punchPlaces.groups.removeAll')}
        </Button>
      </div>
      {places.length === 0 ? <p className="text-sm text-muted-foreground">{t('punchPlaces.groups.noLocations')}</p> : null}
      {places.map((place) => {
        const note = place.status === 'ARCHIVED' ? t('punchPlaces.groups.archived') : place.fence ? null : t('punchPlaces.groups.noFence');
        return (
          <div key={place.id} className="flex flex-col">
            <CheckboxField
              name={list}
              label={pick(place.name_ar, place.name_en)}
              checked={chosen.includes(place.id)}
              onChange={(on) => onChange(toggled(chosen, place.id, on))}
            />
            {note ? <p className="ps-6 text-xs text-muted-foreground">{note}</p> : null}
          </div>
        );
      })}
      {error ? <p className="text-xs font-medium text-danger-fg">{error}</p> : null}
    </fieldset>
  );
}
