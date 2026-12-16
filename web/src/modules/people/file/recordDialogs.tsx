import { useId, useState } from 'react';
import { Field, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type ClientResult, callApi } from '@/lib/apiResult';
import { useTodayCivilDate } from '@/lib/date';
import { type Calendar, switchCalendar } from '../documentForm';
import { FormDialog } from '../FormDialog';
import { NationalitySelect } from '../NationalitySelect';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { type Dependant, type DependantPurpose, type EmergencyContact, type Qualification, fileApi } from './fileApi';
import { ChoiceField, OptionalFields, TextField } from './fileFields';
import {
  DEPENDANT_PURPOSES,
  DEPENDANT_RELATIONSHIPS,
  EMERGENCY_RELATIONSHIPS,
  QUALIFICATION_LEVELS,
  canExpire,
  dependantValues,
  emergencyValues,
  qualificationValues,
  toDependant,
  toEmergency,
  toQualification,
  validateDependant,
  validateEmergency,
  validateQualification,
} from './fileForms';
import { useRecordForm } from './useRecordForm';

interface RecordDialogProps<T> {
  employeeId: string;
  /** null = add a new one. */
  record: T | null;
  onClose: () => void;
  onSaved: (saved: T) => void;
}

export function EmergencyDialog({
  employeeId,
  record: existing,
  others,
  onClose,
  onSaved,
}: RecordDialogProps<EmergencyContact> & { others: readonly EmergencyContact[] }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const record = useRecordForm({
    initial: () => emergencyValues(existing, others),
    validate: validateEmergency,
    send: (values) => fileApi.saveEmergency(client, employeeId, existing?.id ?? null, toEmergency(values)),
    onSaved,
  });
  return (
    <FormDialog
      title={existing ? t('file.emergency.edit', { name: existing.name }) : t('file.emergency.add')}
      description={t('file.emergency.description')}
      onClose={onClose}
      {...record.form}
    >
      <TextField form={record} field="name" label={t('file.person.name')} required maxLength={200} />
      <ChoiceField
        form={record}
        field="relationship"
        label={t('file.emergency.relationship')}
        required
        options={EMERGENCY_RELATIONSHIPS.map((value) => ({ value, label: t(`file.emergencyRelationship.${value}`) }))}
      />
      <TextField form={record} field="phone" label={t('file.person.phone')} required type="tel" dir="ltr" hint={t('file.person.phoneHint')} />
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
        <TextField form={record} field="second_phone" label={t('file.person.secondPhone')} type="tel" dir="ltr" />
        <ChoiceField
          form={record}
          field="call_order"
          label={t('file.emergency.order')}
          withoutEmpty
          options={['1', '2', '3', '4', '5'].map((value) => ({ value, label: t(`file.emergency.orderOption.${value}`) }))}
        />
      </div>
    </FormDialog>
  );
}

export function DependantDialog({ employeeId, record: existing, onClose, onSaved }: RecordDialogProps<Dependant>) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const purposeId = useId();
  const record = useRecordForm({
    initial: () => dependantValues(existing),
    validate: (values) => validateDependant(values, today),
    send: (values) => fileApi.saveDependant(client, employeeId, existing?.id ?? null, toDependant(values)),
    onSaved,
  });
  const { values } = record;
  const hijri = values.calendar === 'HIJRI';
  const purposeError = record.error('purposes');
  const toggle = (purpose: DependantPurpose, on: boolean) =>
    record.set('purposes', on ? [...values.purposes, purpose] : values.purposes.filter((other) => other !== purpose));
  const changeCalendar = (calendar: Calendar) => {
    // The document form already converts a typed date between the calendars.
    const { issue_date } = switchCalendar(
      { document_type: 'OTHER', number: '', issue_place: '', expiry_date: '', issue_date: values.birth_date, calendar: values.calendar },
      calendar,
    );
    record.setValues((previous) => ({ ...previous, calendar, birth_date: issue_date }));
  };
  return (
    <FormDialog
      title={existing ? t('file.family.edit', { name: existing.name }) : t('file.family.add')}
      onClose={onClose}
      {...record.form}
    >
      <TextField form={record} field="name" label={t('file.person.name')} required maxLength={200} />
      <ChoiceField
        form={record}
        field="relationship"
        label={t('file.family.relationship')}
        required
        options={DEPENDANT_RELATIONSHIPS.map((value) => ({ value, label: t(`file.dependantRelationship.${value}`) }))}
      />
      <fieldset className="flex flex-col gap-2" aria-describedby={`${purposeId}-hint${purposeError ? ` ${purposeId}-error` : ''}`}>
        <legend className="mb-1 text-sm font-medium">
          {t('file.family.purpose')}
          <span aria-hidden="true" className="text-danger-fg">
            {' '}*
          </span>
        </legend>
        {DEPENDANT_PURPOSES.map((purpose) => (
          <label key={purpose} className="inline-flex items-center gap-2 text-sm">
            <input
              type="checkbox"
              name="purposes"
              checked={values.purposes.includes(purpose)}
              aria-invalid={purposeError ? true : undefined}
              onChange={(event) => toggle(purpose, event.target.checked)}
              className="size-4 accent-primary"
            />
            {t(`file.purpose.${purpose}`)}
          </label>
        ))}
        <p id={`${purposeId}-hint`} className="text-xs text-muted-foreground">
          {t('file.family.purposeHint')}
        </p>
        {purposeError ? (
          <p id={`${purposeId}-error`} className="text-xs font-medium text-danger-fg">
            {purposeError}
          </p>
        ) : null}
      </fieldset>
      <OptionalFields
        summary={t('file.family.more')}
        open={Boolean(existing?.birth_date ?? existing?.identity_number ?? record.error('birth_date') ?? record.error('identity_number'))}
      >
        <TextField
          form={record}
          field="birth_date"
          label={t('file.family.birthDate')}
          hint={hijri ? t('docForm.hint.hijri') : undefined}
          type={hijri ? 'text' : 'date'}
          inputMode={hijri ? 'numeric' : undefined}
          placeholder={hijri ? '1440-09-23' : undefined}
          dir="ltr"
        />
        <Field label={t('file.family.calendar')}>
          {(control) => (
            <Select
              {...control}
              name="calendar"
              value={values.calendar}
              onChange={(event) => changeCalendar(event.target.value as Calendar)}
            >
              <option value="GREGORIAN">{t('docForm.calendar.GREGORIAN')}</option>
              <option value="HIJRI">{t('docForm.calendar.HIJRI')}</option>
            </Select>
          )}
        </Field>
        <TextField form={record} field="identity_number" label={t('file.family.identity')} dir="ltr" maxLength={30} />
      </OptionalFields>
    </FormDialog>
  );
}

export function QualificationDialog({ employeeId, record: existing, onClose, onSaved }: RecordDialogProps<Qualification>) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const record = useRecordForm({
    initial: () => qualificationValues(existing),
    validate: (values) => validateQualification(values, today),
    send: (values) => fileApi.saveQualification(client, employeeId, existing?.id ?? null, toQualification(values)),
    onSaved,
  });
  return (
    <FormDialog
      title={existing ? t('file.qualification.edit', { name: existing.subject }) : t('file.qualification.add')}
      onClose={onClose}
      {...record.form}
    >
      <ChoiceField
        form={record}
        field="level"
        label={t('file.qualification.level')}
        required
        options={QUALIFICATION_LEVELS.map((value) => ({ value, label: t(`file.level.${value}`) }))}
      />
      <TextField
        form={record}
        field="subject"
        label={t('file.qualification.subject')}
        hint={t('file.qualification.subjectHint')}
        required
        maxLength={200}
      />
      {canExpire(record.values.level) ? (
        <TextField form={record} field="expires_on" label={t('file.qualification.expires')} hint={t('file.qualification.expiresHint')} type="date" dir="ltr" />
      ) : null}
      <OptionalFields
        summary={t('file.qualification.more')}
        open={Boolean(
          existing?.institution ?? existing?.country ?? existing?.obtained_on ?? record.error('institution') ?? record.error('obtained_on'),
        )}
      >
        <TextField form={record} field="institution" label={t('file.qualification.institution')} maxLength={200} />
        <Field label={t('file.qualification.country')} error={record.error('country')}>
          {(control) => (
            <NationalitySelect
              {...control}
              name="country"
              value={record.values.country}
              onChange={(event) => record.set('country', event.target.value)}
            />
          )}
        </Field>
        <TextField form={record} field="obtained_on" label={t('file.qualification.obtained')} type="date" dir="ltr" max={today} />
      </OptionalFields>
    </FormDialog>
  );
}

/** Asks once before something is removed from the file for good. */
export function DeleteRecordDialog({
  title,
  description,
  remove,
  onClose,
  onDeleted,
}: {
  title: string;
  description: string;
  remove: () => Promise<ClientResult<true>>;
  onClose: () => void;
  onDeleted: () => void;
}) {
  const { t } = usePeopleTranslation();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  async function submit() {
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(remove);
    setSaving(false);
    if (outcome.ok) onDeleted();
    else setFailure(outcome.failure);
    return false;
  }
  return (
    <FormDialog
      title={title}
      description={description}
      saving={saving}
      failure={failure}
      hasErrors={false}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('docForm.delete')}
      submitVariant="destructive"
    />
  );
}
