import { addDays } from '@datropix/date-utils';
import { useEffect, useState } from 'react';
import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, controlClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { cn } from '@/lib/utils';
import { ChoiceField, TextField } from '../file/fileFields';
import { useRecordForm } from '../file/useRecordForm';
import { FormDialog } from '../FormDialog';
import { peopleApi } from '../peopleApi';
import { PEOPLE_PATHS } from '../paths';
import { useBilingual } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { type EmploymentChange, type EmploymentPlacement, jobApi } from './jobApi';
import {
  MAX_DAYS_AHEAD,
  REASON_MAX,
  changedFields,
  firstOfNextMonth,
  jobChangeValues,
  jobServerErrors,
  toJobChange,
  validateJobChange,
  wholeRefusal,
} from './jobForm';
import type { JobNames } from './useJobNames';

/**
 * "Move him": his present place is filled in, HR changes only what moves, says from which day and why.
 * Today or earlier is done at once; a day ahead waits and can be cancelled.
 */
export function JobChangeDialog({
  employee,
  current,
  names,
  onClose,
  onSaved,
}: {
  employee: { id: string; name: string; hire_date: string };
  current: EmploymentPlacement;
  names: JobNames;
  onClose: () => void;
  onSaved: (saved: EmploymentChange) => void;
}) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const today = useTodayCivilDate();
  const { pick } = useBilingual();
  const record = useRecordForm({
    initial: () => jobChangeValues(current, today),
    validate: (values) => validateJobChange(values, { current, today, hireDate: employee.hire_date }),
    send: (values) => jobApi.createChange(client, employee.id, toJobChange(values, current)),
    refusals: (details, values) => jobServerErrors(details, values, current),
    onSaved,
  });
  const { values, form } = record;
  const refusal = wholeRefusal(form.failure?.details ?? []);
  const changed = new Set(changedFields(values, current).map((change) => change.field));
  const mark = (field: 'ORG_UNIT' | 'POSITION' | 'MANAGER' | 'WORK_LOCATION', before: string | null) =>
    changed.has(field) ? t('job.now', { name: names.name(field, before) }) : undefined;

  // An archived place stays visible only for whoever is still there.
  const locations = names.locations.filter((place) => place.status === 'ACTIVE' || place.id === current.work_location_id);
  const ahead = values.effective_date > today;
  const nextMonth = firstOfNextMonth(today);

  return (
    <FormDialog
      title={t('job.change.title', { name: employee.name })}
      description={t('job.change.description')}
      onClose={onClose}
      {...form}
      failure={refusal ? null : form.failure}
      submitLabel={t(ahead ? 'job.change.schedule' : 'job.change.save')}
    >
      {refusal ? (
        <InlineMessage tone="danger" role="alert">
          {t(refusal)}
        </InlineMessage>
      ) : null}
      <ChoiceField
        form={record}
        field="org_unit_id"
        label={t('job.field.ORG_UNIT')}
        hint={mark('ORG_UNIT', current.org_unit_id)}
        emptyLabel={t('job.none')}
        options={names.lookups.units.map((unit) => ({ value: unit.id, label: pick(unit.name_ar, unit.name_en) }))}
      />
      <ChoiceField
        form={record}
        field="position_id"
        label={t('job.field.POSITION')}
        hint={mark('POSITION', current.position_id)}
        emptyLabel={t('job.none')}
        options={names.lookups.positions.map((position) => ({ value: position.id, label: pick(position.title_ar, position.title_en) }))}
      />
      <ManagerField
        record={record}
        employeeId={employee.id}
        current={current.manager_id ? { id: current.manager_id, name: names.name('MANAGER', current.manager_id) } : null}
        hint={mark('MANAGER', current.manager_id)}
      />
      {names.locationsState.status === 'ready' && locations.length === 0 ? (
        <p className="text-sm text-muted-foreground">
          {t('job.change.noLocations')}{' '}
          <Link
            href={PEOPLE_PATHS.workLocations}
            className="rounded-input text-primary underline-offset-2 outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring"
          >
            {t('workLocation.title')}
          </Link>
        </p>
      ) : (
        <ChoiceField
          form={record}
          field="work_location_id"
          label={t('job.field.WORK_LOCATION')}
          hint={mark('WORK_LOCATION', current.work_location_id)}
          emptyLabel={t('job.none')}
          options={locations.map((place) => ({ value: place.id, label: pick(place.name_ar, place.name_en) }))}
        />
      )}
      <div className="flex flex-col gap-2">
        <TextField
          form={record}
          field="effective_date"
          label={t('job.change.date')}
          required
          type="date"
          dir="ltr"
          min={employee.hire_date}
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
          <Button type="button" variant="outline" size="sm" onClick={() => record.set('effective_date', nextMonth)}>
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
      <p className="text-xs text-muted-foreground">{t('job.change.notes')}</p>
    </FormDialog>
  );
}

const SEARCH_DELAY_MS = 300;

/** The active employees; a company with more than one page of them gets a search box above the list. */
function ManagerField({
  record,
  employeeId,
  current,
  hint,
}: {
  record: Parameters<typeof ChoiceField<'manager_id'>>[0]['form'];
  employeeId: string;
  current: { id: string; name: string } | null;
  hint?: string;
}) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { pick } = useBilingual();
  const [typed, setTyped] = useState('');
  const [query, setQuery] = useState('');
  const [manyPeople, setManyPeople] = useState(false);
  const [picked, setPicked] = useState(current);
  const { state } = useApiLoad(
    () => peopleApi.listEmployees(client, { status: 'ACTIVE', limit: 200, q: query || undefined }),
    [client, query],
  );
  const truncated = state.status === 'ready' && state.data.page.has_more;
  if (truncated && !manyPeople) setManyPeople(true);
  useEffect(() => {
    const timer = window.setTimeout(() => setQuery(typed.trim()), SEARCH_DELAY_MS);
    return () => window.clearTimeout(timer);
  }, [typed]);

  const options = (state.status === 'ready' ? state.data.items : [])
    .filter((person) => person.id !== employeeId)
    .map((person) => ({ value: person.id, label: `${pick(person.full_name_ar, person.full_name_en)} (${person.employee_code})` }));
  // The chosen one stays in the list when a search does not find him.
  for (const kept of [picked, current]) {
    if (kept && !options.some((option) => option.value === kept.id)) options.unshift({ value: kept.id, label: kept.name });
  }
  const form = {
    ...record,
    set: (field: 'manager_id', value: never) => {
      const option = options.find((candidate) => candidate.value === value);
      setPicked(option ? { id: option.value, name: option.label } : null);
      record.set(field, value);
    },
  };
  return (
    <div className="flex flex-col gap-2">
      {manyPeople ? (
        <Field label={t('job.change.findManager')} hint={truncated ? t('job.change.tooMany') : undefined}>
          {(control) => (
            <Input {...control} type="search" autoComplete="off" value={typed} onChange={(event) => setTyped(event.target.value)} />
          )}
        </Field>
      ) : null}
      <ChoiceField form={form} field="manager_id" label={t('job.field.MANAGER')} hint={hint} emptyLabel={t('job.none')} options={options} />
    </div>
  );
}
