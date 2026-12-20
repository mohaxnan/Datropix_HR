import { LockIcon, PlusIcon, Trash2Icon } from 'lucide-react';
import { useState } from 'react';
import { Button } from '@/components/ui/button';
import { Field, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { usePermissions } from '@/lib/permissions';
import { CheckboxField } from '@/modules/approvals/approvalsUi';
import { FormDialog } from '../FormDialog';
import { useBilingual } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { fieldsApi } from './fieldsApi';
import {
  type CustomField,
  FIELD_CATEGORIES,
  FIELD_TYPES,
  type FieldFormErrors,
  type FieldFormValues,
  OPTIONS_MAX,
  fieldFormValues,
  fieldRefusals,
  hasFieldErrors,
  isChoiceType,
  mayDefine,
  newOption,
  toFieldInput,
  toFieldUpdate,
  validateField,
  withType,
} from './fieldsModel';

/**
 * Adding a field, or changing one. Type and kind of data are chosen once: when editing they are shown
 * with the reason they stay as they are. A choice keeps the server's id, so a renamed choice keeps its holders.
 */
export function FieldDialog({
  field,
  others,
  onClose,
  onSaved,
  onStale,
}: {
  field: CustomField | null;
  /** The company's other fields (for the unique names). */
  others: readonly CustomField[];
  onClose: () => void;
  onSaved: (saved: CustomField) => void;
  onStale: () => void;
}) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const { pick } = useBilingual();
  const mayPersonal = mayDefine('PERSONAL', can);
  const [values, setValues] = useState<FieldFormValues>(() => fieldFormValues(field));
  const [errors, setErrors] = useState<FieldFormErrors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const choice = isChoiceType(values.field_type);

  function change(next: Partial<FieldFormValues>) {
    setValues((previous) => ({ ...previous, ...next }));
    setErrors({});
  }
  function changeOption(key: string, part: 'label_ar' | 'label_en', text: string) {
    change({ options: values.options.map((option) => (option.key === key ? { ...option, [part]: text } : option)) });
  }

  async function submit(): Promise<boolean> {
    setFailure(null);
    const found = validateField(values, others);
    setErrors(found);
    if (hasFieldErrors(found)) return true;
    setSaving(true);
    const outcome = await callApi(() =>
      field ? fieldsApi.update(client, field.id, toFieldUpdate(values, field)) : fieldsApi.create(client, toFieldInput(values)),
    );
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data);
      return false;
    }
    if (outcome.failure.details.some((detail) => detail.code === 'STALE_VERSION')) {
      onStale();
      return false;
    }
    const refused = fieldRefusals(outcome.failure.details);
    setErrors(refused);
    setFailure(outcome.failure);
    return hasFieldErrors(refused);
  }

  const error = (key: keyof Omit<FieldFormErrors, 'option'>) => (errors[key] ? t(errors[key]) : undefined);
  return (
    <FormDialog
      title={field ? t('fields.form.editTitle', { name: pick(field.label_ar, field.label_en) }) : t('fields.form.addTitle')}
      description={t('fields.form.help')}
      saving={saving}
      failure={failure}
      hasErrors={hasFieldErrors(errors)}
      onClose={onClose}
      onSubmit={submit}
    >
      <Field label={t('fields.form.labelAr')} required error={error('label_ar')}>
        {(control) => (
          <Input {...control} lang="ar" dir="rtl" maxLength={100} autoComplete="off" value={values.label_ar} onChange={({ target }) => change({ label_ar: target.value })} />
        )}
      </Field>
      <Field label={t('fields.form.labelEn')} required error={error('label_en')}>
        {(control) => (
          <Input {...control} lang="en" dir="ltr" maxLength={100} autoComplete="off" value={values.label_en} onChange={({ target }) => change({ label_en: target.value })} />
        )}
      </Field>
      {field ? (
        <Locked label={t('fields.form.type')} value={t(`fields.type.${field.field_type}`)} why={t('fields.form.typeLocked')} />
      ) : (
        <Field label={t('fields.form.type')} required error={error('field_type')}>
          {(control) => (
            <Select {...control} value={values.field_type} onChange={({ target }) => setValues(withType(values, target.value as FieldFormValues['field_type']))}>
              {FIELD_TYPES.map((type) => (
                <option key={type} value={type}>
                  {t(`fields.type.${type}`)}
                </option>
              ))}
            </Select>
          )}
        </Field>
      )}
      {field ? (
        <Locked label={t('fields.form.category')} value={t(`fields.category.${field.category}`)} why={t('fields.form.categoryLocked')} />
      ) : (
        <fieldset className="flex flex-col gap-1.5">
          <legend className="mb-1.5 text-sm font-medium">{t('fields.form.category')}</legend>
          {FIELD_CATEGORIES.map((category) => {
            const blocked = category === 'PERSONAL' && !mayPersonal;
            return (
              <label key={category} className="flex items-start gap-2 text-sm">
                <input
                  type="radio"
                  name="category"
                  className="mt-1 size-4 accent-primary"
                  value={category}
                  checked={values.category === category}
                  disabled={blocked}
                  onChange={() => change({ category })}
                />
                <span className="flex flex-col">
                  <span className="font-medium">{t(`fields.category.${category}`)}</span>
                  <span className="text-xs text-muted-foreground">
                    {blocked ? t('fields.form.personalNeedsRight') : t(`fields.categoryAbout.${category}`)}
                  </span>
                </span>
              </label>
            );
          })}
          {error('category') ? <p className="text-xs font-medium text-danger-fg">{error('category')}</p> : null}
        </fieldset>
      )}
      <div className="flex flex-col gap-1">
        <CheckboxField name="required" label={t('fields.required')} checked={values.required} onChange={(required) => change({ required })} />
        <p className="text-xs text-muted-foreground">{t('fields.requiredHint')}</p>
      </div>
      {choice ? (
        <fieldset className="flex flex-col gap-3 rounded-input border border-border p-3">
          <legend className="px-1 text-sm font-medium">{t('fields.form.options')}</legend>
          <p className="text-xs text-muted-foreground">{t('fields.form.optionsHint')}</p>
          {error('options') ? (
            <p role="alert" className="text-xs font-medium text-danger-fg">
              {error('options')}
            </p>
          ) : null}
          <ol className="flex flex-col gap-3">
            {values.options.map((option, index) => {
              const n = index + 1;
              const problem = errors.option?.[option.key];
              return (
                <li key={option.key} className="flex flex-wrap items-end gap-2">
                  <Field label={t('fields.form.optionAr', { n })} error={problem ? t(problem) : undefined} className="min-w-40 flex-1">
                    {(control) => (
                      <Input {...control} lang="ar" dir="rtl" maxLength={100} autoComplete="off" value={option.label_ar} onChange={({ target }) => changeOption(option.key, 'label_ar', target.value)} />
                    )}
                  </Field>
                  <Field label={t('fields.form.optionEn', { n })} className="min-w-40 flex-1">
                    {(control) => (
                      <Input {...control} lang="en" dir="ltr" maxLength={100} autoComplete="off" value={option.label_en} onChange={({ target }) => changeOption(option.key, 'label_en', target.value)} />
                    )}
                  </Field>
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon"
                    aria-label={t('fields.form.removeOption', { n })}
                    onClick={() => change({ options: values.options.filter((one) => one.key !== option.key) })}
                  >
                    <Trash2Icon aria-hidden="true" />
                  </Button>
                </li>
              );
            })}
          </ol>
          {values.options.length < OPTIONS_MAX ? (
            <Button type="button" variant="outline" size="sm" className="self-start" onClick={() => change({ options: [...values.options, newOption()] })}>
              <PlusIcon aria-hidden="true" />
              {t('fields.form.addOption')}
            </Button>
          ) : null}
        </fieldset>
      ) : null}
    </FormDialog>
  );
}

/** What does not change once the field exists, with the reason. */
function Locked({ label, value, why }: { label: string; value: string; why: string }) {
  const { t } = usePeopleTranslation();
  return (
    <div className="flex flex-col gap-1 rounded-input bg-muted px-3 py-2 text-sm">
      <span className="flex flex-wrap items-center gap-2">
        <span className="font-medium">{label}:</span>
        <span>{value}</span>
        <span className="inline-flex items-center gap-1 text-xs text-muted-foreground">
          <LockIcon className="size-3.5" aria-hidden="true" />
          {t('fields.form.lockedBoth')}
        </span>
      </span>
      <span className="text-xs text-muted-foreground">{why}</span>
    </div>
  );
}
