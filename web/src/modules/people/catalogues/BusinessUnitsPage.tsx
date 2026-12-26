import { Building2Icon, PlusIcon } from 'lucide-react';
import { useState } from 'react';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { OptionalFields, TextField } from '../file/fileFields';
import { useRecordForm } from '../file/useRecordForm';
import { FormDialog } from '../FormDialog';
import { ManagerSelect } from '../ManagerSelect';
import { Ltr, useBilingual } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { CatalogueCard, DeleteDialog, LimitedNote, SwitchDialog, useCatalogueWrite } from './CatalogueParts';
import { type BusinessUnit, cataloguesApi } from './cataloguesApi';
import { catalogueServerErrors, toUnitInput, unitValues, validateUnit } from './cataloguesModel';

type Editing =
  | { kind: 'form'; unit: BusinessUnit | null }
  | { kind: 'switch'; unit: BusinessUnit }
  | { kind: 'delete'; unit: BusinessUnit }
  | null;

/** `/people/business-units` — the company's own business units (T-0249 S1): one in use is switched off, never deleted. */
export function BusinessUnitsPage() {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { state, reload } = useApiLoad(() => cataloguesApi.listBusinessUnits(client), [client]);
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
    <Button onClick={() => setEditing({ kind: 'form', unit: null })}>
      <PlusIcon aria-hidden="true" />
      {t('catalogue.unit.add')}
    </Button>
  );
  const empty = state.status === 'ready' && state.data.items.length === 0;
  return (
    <>
      <PageHeader title={t('catalogue.unit.title')} subtitle={t('catalogue.unit.subtitle')} actions={mayWrite && !empty ? add : null} />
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
        <EmptyState icon={Building2Icon} title={t('catalogue.unit.emptyTitle')} description={t('catalogue.unit.empty')} action={mayWrite ? add : null} />
      ) : (
        <ul aria-label={t('catalogue.unit.title')} className="grid grid-cols-1 gap-3 lg:grid-cols-2">
          {state.data.items.map((unit) => (
            <CatalogueCard
              key={unit.id}
              item={unit}
              details={<ManagerLine unit={unit} limited={state.data.limited} />}
              mayWrite={mayWrite}
              onEdit={() => setEditing({ kind: 'form', unit })}
              onSwitch={() => setEditing({ kind: 'switch', unit })}
              onDelete={() => setEditing({ kind: 'delete', unit })}
            />
          ))}
        </ul>
      )}
      {editing?.kind === 'form' ? (
        <UnitDialog unit={editing.unit} onClose={() => setEditing(null)} onSaved={() => done(t('catalogue.unit.saved'))} />
      ) : editing?.kind === 'switch' ? (
        <SwitchDialog
          kind="BUSINESS_UNIT"
          item={editing.unit}
          send={() => cataloguesApi.saveBusinessUnit(client, editing.unit.id, toUnitInput(unitValues(editing.unit), !editing.unit.active))}
          onClose={() => setEditing(null)}
          onSaved={(saved) => done(t(saved.active ? 'catalogue.switchOn.done' : 'catalogue.switchOff.done'))}
        />
      ) : editing?.kind === 'delete' ? (
        <DeleteDialog
          item={editing.unit}
          remove={(id) => cataloguesApi.deleteBusinessUnit(client, id)}
          onClose={() => setEditing(null)}
          onDeleted={() => done(t('catalogue.delete.done'))}
          onSwitchOff={() => setEditing({ kind: 'switch', unit: editing.unit })}
        />
      ) : null}
    </>
  );
}

/** The unit's manager; for a reader of only some employees a missing name may be one he cannot read. */
function ManagerLine({ unit, limited }: { unit: BusinessUnit; limited: boolean }) {
  const { t } = usePeopleTranslation();
  const { pick } = useBilingual();
  if (!unit.manager) return <span className="text-muted-foreground">{t(limited ? 'catalogue.unit.managerUnknown' : 'catalogue.unit.noManager')}</span>;
  return (
    <span>
      {t('catalogue.unit.manager')}: <bdi className="font-medium">{pick(unit.manager.full_name_ar, unit.manager.full_name_en)}</bdi>
      {' · '}
      <Ltr>{unit.manager.employee_code}</Ltr>
    </span>
  );
}

function UnitDialog({ unit, onClose, onSaved }: { unit: BusinessUnit | null; onClose: () => void; onSaved: (saved: BusinessUnit) => void }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { pick } = useBilingual();
  const record = useRecordForm({
    initial: () => unitValues(unit),
    validate: validateUnit,
    send: (values) => cataloguesApi.saveBusinessUnit(client, unit?.id ?? null, toUnitInput(values, unit?.active ?? true)),
    refusals: (details) => catalogueServerErrors(details),
    onSaved,
  });
  return (
    <FormDialog
      title={unit ? t('catalogue.unit.edit', { name: pick(unit.name_ar, unit.name_en) }) : t('catalogue.unit.add')}
      description={t('catalogue.unit.formHelp')}
      onClose={onClose}
      {...record.form}
    >
      <TextField form={record} field="name_ar" label={t('catalogue.nameAr')} required lang="ar" dir="rtl" maxLength={200} />
      <TextField form={record} field="name_en" label={t('catalogue.nameEn')} required lang="en" dir="ltr" maxLength={200} />
      <ManagerSelect
        label={t('catalogue.unit.manager')}
        emptyLabel={t('catalogue.unit.noManager')}
        name="manager_employee_id"
        value={record.values.manager_employee_id}
        error={record.error('manager_employee_id')}
        onChange={(id) => record.set('manager_employee_id', id)}
      />
      <OptionalFields summary={t('catalogue.more')} open={Boolean(unit?.code ?? record.error('code'))}>
        <TextField form={record} field="code" label={t('catalogue.code')} hint={t('catalogue.codeHint')} dir="ltr" maxLength={30} />
      </OptionalFields>
    </FormDialog>
  );
}
