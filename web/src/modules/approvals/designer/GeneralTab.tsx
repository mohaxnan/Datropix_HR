import { useEffect, useState } from 'react';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { toLatinDigits } from '@/lib/digits';
import { NAME_MAX, serverFieldErrors } from '../approvalsForms';
import { approvalsApi } from '../approvalsApi';
import {
  CATEGORIES,
  LIMIT_KINDS,
  type RequestCategory,
  type RequestType,
  SUBMIT_MODES,
  type SubmitLimitKind,
  type SubmitMode,
} from '../approvalsTypes';
import { CheckboxField, Ltr } from '../approvalsUi';
import { useApprovalsTranslation } from '../useApprovalsTranslation';
import { DESCRIPTION_MAX } from './formModel';
import type { DesignerContext } from './RequestTypeDesigner';

interface Values {
  name_ar: string;
  name_en: string;
  category: RequestCategory;
  description_ar: string;
  description_en: string;
  submit_mode: SubmitMode;
  limit: SubmitLimitKind;
  limit_days: string;
  requester_can_cancel: boolean;
  reference_prefix: string;
}
type Errors = Partial<Record<'name_ar' | 'name_en' | 'description_ar' | 'description_en' | 'limit_days' | 'reference_prefix', string>>;

const PREFIX_PATTERN = /^[A-Z]{2,6}$/;
const CATEGORY_PREFIX: Record<RequestCategory, string> = { PEOPLE: 'HR', TIME: 'TA', FINANCE: 'FIN', SERVICES: 'SRV', OTHER: 'REQ' };

function valuesOf(type: RequestType): Values {
  return {
    name_ar: type.name_ar,
    name_en: type.name_en,
    category: type.category,
    description_ar: type.description_ar ?? '',
    description_en: type.description_en ?? '',
    submit_mode: type.submit_mode,
    limit: type.submit_limit?.kind ?? 'NONE',
    limit_days: type.submit_limit?.days ? String(type.submit_limit.days) : '30',
    requester_can_cancel: type.requester_can_cancel,
    reference_prefix: type.reference_prefix ?? '',
  };
}

export function validateGeneral(values: Values): Errors {
  const errors: Errors = {};
  for (const key of ['name_ar', 'name_en'] as const) {
    const text = values[key].trim();
    if (!text) errors[key] = 'approvals:form.required';
    else if (text.length > NAME_MAX) errors[key] = 'approvals:form.tooLong';
  }
  for (const key of ['description_ar', 'description_en'] as const) {
    if (values[key].trim().length > DESCRIPTION_MAX) errors[key] = 'approvals:form.tooLong';
  }
  if (values.limit === 'EVERY_N_DAYS') {
    const latin = toLatinDigits(values.limit_days.trim());
    const days = /^\d{1,3}$/.test(latin) ? Number(latin) : 0;
    if (days < 1 || days > 365) errors.limit_days = 'approvals:rd.general.days_invalid';
  }
  const prefix = values.reference_prefix.trim();
  if (prefix && !PREFIX_PATTERN.test(prefix)) errors.reference_prefix = 'approvals:rd.general.prefix_invalid';
  return errors;
}

/** Tab «عام» (spec 10 §3.1): names, category, description, how it is submitted, limit, cancel, reference prefix. */
export function GeneralTab({ context }: { context: DesignerContext }) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const { type, setDirty, reloadType, notify } = context;
  const [values, setValues] = useState<Values>(() => valuesOf(type));
  const [saved, setSaved] = useState<Values>(() => valuesOf(type));
  const [errors, setErrors] = useState<Errors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const isDirty = JSON.stringify(values) !== JSON.stringify(saved);

  useEffect(() => setDirty('general', isDirty), [isDirty, setDirty]);

  const set = <K extends keyof Values>(key: K, value: Values[K]) => {
    setValues((prev) => ({ ...prev, [key]: value }));
    if (errors[key as keyof Errors]) setErrors((prev) => ({ ...prev, [key]: undefined }));
  };

  async function save() {
    setFailure(null);
    const found = validateGeneral(values);
    setErrors(found);
    if (Object.values(found).some(Boolean)) {
      requestAnimationFrame(() => document.querySelector<HTMLElement>('#rd-panel-general [aria-invalid="true"]')?.focus());
      return;
    }
    setSaving(true);
    const days = Number(toLatinDigits(values.limit_days.trim()));
    const outcome = await callApi(() =>
      approvalsApi.updateRequestType(client, type.id, {
        name_ar: values.name_ar.trim(),
        name_en: values.name_en.trim(),
        enabled: type.enabled,
        submit_mode: values.submit_mode,
        category: values.category,
        description_ar: values.description_ar.trim(),
        description_en: values.description_en.trim(),
        submit_limit: { kind: values.limit, days: values.limit === 'EVERY_N_DAYS' ? days : null },
        requester_can_cancel: values.requester_can_cancel,
        reference_prefix: values.reference_prefix.trim(),
      }),
    );
    setSaving(false);
    if (outcome.ok) {
      const next = valuesOf(outcome.data);
      setValues(next);
      setSaved(next);
      notify(t('rd.general.saved'));
      reloadType();
      return;
    }
    const server = serverFieldErrors(
      outcome.failure.details,
      ['name_ar', 'name_en', 'description_ar', 'description_en', 'reference_prefix', 'submit_limit'] as const,
      { 'name_ar:DUPLICATE': 'approvals:rd.new.duplicate_name', 'name_en:DUPLICATE': 'approvals:rd.new.duplicate_name' },
    );
    setErrors({ ...server, limit_days: server.submit_limit });
    setFailure(outcome.failure);
  }

  const error = (key: keyof Errors) => (errors[key] ? t(errors[key]!) : undefined);
  const prefix = values.reference_prefix.trim() || CATEGORY_PREFIX[values.category];
  const textarea =
    'min-h-16 w-full rounded-input border border-input bg-card px-3 py-2 text-sm outline-none focus-visible:ring-2 focus-visible:ring-ring aria-invalid:border-danger-border';

  return (
    <form
      noValidate
      className="flex max-w-3xl flex-col gap-5"
      onSubmit={(event) => {
        event.preventDefault();
        void save();
      }}
    >
      {Object.values(errors).some(Boolean) ? (
        <InlineMessage tone="danger" role="alert">
          {t('form.summary')}
        </InlineMessage>
      ) : failure ? (
        <SaveFailureMessage failure={failure} />
      ) : null}
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
        <Field label={t('types.field.name_ar')} required error={error('name_ar')}>
          {(control) => <Input {...control} name="name_ar" lang="ar" dir="rtl" maxLength={NAME_MAX} value={values.name_ar} onChange={(e) => set('name_ar', e.target.value)} />}
        </Field>
        <Field label={t('types.field.name_en')} required error={error('name_en')}>
          {(control) => <Input {...control} name="name_en" lang="en" dir="ltr" maxLength={NAME_MAX} value={values.name_en} onChange={(e) => set('name_en', e.target.value)} />}
        </Field>
      </div>
      <Field label={t('rd.category.label')} hint={t('rd.category.hint')}>
        {(control) => (
          <Select {...control} name="category" value={values.category} onChange={(e) => set('category', e.target.value as RequestCategory)}>
            {CATEGORIES.map((value) => (
              <option key={value} value={value}>
                {t(`rd.category.${value}`)}
              </option>
            ))}
          </Select>
        )}
      </Field>
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
        <Field label={`${t('rd.description')} — ${t('rd.lang.ar')}`} hint={t('rd.description_hint')} error={error('description_ar')}>
          {(control) => (
            <textarea {...control} name="description_ar" lang="ar" dir="rtl" rows={3} maxLength={DESCRIPTION_MAX} className={textarea} value={values.description_ar} onChange={(e) => set('description_ar', e.target.value)} />
          )}
        </Field>
        <Field label={`${t('rd.description')} — ${t('rd.lang.en')}`} error={error('description_en')}>
          {(control) => (
            <textarea {...control} name="description_en" lang="en" dir="ltr" rows={3} maxLength={DESCRIPTION_MAX} className={textarea} value={values.description_en} onChange={(e) => set('description_en', e.target.value)} />
          )}
        </Field>
      </div>

      <fieldset className="flex flex-col gap-1">
        <legend className="mb-1 text-sm font-medium">{t('rd.submit_mode')}</legend>
        {[...SUBMIT_MODES].reverse().map((mode) => (
          <label key={mode} className="flex min-h-(--control-height) items-center gap-2 text-sm">
            <input type="radio" name="submit_mode" className="size-4 accent-primary" checked={values.submit_mode === mode} onChange={() => set('submit_mode', mode)} />
            {t(`rd.submit_mode_option.${mode}`)}
          </label>
        ))}
        <p className="text-xs text-muted-foreground">{t('rd.submit_mode_hint')}</p>
      </fieldset>

      <fieldset className="flex flex-col gap-1">
        <legend className="mb-1 text-sm font-medium">{t('rd.limit_label')}</legend>
        {LIMIT_KINDS.map((kind) => (
          <label key={kind} className="flex min-h-(--control-height) flex-wrap items-center gap-2 text-sm">
            <input type="radio" name="limit" className="size-4 accent-primary" checked={values.limit === kind} onChange={() => set('limit', kind)} />
            {kind === 'NONE' ? t('rd.limit_none') : kind === 'ONE_OPEN' ? t('rd.limit_one_open') : t('rd.limit_every')}
          </label>
        ))}
        {values.limit === 'EVERY_N_DAYS' ? (
          <Field className="ms-6 max-w-48" label={t('rd.limit_days')} required error={error('limit_days')}>
            {(control) => <Input {...control} name="limit_days" inputMode="numeric" dir="ltr" value={values.limit_days} onChange={(e) => set('limit_days', e.target.value)} />}
          </Field>
        ) : null}
        <p className="text-xs text-muted-foreground">{t('rd.limit_hint')}</p>
      </fieldset>

      <CheckboxField
        name="requester_can_cancel"
        label={t('rd.cancel_by_requester')}
        checked={values.requester_can_cancel}
        onChange={(checked) => set('requester_can_cancel', checked)}
      />

      <Field
        label={t('rd.reference_prefix')}
        hint={
          <>
            {t('rd.reference_prefix_hint')} <Ltr>{`${prefix}-000124`}</Ltr>
          </>
        }
        error={error('reference_prefix')}
      >
        {(control) => (
          <Input
            {...control}
            name="reference_prefix"
            dir="ltr"
            autoComplete="off"
            maxLength={6}
            className="max-w-40 uppercase"
            value={values.reference_prefix}
            onChange={(e) => set('reference_prefix', e.target.value.toUpperCase())}
          />
        )}
      </Field>

      <div className="flex flex-wrap gap-2">
        <Button type="submit" disabled={saving || !isDirty}>
          {saving ? t('common.saving') : t('common.save')}
        </Button>
        {isDirty ? (
          <Button type="button" variant="outline" disabled={saving} onClick={() => { setValues(saved); setErrors({}); }}>
            {t('rd.undo_edits')}
          </Button>
        ) : null}
      </div>
    </form>
  );
}
