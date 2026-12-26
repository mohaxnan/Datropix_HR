import { MapIcon, PlusIcon } from 'lucide-react';
import { useState } from 'react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { OptionalFields, TextField } from '../file/fileFields';
import { useRecordForm } from '../file/useRecordForm';
import { FormDialog } from '../FormDialog';
import { ManagerSelect } from '../ManagerSelect';
import { nationalityName } from '../nationalities';
import { PEOPLE_PATHS } from '../paths';
import { Ltr, useBilingual } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { areaServerErrors, areaValues, toAreaInput, validateArea } from './areasModel';
import { CatalogueCard, DeleteDialog, LimitedNote, SwitchDialog, useCatalogueWrite } from './CatalogueParts';
import { type Area, cataloguesApi } from './cataloguesApi';
import { CountrySelect } from './CountrySelect';

type Editing = { kind: 'form'; area: Area | null } | { kind: 'switch'; area: Area } | { kind: 'delete'; area: Area } | null;

/**
 * `/people/areas` — the company's areas above its work locations (T-0249 S2): a name, a country and an area
 * manager. A work location is put in an area from its own form; an area with places is switched off, never deleted.
 */
export function AreasPage() {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { state, reload } = useApiLoad(() => cataloguesApi.listAreas(client), [client]);
  const [editing, setEditing] = useState<Editing>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const limited = state.status === 'ready' ? state.data.limited : null;
  const mayWrite = useCatalogueWrite(limited);
  const done = (message: string) => {
    setEditing(null);
    setNotice(message);
    reload();
  };
  const add = (
    <Button onClick={() => setEditing({ kind: 'form', area: null })}>
      <PlusIcon aria-hidden="true" />
      {t('area.add')}
    </Button>
  );
  const empty = state.status === 'ready' && state.data.items.length === 0;
  return (
    <>
      <PageHeader title={t('area.title')} subtitle={t('area.subtitle')} actions={mayWrite && !empty ? add : null} />
      <div role="status" aria-live="polite">
        {notice ? (
          <InlineMessage tone="success" className="mb-4">
            {notice}
          </InlineMessage>
        ) : null}
      </div>
      {limited ? <LimitedNote /> : null}
      {state.status === 'loading' ? (
        <LoadingState lines={4} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} />
      ) : empty ? (
        <EmptyState icon={MapIcon} title={t('area.emptyTitle')} description={t('area.empty')} action={mayWrite ? add : null} />
      ) : (
        <>
          <ul aria-label={t('area.title')} className="grid grid-cols-1 gap-3 lg:grid-cols-2">
            {state.data.items.map((area) => (
              <CatalogueCard
                key={area.id}
                item={area}
                details={<AreaDetails area={area} limited={state.data.limited} />}
                mayWrite={mayWrite}
                onEdit={() => setEditing({ kind: 'form', area })}
                onSwitch={() => setEditing({ kind: 'switch', area })}
                onDelete={() => setEditing({ kind: 'delete', area })}
              />
            ))}
          </ul>
          <p className="mt-4 text-sm text-muted-foreground">
            {t('area.placesHow')}{' '}
            <Link
              href={PEOPLE_PATHS.workLocations}
              className="rounded-input font-medium text-foreground underline underline-offset-2 outline-none focus-visible:ring-2 focus-visible:ring-ring"
            >
              {t('area.placesLink')}
            </Link>
          </p>
        </>
      )}
      {editing?.kind === 'form' ? (
        <AreaDialog area={editing.area} onClose={() => setEditing(null)} onSaved={() => done(t('area.saved'))} />
      ) : editing?.kind === 'switch' ? (
        <SwitchDialog
          item={editing.area}
          texts={{ keep: t('area.switchOffKeep', { n: editing.area.work_location_count }), on: t('area.switchOnGives') }}
          send={() => cataloguesApi.saveArea(client, editing.area.id, toAreaInput(areaValues(editing.area), !editing.area.active))}
          onClose={() => setEditing(null)}
          onSaved={(saved) => done(t(saved.active ? 'catalogue.switchOn.done' : 'area.switchOffDone'))}
        />
      ) : editing?.kind === 'delete' ? (
        <DeleteDialog
          item={editing.area}
          texts={{ description: t('area.deleteDescription'), inUse: t('area.IN_USE'), inUseOff: t('area.IN_USE_OFF') }}
          remove={(id) => cataloguesApi.deleteArea(client, id)}
          onClose={() => setEditing(null)}
          onDeleted={() => done(t('catalogue.delete.done'))}
          onSwitchOff={() => setEditing({ kind: 'switch', area: editing.area })}
        />
      ) : null}
    </>
  );
}

/** Country, work locations and area manager; for a reader of only some employees a missing manager may be one he cannot read. */
function AreaDetails({ area, limited }: { area: Area; limited: boolean }) {
  const { t } = usePeopleTranslation();
  const { pick, locale } = useBilingual();
  return (
    <>
      <span>
        {t('area.country')}: <bdi className="font-medium">{nationalityName(area.country, locale)}</bdi>
      </span>
      <span>{t('area.places', { n: area.work_location_count })}</span>
      {area.manager ? (
        <span>
          {t('area.manager')}: <bdi className="font-medium">{pick(area.manager.full_name_ar, area.manager.full_name_en)}</bdi>
          {' · '}
          <Ltr>{area.manager.employee_code}</Ltr>
        </span>
      ) : (
        <span className="text-muted-foreground">{t(limited ? 'area.managerUnknown' : 'area.noManager')}</span>
      )}
    </>
  );
}

function AreaDialog({ area, onClose, onSaved }: { area: Area | null; onClose: () => void; onSaved: (saved: Area) => void }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { pick } = useBilingual();
  const record = useRecordForm({
    initial: () => areaValues(area),
    validate: validateArea,
    send: (values) => cataloguesApi.saveArea(client, area?.id ?? null, toAreaInput(values, area?.active ?? true)),
    refusals: (details) => areaServerErrors(details),
    onSaved,
  });
  return (
    <FormDialog
      title={area ? t('area.edit', { name: pick(area.name_ar, area.name_en) }) : t('area.add')}
      description={t('area.formHelp')}
      onClose={onClose}
      {...record.form}
    >
      <TextField form={record} field="name_ar" label={t('catalogue.nameAr')} required lang="ar" dir="rtl" maxLength={200} />
      <TextField form={record} field="name_en" label={t('catalogue.nameEn')} required lang="en" dir="ltr" maxLength={200} />
      <Field label={t('area.country')} required error={record.error('country')}>
        {(control) => (
          <CountrySelect {...control} name="country" value={record.values.country} onChange={({ target }) => record.set('country', target.value)} />
        )}
      </Field>
      <ManagerSelect
        label={t('area.manager')}
        emptyLabel={t('area.noManager')}
        name="manager_employee_id"
        value={record.values.manager_employee_id}
        error={record.error('manager_employee_id')}
        onChange={(id) => record.set('manager_employee_id', id)}
      />
      <OptionalFields summary={t('catalogue.more')} open={Boolean(area?.code ?? record.error('code'))}>
        <TextField form={record} field="code" label={t('catalogue.code')} hint={t('catalogue.codeHint')} dir="ltr" maxLength={30} />
      </OptionalFields>
    </FormDialog>
  );
}
