import { type FormEvent, useRef, useState } from 'react';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogDescription, DialogTitle, DrawerContent } from '@/components/ui/dialog';
import { Field, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import {
  type FormField,
  type FormValues,
  type LegalEntity,
  LTR_FIELDS,
  MAX_LENGTH,
  type OptionalField,
  SECTIONS,
  emptyValues,
  serverFieldErrors,
  toInput,
  validate,
  valuesFromEntity,
} from './legalEntityForm';
import { useAdminTranslation } from '@/lib/useAdminTranslation';

/** Hints shown under fields (i18n keys under `entities.hint.`). */
const HINTS: Partial<Record<FormField, string>> = {
  unified_number: 'unified_number',
  cr_number: 'cr_number',
  mhrsd_office_code: 'mhrsd',
  payroll_bank_sarie_id: 'payroll_bank_sarie_id',
  bank_establishment_id: 'bank_establishment_id',
  usual_daily_hours: 'usual_daily_hours',
  address_building_no: 'address_building_no',
  address_postal_code: 'address_postal_code',
  address_additional_no: 'address_additional_no',
  address_short: 'address_short',
};

/** Digits-only fields: a numeric keyboard on phones. */
const NUMERIC_FIELDS: ReadonlySet<FormField> = new Set<FormField>([
  'usual_daily_hours',
  'unified_number',
  'cr_number',
  'mhrsd_office_code',
  'mhrsd_sequence',
  'address_building_no',
  'address_postal_code',
  'address_additional_no',
]);

/** Add / edit a legal entity in a drawer on the inline-end edge (ux/02-company-admin.md §1). */
export function LegalEntityDrawer({
  entity,
  onClose,
  onSaved,
}: {
  /** `null` = add a new one. */
  entity: LegalEntity | null;
  onClose: () => void;
  onSaved: (entity: LegalEntity, created: boolean) => void;
}) {
  const { t } = useAdminTranslation();
  const client = useApiClient();
  const [values, setValues] = useState<FormValues>(() => (entity ? valuesFromEntity(entity) : emptyValues()));
  const [errors, setErrors] = useState<Partial<Record<FormField, string>>>({});
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);
  const formRef = useRef<HTMLFormElement>(null);

  function focusFirstError() {
    // After React paints the error states.
    window.setTimeout(() => formRef.current?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus(), 0);
  }

  async function submit(event: FormEvent) {
    event.preventDefault();
    const local = validate(values);
    setErrors(local);
    setFailure(null);
    if (Object.keys(local).length > 0) {
      focusFirstError();
      return;
    }
    setSaving(true);
    const body = toInput(values);
    const outcome = await callApi(() =>
      entity
        ? client.PUT('/v1/tenancy/legal-entities/{legal_entity_id}', {
            params: { path: { legal_entity_id: entity.id } },
            body,
          })
        : client.POST('/v1/tenancy/legal-entities', { body }),
    );
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data, !entity);
      return;
    }
    const fieldErrors = serverFieldErrors(outcome.failure.details);
    setErrors(fieldErrors);
    setFailure(outcome.failure);
    if (Object.keys(fieldErrors).length > 0) focusFirstError();
  }

  function set(field: FormField, value: string) {
    setValues((prev) => ({ ...prev, [field]: value }));
  }

  function textField(field: FormField, options: { required?: boolean; lang?: 'ar' | 'en' } = {}) {
    const ltr = LTR_FIELDS.has(field) || options.lang === 'en';
    const hintKey = HINTS[field];
    const errorKey = errors[field];
    return (
      <Field
        key={field}
        label={t(`entities.field.${field}`)}
        hint={hintKey ? t(`entities.hint.${hintKey}`) : undefined}
        error={errorKey ? t(errorKey, { max: MAX_LENGTH[field] }) : undefined}
        required={options.required}
      >
        {(control) => (
          <Input
            {...control}
            type={field === 'cr_confirmed_on' ? 'date' : 'text'}
            dir={ltr ? 'ltr' : options.lang === 'ar' ? 'rtl' : undefined}
            lang={options.lang}
            inputMode={NUMERIC_FIELDS.has(field) ? 'numeric' : undefined}
            value={values[field]}
            onChange={(event) => set(field, event.target.value)}
            autoComplete="off"
            className={LTR_FIELDS.has(field) ? 'font-mono' : undefined}
          />
        )}
      </Field>
    );
  }

  return (
    <Dialog open onOpenChange={(open) => (!open && !saving ? onClose() : undefined)}>
      <DrawerContent closeLabel={t('common.close')} aria-describedby={undefined}>
        <form ref={formRef} noValidate onSubmit={submit} className="flex min-h-0 flex-1 flex-col" aria-busy={saving}>
          <div className="border-b border-border p-6">
            <DialogTitle>{entity ? t('entities.edit') : t('entities.add')}</DialogTitle>
            <DialogDescription className="sr-only">{t('entities.status_hint')}</DialogDescription>
          </div>
          <div className="flex min-h-0 flex-1 flex-col gap-6 overflow-y-auto p-6">
            {failure ? <SaveFailureMessage failure={failure} /> : null}

            <fieldset className="flex flex-col gap-4">
              <legend className="mb-2 text-base font-semibold">{t('entities.section.names')}</legend>
              {textField('name_ar', { required: true, lang: 'ar' })}
              {textField('name_en', { required: true, lang: 'en' })}
              <Field label={t('entities.field.status')} hint={t('entities.status_hint')} required>
                {(control) => (
                  <Select {...control} value={values.status} onChange={(event) => set('status', event.target.value)}>
                    <option value="ACTIVE">{t('entities.status.ACTIVE')}</option>
                    <option value="INACTIVE">{t('entities.status.INACTIVE')}</option>
                  </Select>
                )}
              </Field>
            </fieldset>

            <fieldset className="flex flex-col gap-4">
              <legend className="mb-2 text-base font-semibold">{t('entities.section.work')}</legend>
              {textField('usual_daily_hours', { required: true })}
            </fieldset>

            {SECTIONS.map((section) => (
              <fieldset key={section.key} className="flex flex-col gap-4">
                <legend className="mb-2 text-base font-semibold">{t(`entities.section.${section.key}`)}</legend>
                {section.fields.map((field: OptionalField) => textField(field))}
                {section.key === 'bank' && entity?.payroll_iban_last4 ? (
                  <p className="text-sm text-muted-foreground">
                    <span className="font-medium text-foreground">{t('entities.field.payroll_iban_last4')}: </span>
                    {t('entities.hint.iban_readonly', { last4: entity.payroll_iban_last4 })}
                  </p>
                ) : null}
              </fieldset>
            ))}
          </div>
          <div className="flex flex-wrap gap-2 border-t border-border p-4">
            <Button type="submit" disabled={saving}>
              {saving ? t('common.saving') : t('common.save')}
            </Button>
            <Button type="button" variant="outline" onClick={onClose} disabled={saving}>
              {t('common.cancel')}
            </Button>
          </div>
        </form>
      </DrawerContent>
    </Dialog>
  );
}
