import { type FormEvent, useRef, useState } from 'react';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogDescription, DialogTitle, DrawerContent } from '@/components/ui/dialog';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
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
  compactIban,
  emptyValues,
  payrollIbanError,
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
  // The payroll IBAN goes by its own write (`PUT …/payroll-iban`, sealed, never read back whole): typed here, sent after
  // the entity is saved. `saved` keeps an entity whose IBAN failed, so the next save edits it instead of adding again.
  const [iban, setIban] = useState('');
  const [removeIban, setRemoveIban] = useState(false);
  const [ibanError, setIbanError] = useState<string | null>(null);
  const [saved, setSaved] = useState<LegalEntity | null>(null);
  // Whether the refused IBAN was a field refusal (the number) or anything else (save again or enter it later).
  const [ibanRefused, setIbanRefused] = useState(false);
  const current = saved ?? entity;
  const last4 = current?.payroll_iban_last4 ?? null;
  const formRef = useRef<HTMLFormElement>(null);

  function focusFirstError() {
    // After React paints the error states.
    window.setTimeout(() => formRef.current?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus(), 0);
  }

  async function submit(event: FormEvent) {
    event.preventDefault();
    const local = validate(values);
    const localIban = payrollIbanError(iban);
    setErrors(local);
    setIbanError(localIban);
    setFailure(null);
    if (Object.keys(local).length > 0 || localIban) {
      focusFirstError();
      return;
    }
    setSaving(true);
    const body = toInput(values);
    const outcome = await callApi(() =>
      current
        ? client.PUT('/v1/tenancy/legal-entities/{legal_entity_id}', {
            params: { path: { legal_entity_id: current.id } },
            body,
          })
        : client.POST('/v1/tenancy/legal-entities', { body }),
    );
    if (outcome.ok) {
      const typed = compactIban(iban);
      if (!typed && !(removeIban && last4)) {
        setSaving(false);
        onSaved(outcome.data, !entity);
        return;
      }
      const ibanOutcome = await callApi(() =>
        client.PUT('/v1/tenancy/legal-entities/{legal_entity_id}/payroll-iban', {
          params: { path: { legal_entity_id: outcome.data.id } },
          body: { payroll_iban: typed || null },
        }),
      );
      setSaving(false);
      if (ibanOutcome.ok) {
        onSaved(ibanOutcome.data, !entity);
        return;
      }
      setSaved(outcome.data);
      const refused = ibanOutcome.failure.details.some((one) => one.field === 'payroll_iban');
      setIbanRefused(refused);
      // The server's INVALID_FORMAT on a number that passed the local shape check is its check digits.
      setIbanError(refused ? 'admin:entities.error.payroll_iban_check' : null);
      setFailure(ibanOutcome.failure);
      if (refused) focusFirstError();
      return;
    }
    setSaving(false);
    const fieldErrors = serverFieldErrors(outcome.failure.details);
    setErrors(fieldErrors);
    setFailure(outcome.failure);
    if (Object.keys(fieldErrors).length > 0) focusFirstError();
  }

  // Closing after a partial save (entity saved, IBAN not) still puts the saved entity in the list (u840-3).
  function close() {
    if (saved) onSaved(saved, !entity);
    else onClose();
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
    <Dialog open onOpenChange={(open) => (!open && !saving ? close() : undefined)}>
      <DrawerContent closeLabel={t('common.close')} aria-describedby={undefined}>
        <form ref={formRef} noValidate onSubmit={submit} className="flex min-h-0 flex-1 flex-col" aria-busy={saving}>
          <div className="border-b border-border p-6">
            <DialogTitle>{entity ? t('entities.edit') : t('entities.add')}</DialogTitle>
            <DialogDescription className="sr-only">{t('entities.status_hint')}</DialogDescription>
          </div>
          <div className="flex min-h-0 flex-1 flex-col gap-6 overflow-y-auto p-6">
            {saved ? (
              // The entity WAS saved: one true sentence, never the general "nothing was saved" (u840-2).
              <InlineMessage tone="warning" role="alert">
                <p>{t(ibanRefused ? 'entities.ibanNotSaved' : 'entities.ibanNotSavedRetry')}</p>
                {failure?.requestId ? (
                  <p className="mt-1 text-xs">
                    {t('common:state.error.reference')}{' '}
                    <bdi dir="ltr" className="font-mono select-all">
                      {failure.requestId}
                    </bdi>
                  </p>
                ) : null}
              </InlineMessage>
            ) : failure ? (
              <SaveFailureMessage failure={failure} />
            ) : null}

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
                {section.key === 'bank' ? (
                  <>
                    <Field
                      label={t('entities.field.payroll_iban')}
                      hint={last4 ? `${t('entities.hint.payroll_iban')} ${t('entities.hint.payroll_iban_kept', { last4 })}` : t('entities.hint.payroll_iban')}
                      error={ibanError ? t(ibanError) : undefined}
                    >
                      {(control) => (
                        <Input
                          {...control}
                          name="payroll_iban"
                          dir="ltr"
                          autoComplete="off"
                          spellCheck={false}
                          className="font-mono"
                          value={iban}
                          onChange={(event) => {
                            setIban(event.target.value);
                            setIbanError(null);
                          }}
                        />
                      )}
                    </Field>
                    {last4 ? (
                      <label className="flex min-h-(--control-height) items-center gap-2 text-sm">
                        <input
                          type="checkbox"
                          name="payroll_iban_remove"
                          className="size-4 accent-primary"
                          checked={removeIban && !iban.trim()}
                          disabled={Boolean(iban.trim())}
                          onChange={(event) => setRemoveIban(event.target.checked)}
                        />
                        {t('entities.field.payroll_iban_remove', { last4 })}
                      </label>
                    ) : null}
                    {last4 && removeIban && !iban.trim() ? (
                      <p className="text-sm text-muted-foreground">{t('entities.hint.payroll_iban_removed')}</p>
                    ) : null}
                  </>
                ) : null}
              </fieldset>
            ))}
          </div>
          <div className="flex flex-wrap gap-2 border-t border-border p-4">
            <Button type="submit" disabled={saving}>
              {saving ? t('common.saving') : t('common.save')}
            </Button>
            <Button type="button" variant="outline" onClick={close} disabled={saving}>
              {t('common.cancel')}
            </Button>
          </div>
        </form>
      </DrawerContent>
    </Dialog>
  );
}
