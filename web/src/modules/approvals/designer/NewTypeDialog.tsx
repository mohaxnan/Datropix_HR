import { useState } from 'react';
import { Field, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { NAME_MAX, serverFieldErrors } from '../approvalsForms';
import { approvalsApi } from '../approvalsApi';
import {
  CATEGORIES,
  type RequestCategory,
  type RequestTemplate,
  type RequestType,
  TEMPLATES,
} from '../approvalsTypes';
import { FormDialog, usePick } from '../approvalsUi';
import { useApprovalsTranslation } from '../useApprovalsTranslation';
import { DESCRIPTION_MAX } from './formModel';

type Start = 'blank' | 'copy' | 'template';
type Errors = Partial<Record<'name_ar' | 'name_en' | 'source' | 'template' | 'description_ar' | 'description_en', string>>;

/** The category a template starts in (spec 10 §8.4). */
const TEMPLATE_CATEGORY: Record<RequestTemplate, RequestCategory> = {
  GENERAL_HR: 'PEOPLE',
  EXPENSE_CLAIM: 'FINANCE',
  SHIFT_CHANGE: 'TIME',
  TRAINING: 'PEOPLE',
};

/**
 * New request type (spec 10 §2): names, category, start (empty / copy of a type / ready template), a
 * description for employees. The server makes the code (`c_` + 8) and the type starts as a DRAFT.
 */
export function NewTypeDialog({
  types,
  copyFrom,
  onClose,
  onCreated,
}: {
  types: readonly RequestType[];
  copyFrom: RequestType | null;
  onClose: () => void;
  onCreated: (type: RequestType) => void;
}) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const pick = usePick();
  const companyTypes = types.filter((type) => !type.module);
  const [start, setStart] = useState<Start>(copyFrom ? 'copy' : 'blank');
  const [source, setSource] = useState(copyFrom?.id ?? '');
  const [template, setTemplate] = useState<RequestTemplate | ''>('');
  const [values, setValues] = useState({
    name_ar: copyFrom ? t('rd.new.copy_name', { name: copyFrom.name_ar, lng: 'ar' }) : '',
    name_en: copyFrom ? t('rd.new.copy_name', { name: copyFrom.name_en, lng: 'en' }) : '',
    category: (copyFrom?.category ?? 'PEOPLE') as RequestCategory,
    description_ar: copyFrom?.description_ar ?? '',
    description_en: copyFrom?.description_en ?? '',
  });
  const [errors, setErrors] = useState<Errors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  const set = (key: keyof typeof values) => (event: { target: { value: string } }) => {
    const value = event.target.value;
    setValues((prev) => ({ ...prev, [key]: value }));
    if (errors[key as keyof Errors]) setErrors((prev) => ({ ...prev, [key]: undefined }));
  };

  function validate(): Errors {
    const found: Errors = {};
    for (const key of ['name_ar', 'name_en'] as const) {
      const text = values[key].trim();
      if (!text) found[key] = 'approvals:form.required';
      else if (text.length > NAME_MAX) found[key] = 'approvals:form.tooLong';
    }
    for (const key of ['description_ar', 'description_en'] as const) {
      if (values[key].trim().length > DESCRIPTION_MAX) found[key] = 'approvals:form.tooLong';
    }
    if (start === 'copy' && !source) found.source = 'approvals:form.required';
    if (start === 'template' && !template) found.template = 'approvals:form.required';
    return found;
  }

  async function submit(): Promise<boolean> {
    setFailure(null);
    const found = validate();
    setErrors(found);
    if (Object.values(found).some(Boolean)) return true;
    setSaving(true);
    const outcome = await callApi(() =>
      approvalsApi.createRequestType(client, {
        name_ar: values.name_ar.trim(),
        name_en: values.name_en.trim(),
        category: values.category,
        description_ar: values.description_ar.trim() || null,
        description_en: values.description_en.trim() || null,
        copy_from_id: start === 'copy' ? source : null,
        template: start === 'template' && template ? template : null,
      }),
    );
    setSaving(false);
    if (outcome.ok) {
      onCreated(outcome.data);
      return false;
    }
    const server = serverFieldErrors(
      outcome.failure.details,
      ['name_ar', 'name_en', 'description_ar', 'description_en', 'copy_from_id', 'template'] as const,
      { 'name_ar:DUPLICATE': 'approvals:rd.new.duplicate_name', 'name_en:DUPLICATE': 'approvals:rd.new.duplicate_name' },
    );
    const next: Errors = {
      name_ar: server.name_ar,
      name_en: server.name_en,
      description_ar: server.description_ar,
      description_en: server.description_en,
      source: server.copy_from_id,
      template: server.template,
    };
    setErrors(next);
    setFailure(outcome.failure);
    return Object.values(next).some(Boolean);
  }

  const error = (key: keyof Errors) => (errors[key] ? t(errors[key]!) : undefined);
  return (
    <FormDialog
      title={t('rd.new_type')}
      description={t('rd.new.description')}
      saving={saving}
      failure={failure}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('rd.new.create')}
    >
      <Field label={t('types.field.name_ar')} required error={error('name_ar')}>
        {(control) => <Input {...control} name="name_ar" lang="ar" dir="rtl" maxLength={NAME_MAX} value={values.name_ar} onChange={set('name_ar')} />}
      </Field>
      <Field label={t('types.field.name_en')} required error={error('name_en')}>
        {(control) => <Input {...control} name="name_en" lang="en" dir="ltr" maxLength={NAME_MAX} value={values.name_en} onChange={set('name_en')} />}
      </Field>
      <Field label={t('rd.category.label')} hint={t('rd.category.hint')}>
        {(control) => (
          <Select {...control} name="category" value={values.category} onChange={set('category')}>
            {CATEGORIES.map((value) => (
              <option key={value} value={value}>
                {t(`rd.category.${value}`)}
              </option>
            ))}
          </Select>
        )}
      </Field>
      <fieldset className="flex flex-col gap-2">
        <legend className="mb-1 text-sm font-medium">{t('rd.start.label')}</legend>
        {(['blank', 'copy', 'template'] as const).map((value) => (
          <label key={value} className="flex min-h-(--control-height) items-center gap-2 text-sm">
            <input
              type="radio"
              name="start"
              className="size-4 accent-primary"
              checked={start === value}
              disabled={value === 'copy' && companyTypes.length === 0}
              onChange={() => setStart(value)}
            />
            {t(`rd.start.${value}`)}
          </label>
        ))}
      </fieldset>
      {start === 'copy' ? (
        <Field label={t('rd.start.copy_source')} required error={error('source')}>
          {(control) => (
            <Select {...control} name="copy_from" value={source} onChange={(e) => setSource(e.target.value)}>
              <option value="">{t('rd.start.choose_type')}</option>
              {companyTypes.map((type) => (
                <option key={type.id} value={type.id}>
                  {pick(type.name_ar, type.name_en)}
                </option>
              ))}
            </Select>
          )}
        </Field>
      ) : null}
      {start === 'template' ? (
        <Field label={t('rd.start.template_pick')} hint={template ? t(`rd.template.${template}_hint`) : undefined} required error={error('template')}>
          {(control) => (
            <Select
              {...control}
              name="template"
              value={template}
              onChange={(e) => {
                const value = e.target.value as RequestTemplate | '';
                setTemplate(value);
                if (value) {
                  setValues((prev) => ({
                    ...prev,
                    category: TEMPLATE_CATEGORY[value],
                    name_ar: prev.name_ar || t(`rd.template.${value}`, { lng: 'ar' }),
                    name_en: prev.name_en || t(`rd.template.${value}`, { lng: 'en' }),
                  }));
                }
              }}
            >
              <option value="">{t('rd.start.choose_template')}</option>
              {TEMPLATES.map((value) => (
                <option key={value} value={value}>
                  {t(`rd.template.${value}`)}
                </option>
              ))}
            </Select>
          )}
        </Field>
      ) : null}
      <Field label={`${t('rd.description')} — ${t('rd.lang.ar')}`} hint={t('rd.description_hint')} error={error('description_ar')}>
        {(control) => (
          <textarea
            {...control}
            name="description_ar"
            lang="ar"
            dir="rtl"
            rows={2}
            maxLength={DESCRIPTION_MAX}
            className="min-h-16 w-full rounded-input border border-input bg-card px-3 py-2 text-sm outline-none focus-visible:ring-2 focus-visible:ring-ring aria-invalid:border-danger-border"
            value={values.description_ar}
            onChange={set('description_ar')}
          />
        )}
      </Field>
      <Field label={`${t('rd.description')} — ${t('rd.lang.en')}`} error={error('description_en')}>
        {(control) => (
          <textarea
            {...control}
            name="description_en"
            lang="en"
            dir="ltr"
            rows={2}
            maxLength={DESCRIPTION_MAX}
            className="min-h-16 w-full rounded-input border border-input bg-card px-3 py-2 text-sm outline-none focus-visible:ring-2 focus-visible:ring-ring aria-invalid:border-danger-border"
            value={values.description_en}
            onChange={set('description_en')}
          />
        )}
      </Field>
    </FormDialog>
  );
}
