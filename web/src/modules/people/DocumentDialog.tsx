import { useState } from 'react';
import { Field, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import {
  type Calendar,
  DOCUMENT_TYPES,
  type DocumentErrors,
  type DocumentValues,
  documentServerErrors,
  documentValues,
  emptyDocumentValues,
  switchCalendar,
  toDocumentInput,
  validateDocument,
} from './documentForm';
import { FormDialog } from './FormDialog';
import { peopleApi } from './peopleApi';
import type { DocumentType, IdentityDocument } from './peopleTypes';
import { usePeopleTranslation } from './usePeopleTranslation';

/** Add or edit one identity document of an employee (`document` null = add). */
export function DocumentDialog({
  employeeId,
  document,
  onClose,
  onSaved,
}: {
  employeeId: string;
  document: IdentityDocument | null;
  onClose: () => void;
  onSaved: (saved: IdentityDocument) => void;
}) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const [values, setValues] = useState<DocumentValues>(() => (document ? documentValues(document) : emptyDocumentValues()));
  const [errors, setErrors] = useState<DocumentErrors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  function set<K extends keyof DocumentValues>(field: K, value: DocumentValues[K]) {
    setValues((prev) => ({ ...prev, [field]: value }));
    if (field in errors) setErrors((prev) => ({ ...prev, [field]: undefined }));
  }

  async function submit(): Promise<boolean> {
    setFailure(null);
    const found = validateDocument(values);
    setErrors(found);
    if (Object.keys(found).length > 0) return true;
    setSaving(true);
    const body = toDocumentInput(values, document);
    const outcome = await callApi(() =>
      document
        ? peopleApi.updateDocument(client, employeeId, document.id, body)
        : peopleApi.createDocument(client, employeeId, body),
    );
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data);
      return false;
    }
    const fieldErrors = documentServerErrors(outcome.failure.details);
    setErrors(fieldErrors);
    setFailure(outcome.failure);
    return Object.keys(fieldErrors).length > 0;
  }

  const error = (field: keyof DocumentErrors) => (errors[field] ? t(errors[field]!) : undefined);
  const hijri = values.calendar === 'HIJRI';
  const dateField = (field: 'issue_date' | 'expiry_date') => (
    <Field label={t(`docForm.field.${field}`)} hint={hijri ? t('docForm.hint.hijri') : undefined} error={error(field)}>
      {(control) => (
        <Input
          {...control}
          name={field}
          // Hijri dates are typed as text (browsers only have a Gregorian date picker).
          type={hijri ? 'text' : 'date'}
          inputMode={hijri ? 'numeric' : undefined}
          placeholder={hijri ? '1447-09-23' : undefined}
          dir="ltr"
          value={values[field]}
          onChange={(event) => set(field, event.target.value)}
        />
      )}
    </Field>
  );

  return (
    <FormDialog
      title={document ? t('docForm.titleEdit', { type: t(`docType.${document.document_type}`) }) : t('docForm.titleNew')}
      description={t('docForm.description')}
      saving={saving}
      failure={failure}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={onClose}
      onSubmit={submit}
    >
      <Field label={t('docForm.field.document_type')} required error={error('document_type')}>
        {(control) => (
          <Select
            {...control}
            name="document_type"
            value={values.document_type}
            onChange={(event) => set('document_type', event.target.value as DocumentType)}
          >
            {DOCUMENT_TYPES.map((type) => (
              <option key={type} value={type}>
                {t(`docType.${type}`)}
              </option>
            ))}
          </Select>
        )}
      </Field>
      <Field label={t('docForm.field.number')} required error={error('number')}>
        {(control) => (
          <Input
            {...control}
            name="number"
            dir="ltr"
            autoComplete="off"
            value={values.number}
            onChange={(event) => set('number', event.target.value)}
          />
        )}
      </Field>
      <fieldset className="flex flex-col gap-2">
        <legend className="mb-1 text-sm font-medium">{t('docForm.field.calendar')}</legend>
        <div className="flex flex-wrap gap-4">
          {(['GREGORIAN', 'HIJRI'] as const satisfies readonly Calendar[]).map((calendar) => (
            <label key={calendar} className="inline-flex items-center gap-2 text-sm">
              <input
                type="radio"
                name="calendar"
                value={calendar}
                checked={values.calendar === calendar}
                onChange={() => {
                  setValues((prev) => switchCalendar(prev, calendar));
                  setErrors((prev) => ({ ...prev, issue_date: undefined, expiry_date: undefined }));
                }}
                className="size-4 accent-primary"
              />
              {t(`docForm.calendar.${calendar}`)}
            </label>
          ))}
        </div>
      </fieldset>
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
        {dateField('issue_date')}
        {dateField('expiry_date')}
      </div>
      <Field label={t('docForm.field.issue_place')} error={error('issue_place')}>
        {(control) => (
          <Input
            {...control}
            name="issue_place"
            maxLength={100}
            value={values.issue_place}
            onChange={(event) => set('issue_place', event.target.value)}
          />
        )}
      </Field>
    </FormDialog>
  );
}
