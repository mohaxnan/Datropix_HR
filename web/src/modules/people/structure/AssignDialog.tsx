import { addDays } from '@datropix/date-utils';
import { useRef } from 'react';
import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, controlClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { cn } from '@/lib/utils';
import { ChoiceField, TextField } from '../file/fileFields';
import { useRecordForm } from '../file/useRecordForm';
import { useCatalogues } from '../catalogues/useCatalogues';
import { FormDialog } from '../FormDialog';
import { type EmploymentField, jobApi } from '../job/jobApi';
import { MAX_DAYS_AHEAD, REASON_MAX, firstOfNextMonth } from '../job/jobForm';
import { ManagerSelect } from '../ManagerSelect';
import { PEOPLE_PATHS } from '../paths';
import { useBilingual } from '../peopleUi';
import { usePeopleLookups } from '../usePeopleLookups';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { type StructureAssignInput, type StructureAssignResult, structureApi } from './structureApi';
import { assignServerErrors, assignValues, chosenRefusal, toAssignInput, validateAssign } from './structureModel';

/** How many chosen names the dialog lists before "and N more". */
const NAMES_SHOWN = 5;

/**
 * The same value for the chosen employees, from a day, with a reason: each one gets his own dated change,
 * as on his file. Today or earlier is done at once; a later day waits.
 */
export function AssignDialog({
  field,
  employees,
  onClose,
  onDone,
}: {
  field: EmploymentField;
  employees: ReadonlyArray<{ id: string; name: string }>;
  onClose: () => void;
  onDone: (result: StructureAssignResult, input: StructureAssignInput) => void;
}) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const today = useTodayCivilDate();
  const ids = employees.map((employee) => employee.id);
  // What was sent: the answer is read against it (a manager who would be his own manager).
  const sent = useRef<StructureAssignInput | null>(null);
  const record = useRecordForm({
    initial: () => assignValues(today),
    validate: (values) => validateAssign(values, today),
    send: (values) => {
      sent.current = toAssignInput(values, field, ids);
      return structureApi.assign(client, sent.current);
    },
    refusals: (details) => assignServerErrors(details),
    onSaved: (result: StructureAssignResult) => {
      if (sent.current) onDone(result, sent.current);
    },
  });
  const { values, form } = record;
  const refusal = chosenRefusal(form.failure?.details ?? []);
  const ahead = values.effective_date > today;
  const fieldName = t(`job.field.${field}`);
  const one = employees.length === 1 ? employees[0] : undefined;
  const more = employees.length - NAMES_SHOWN;

  return (
    <FormDialog
      title={one ? t('structure.assign.titleOne', { field: fieldName, name: one.name }) : t('structure.assign.title', { field: fieldName })}
      description={t('structure.assign.description')}
      onClose={onClose}
      {...form}
      failure={refusal ? null : form.failure}
      submitLabel={t(ahead ? 'job.change.schedule' : 'structure.assign.save')}
    >
      {refusal ? (
        <InlineMessage tone="danger" role="alert">
          {t(refusal)}
        </InlineMessage>
      ) : null}
      {one ? null : (
        <div className="text-sm">
          <p className="font-medium">{t('structure.chosenCount', { n: employees.length })}</p>
          <ul className="mt-1 flex flex-wrap gap-1" aria-label={t('structure.assign.chosenList')}>
            {employees.slice(0, NAMES_SHOWN).map((employee) => (
              <li key={employee.id} className="rounded-input bg-muted px-2 py-0.5">
                {employee.name}
              </li>
            ))}
            {more > 0 ? <li className="px-2 py-0.5 text-muted-foreground">{t('structure.assign.more', { n: more })}</li> : null}
          </ul>
        </div>
      )}
      <ValueField field={field} record={record} />
      <div className="flex flex-col gap-2">
        <TextField
          form={record}
          field="effective_date"
          label={t('job.change.date')}
          required
          type="date"
          dir="ltr"
          max={addDays(today, MAX_DAYS_AHEAD)}
          hint={
            values.effective_date
              ? ahead
                ? t('job.change.waits', { date: dates.civil(values.effective_date) })
                : t('job.change.atOnce')
              : undefined
          }
        />
        <div className="flex flex-wrap gap-2">
          <Button type="button" variant="outline" size="sm" onClick={() => record.set('effective_date', today)}>
            {t('job.change.today')}
          </Button>
          <Button type="button" variant="outline" size="sm" onClick={() => record.set('effective_date', firstOfNextMonth(today))}>
            {t('job.change.nextMonth')}
          </Button>
        </div>
      </div>
      <Field label={t('job.reason')} required hint={t('job.change.reasonHint')} error={record.error('reason')}>
        {(control) => (
          <textarea
            {...control}
            name="reason"
            rows={2}
            maxLength={REASON_MAX}
            className={cn(controlClasses, 'h-auto py-2')}
            value={values.reason}
            onChange={(event) => record.set('reason', event.target.value)}
          />
        )}
      </Field>
      <p className="text-xs text-muted-foreground">{t('structure.assign.notes')}</p>
    </FormDialog>
  );
}

type AssignRecord = Parameters<typeof ChoiceField<'value'>>[0]['form'];

/** The value to give: a department, a position, a manager (searched by name) or an open work location. */
function ValueField({ field, record }: { field: EmploymentField; record: AssignRecord }) {
  const { t } = usePeopleTranslation();
  const { pick } = useBilingual();
  const lookups = usePeopleLookups();
  const label = t(`job.field.${field}`);
  if (field === 'MANAGER') {
    return (
      <ManagerSelect
        label={label}
        emptyLabel={t('structure.assign.choose')}
        name="value"
        value={String(record.values.value ?? '')}
        error={record.error('value')}
        onChange={(id) => record.set('value', id as never)}
      />
    );
  }
  if (field === 'WORK_LOCATION') return <LocationField record={record} label={label} />;
  if (field === 'BUSINESS_UNIT' || field === 'GRADE') return <CatalogueValueField kind={field} record={record} label={label} />;
  const options =
    field === 'ORG_UNIT'
      ? lookups.units.map((unit) => ({ value: unit.id, label: pick(unit.name_ar, unit.name_en) }))
      : lookups.positions.map((position) => ({ value: position.id, label: pick(position.title_ar, position.title_en) }));
  return <ChoiceField form={record} field="value" label={label} required emptyLabel={t('structure.assign.choose')} options={options} />;
}

/** A business unit or a grade (T-0249 S1): only the switched-on values take anybody new. */
function CatalogueValueField({ kind, record, label }: { kind: 'BUSINESS_UNIT' | 'GRADE'; record: AssignRecord; label: string }) {
  const { t } = usePeopleTranslation();
  const { pick } = useBilingual();
  const catalogues = useCatalogues();
  const offered = catalogues.listOf(kind).filter((value) => value.active);
  return (
    <ChoiceField
      form={record}
      field="value"
      label={label}
      required
      emptyLabel={t('structure.assign.choose')}
      options={offered.map((value) => ({ value: value.id, label: pick(value.name_ar, value.name_en) }))}
    />
  );
}

function LocationField({ record, label }: { record: AssignRecord; label: string }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { pick } = useBilingual();
  const { state } = useApiLoad(() => jobApi.listWorkLocations(client), [client]);
  // A closed place takes nobody new: only the open ones are offered.
  const open = state.status === 'ready' ? state.data.items.filter((place) => place.status === 'ACTIVE') : [];
  if (state.status === 'ready' && open.length === 0) {
    return (
      <p className="text-sm text-muted-foreground">
        {t('job.change.noLocations')}{' '}
        <Link
          href={PEOPLE_PATHS.workLocations}
          className="rounded-input text-primary underline-offset-2 outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring"
        >
          {t('workLocation.title')}
        </Link>
      </p>
    );
  }
  return (
    <ChoiceField
      form={record}
      field="value"
      label={label}
      required
      hint={state.status === 'failed' ? t('structure.assign.locationsFailed') : undefined}
      emptyLabel={t('structure.assign.choose')}
      options={open.map((place) => ({ value: place.id, label: pick(place.name_ar, place.name_en) }))}
    />
  );
}
