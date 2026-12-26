import { ArchiveIcon, ArchiveRestoreIcon, CircleAlertIcon, CircleCheckIcon, MapPinIcon, PencilIcon, PlusIcon, UserCogIcon } from 'lucide-react';
import { useState } from 'react';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { workLocationRefusals } from '../catalogues/areasModel';
import { LocationAreaFields, useZoneLabel } from '../catalogues/LocationAreaFields';
import { OptionalFields, TextField } from '../file/fileFields';
import { useRecordForm } from '../file/useRecordForm';
import { FormDialog } from '../FormDialog';
import { Badge, Ltr, useBilingual } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { type WorkLocation, jobApi } from './jobApi';
import { toWorkLocation, validateWorkLocation, workLocationValues } from './jobForm';
import { WorkLocationHeadDialog } from './WorkLocationHeadDialog';

type Editing =
  | { kind: 'form'; location: WorkLocation | null }
  | { kind: 'status'; location: WorkLocation }
  | { kind: 'head'; location: WorkLocation }
  | null;

/** `/people/work-locations` — the company's own places of work; one that is closed is archived, never deleted. */
export function WorkLocationsPage() {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const { pick, other, otherLang } = useBilingual();
  const { state, reload } = useApiLoad(() => jobApi.listWorkLocations(client), [client]);
  const [editing, setEditing] = useState<Editing>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const mayWrite = can(PERMISSION.employeeWrite);
  const done = (message: string) => {
    setEditing(null);
    setNotice(message);
    reload();
  };
  const add = (
    <Button onClick={() => setEditing({ kind: 'form', location: null })}>
      <PlusIcon aria-hidden="true" />
      {t('workLocation.add')}
    </Button>
  );
  const empty = state.status === 'ready' && state.data.items.length === 0;
  return (
    <>
      <PageHeader
        title={t('workLocation.title')}
        subtitle={t('workLocation.subtitle')}
        actions={mayWrite && state.status === 'ready' && !empty ? add : null}
      />
      <div role="status" aria-live="polite">
        {notice ? (
          <InlineMessage tone="success" className="mb-4">
            {notice}
          </InlineMessage>
        ) : null}
      </div>
      {state.status === 'loading' ? (
        <LoadingState lines={4} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} />
      ) : empty ? (
        <EmptyState
          icon={MapPinIcon}
          title={t('workLocation.emptyTitle')}
          description={t('workLocation.empty')}
          action={mayWrite ? add : null}
        />
      ) : (
        <ul aria-label={t('workLocation.title')} className="grid grid-cols-1 gap-3 lg:grid-cols-2">
          {state.data.items.map((location) => {
            const name = pick(location.name_ar, location.name_en);
            const active = location.status === 'ACTIVE';
            return (
              <li key={location.id} className="flex flex-col gap-3 rounded-card border border-border bg-card p-4">
                <div className="flex flex-wrap items-start justify-between gap-2">
                  <div className="flex min-w-0 flex-col gap-0.5">
                    <h2 className="text-base font-semibold">{name}</h2>
                    <bdi lang={otherLang} className="self-start text-xs text-muted-foreground">
                      {other(location.name_ar, location.name_en)}
                    </bdi>
                  </div>
                  <Badge tone={active ? 'success' : 'muted'} icon={active ? CircleCheckIcon : ArchiveIcon}>
                    {t(`workLocation.status.${location.status}`)}
                  </Badge>
                </div>
                <p className="flex flex-wrap gap-x-4 gap-y-1 text-sm">
                  <span>{t('workLocation.people', { n: location.active_employee_count })}</span>
                  <span className="text-muted-foreground">{location.city ? <bdi>{location.city}</bdi> : t('workLocation.noCity')}</span>
                  {location.code ? (
                    <span className="text-muted-foreground">
                      {t('workLocation.code')} <Ltr>{location.code}</Ltr>
                    </span>
                  ) : null}
                </p>
                <AreaLine location={location} />
                <HeadLine location={location} />
                {mayWrite ? (
                  <div className="flex flex-wrap gap-1">
                    <Button variant="ghost" size="sm" onClick={() => setEditing({ kind: 'form', location })}>
                      <PencilIcon aria-hidden="true" />
                      {t('common.edit')} <span className="sr-only">{name}</span>
                    </Button>
                    <Button variant="ghost" size="sm" onClick={() => setEditing({ kind: 'head', location })}>
                      <UserCogIcon aria-hidden="true" />
                      {t('workLocation.head.action')} <span className="sr-only">{name}</span>
                    </Button>
                    <Button variant="ghost" size="sm" onClick={() => setEditing({ kind: 'status', location })}>
                      {active ? <ArchiveIcon aria-hidden="true" /> : <ArchiveRestoreIcon aria-hidden="true" />}
                      {t(active ? 'workLocation.archive.action' : 'workLocation.reopen.action')} <span className="sr-only">{name}</span>
                    </Button>
                  </div>
                ) : null}
              </li>
            );
          })}
        </ul>
      )}
      {editing?.kind === 'form' ? (
        <WorkLocationDialog location={editing.location} onClose={() => setEditing(null)} onSaved={() => done(t('workLocation.saved'))} />
      ) : editing?.kind === 'head' ? (
        <WorkLocationHeadDialog
          location={editing.location}
          onClose={() => setEditing(null)}
          onSaved={(saved) => done(t(saved.head ? 'workLocation.head.saved' : 'workLocation.head.cleared'))}
          onStale={() => {
            setEditing(null);
            setNotice(null);
            reload();
          }}
        />
      ) : editing ? (
        <StatusDialog
          location={editing.location}
          onClose={() => setEditing(null)}
          onSaved={(saved) => done(t(saved.status === 'ACTIVE' ? 'workLocation.reopen.done' : 'workLocation.archive.done'))}
        />
      ) : null}
    </>
  );
}

/** The area of a place and its own time zone (T-0249 S2); an older server sends neither: nothing is said. */
function AreaLine({ location }: { location: WorkLocation }) {
  const { t } = usePeopleTranslation();
  const { pick } = useBilingual();
  const zoneLabel = useZoneLabel();
  const { area, time_zone: zone } = location;
  if (area === undefined && zone === undefined) return null;
  const areaName = area ? pick(area.name_ar, area.name_en) : null;
  return (
    <p className="flex flex-wrap gap-x-4 gap-y-1 text-sm">
      <span className={area ? undefined : 'text-muted-foreground'}>
        {t('area.field.label')}: {areaName ? <bdi className="font-medium">{area?.active ? areaName : t('catalogue.offOption', { name: areaName })}</bdi> : t('area.field.empty')}
      </span>
      {zone ? (
        <span>
          {t('area.zone.label')}: <bdi className="font-medium">{zoneLabel(zone).label}</bdi>
        </span>
      ) : null}
    </p>
  );
}

/** The manager of a place (T-0236): the «branch manager» approval step goes to him; a badge when nobody can approve. */
function HeadLine({ location }: { location: WorkLocation }) {
  const { t } = usePeopleTranslation();
  const { pick } = useBilingual();
  const dates = useDateFormatters();
  const { head } = location;
  // An older server does not send it: say nothing rather than "no manager".
  if (head === undefined) return null;
  const issue = head ? head.issue : 'NO_HEAD';
  return (
    <p className="flex flex-wrap items-center gap-2 text-sm">
      {head ? (
        <span>
          {t('workLocation.head.field')}: <bdi className="font-medium">{pick(head.employee.full_name_ar, head.employee.full_name_en)}</bdi>
          {' · '}
          <Ltr>{head.employee.employee_code}</Ltr>
          {' · '}
          {t('org.headSince', { date: dates.civil(head.since) })}
        </span>
      ) : null}
      {issue ? (
        <Badge tone="warning" icon={CircleAlertIcon}>
          {t(`workLocation.head.issue.${issue}`)}
        </Badge>
      ) : null}
    </p>
  );
}

function WorkLocationDialog({
  location,
  onClose,
  onSaved,
}: {
  location: WorkLocation | null;
  onClose: () => void;
  onSaved: (saved: WorkLocation) => void;
}) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { pick } = useBilingual();
  const record = useRecordForm({
    initial: () => workLocationValues(location),
    validate: validateWorkLocation,
    send: (values) => jobApi.saveWorkLocation(client, location?.id ?? null, toWorkLocation(values, location?.status ?? 'ACTIVE')),
    refusals: workLocationRefusals,
    onSaved,
  });
  return (
    <FormDialog
      title={location ? t('workLocation.edit', { name: pick(location.name_ar, location.name_en) }) : t('workLocation.add')}
      description={t('workLocation.formHelp')}
      onClose={onClose}
      {...record.form}
    >
      <TextField form={record} field="name_ar" label={t('workLocation.nameAr')} required lang="ar" dir="rtl" maxLength={200} />
      <TextField form={record} field="name_en" label={t('workLocation.nameEn')} required lang="en" dir="ltr" maxLength={200} />
      <LocationAreaFields record={record} location={location} />
      <OptionalFields summary={t('workLocation.more')} open={Boolean(location?.city ?? location?.code ?? record.error('code') ?? record.error('city'))}>
        <TextField form={record} field="city" label={t('workLocation.city')} maxLength={100} />
        <TextField form={record} field="code" label={t('workLocation.code')} dir="ltr" maxLength={30} />
      </OptionalFields>
    </FormDialog>
  );
}

/** Closing or opening a place again, with what it means for the people there. */
function StatusDialog({
  location,
  onClose,
  onSaved,
}: {
  location: WorkLocation;
  onClose: () => void;
  onSaved: (saved: WorkLocation) => void;
}) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { pick } = useBilingual();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const verb = location.status === 'ACTIVE' ? 'archive' : 'reopen';
  async function submit() {
    setSaving(true);
    setFailure(null);
    const body = toWorkLocation(workLocationValues(location), location.status === 'ACTIVE' ? 'ARCHIVED' : 'ACTIVE');
    const outcome = await callApi(() => jobApi.saveWorkLocation(client, location.id, body));
    setSaving(false);
    if (outcome.ok) onSaved(outcome.data);
    else setFailure(outcome.failure);
    return false;
  }
  return (
    <FormDialog
      title={t(`workLocation.${verb}.title`, { name: pick(location.name_ar, location.name_en) })}
      description={t(`workLocation.${verb}.description`, { n: location.active_employee_count })}
      saving={saving}
      failure={failure}
      hasErrors={false}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t(`workLocation.${verb}.action`)}
    />
  );
}
