import type { Schemas } from '@datropix/api-client';
import { ArrowRightIcon } from 'lucide-react';
import { type FormEvent, type ReactNode, useEffect, useRef, useState } from 'react';
import { Link, navigate, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type ClientResult, callApi, useApiLoad } from '@/lib/apiResult';
import { useTodayCivilDate } from '@/lib/date';
import {
  FORM_FIELDS,
  type FormErrors,
  type FormField,
  type FormValues,
  emptyValues,
  serverFieldErrors,
  toInput,
  validate,
  valuesFromEmployee,
} from './employeeForm';
import { NationalitySelect } from './NationalitySelect';
import { peopleApi } from './peopleApi';
import { PEOPLE_PATHS } from './paths';
import type { Employee, EmployeeInput } from './peopleTypes';
import { useBilingual } from './peopleUi';
import { usePeopleLookups } from './usePeopleLookups';
import { usePeopleTranslation } from './usePeopleTranslation';

/** Codes, numbers and dates are Latin-script values: typed and shown left-to-right. */
const LTR_FIELDS: ReadonlySet<FormField> = new Set<FormField>([
  'employee_code',
  'first_name_en',
  'second_name_en',
  'third_name_en',
  'family_name_en',
  'mobile',
  'id_number',
  'passport_number',
  'iban',
]);

const NO_EMPLOYEE: Promise<ClientResult<Schemas['Employee'] | null>> = Promise.resolve({
  data: null,
  response: new Response(null, { status: 200 }),
});

/** `/people/employees/new` and `/people/employees/<id>/edit`. */
export function EmployeeFormPage({ id }: { id?: string }) {
  const client = useApiClient();
  const existing = useApiLoad<Employee | null>(() => (id ? peopleApi.getEmployee(client, id) : NO_EMPLOYEE), [client, id]);
  if (existing.state.status === 'loading') return <LoadingState lines={8} />;
  if (existing.state.status === 'failed') return <ApiFailureState failure={existing.state.failure} onRetry={existing.reload} />;
  return <EmployeeForm employee={existing.state.data} />;
}

function EmployeeForm({ employee }: { employee: Employee | null }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const { pick } = useBilingual();
  const lookups = usePeopleLookups();
  const managers = useApiLoad(() => peopleApi.listEmployees(client, { status: 'ACTIVE', limit: 200 }), [client]);

  const [values, setValues] = useState<FormValues>(() => (employee ? valuesFromEmployee(employee) : emptyValues()));
  const [errors, setErrors] = useState<FormErrors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const formRef = useRef<HTMLFormElement>(null);

  // `?field=iban`: somebody was sent here to fill in this one (T-0202).
  const asked = new URLSearchParams(useLocationSearch()).get('field');
  useEffect(() => {
    const field = FORM_FIELDS.find((one) => one === asked);
    const control = field ? formRef.current?.querySelector<HTMLElement>(`[name="${field}"]`) : null;
    control?.scrollIntoView({ block: 'center' });
    control?.focus({ preventScroll: true });
  }, [asked]);

  const set = (field: FormField) => (event: { target: { value: string } }) => {
    const value = event.target.value;
    setValues((prev) => ({ ...prev, [field]: value }));
    if (errors[field]) setErrors((prev) => ({ ...prev, [field]: undefined }));
  };

  /** Moves focus to the first invalid field once it carries aria-invalid (next paint). */
  function focusFirstError() {
    requestAnimationFrame(() => formRef.current?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus());
  }

  /**
   * The PUT replaces everything and a field left out is emptied, so his place must go with it. It is
   * read again right before: a dated change (T-0200) may have moved him while the form was open.
   */
  async function update(id: string, body: EmployeeInput) {
    const now = await callApi(() => peopleApi.getEmployee(client, id));
    if (!now.ok) return now;
    const { org_unit_id, position_id, manager_id } = now.data;
    return callApi(() => peopleApi.updateEmployee(client, id, { ...body, org_unit_id, position_id, manager_id }));
  }

  async function onSubmit(event: FormEvent) {
    event.preventDefault();
    setFailure(null);
    const found = validate(values, { today });
    setErrors(found);
    if (Object.keys(found).length > 0) {
      focusFirstError();
      return;
    }
    setSaving(true);
    const body = toInput(values, employee);
    const outcome = employee ? await update(employee.id, body) : await callApi(() => peopleApi.createEmployee(client, body));
    setSaving(false);
    if (outcome.ok) {
      navigate(PEOPLE_PATHS.employee(outcome.data.id));
      return;
    }
    const fieldErrors = serverFieldErrors(outcome.failure.details);
    setErrors(fieldErrors);
    setFailure(outcome.failure);
    if (Object.keys(fieldErrors).length > 0) focusFirstError();
  }

  const backHref = employee ? PEOPLE_PATHS.employee(employee.id) : PEOPLE_PATHS.employees;
  const hasErrors = Object.values(errors).some(Boolean);

  function text(field: FormField, { required = false, type = 'text', hint }: { required?: boolean; type?: string; hint?: ReactNode } = {}) {
    return (
      <Field label={t(`form.field.${field}`)} required={required} hint={hint} error={errors[field] ? t(errors[field]!) : undefined}>
        {(control) => (
          <Input
            {...control}
            name={field}
            type={type}
            dir={LTR_FIELDS.has(field) ? 'ltr' : undefined}
            autoComplete="off"
            value={values[field]}
            onChange={set(field)}
          />
        )}
      </Field>
    );
  }

  function select(
    field: FormField,
    options: ReadonlyArray<{ value: string; label: string }>,
    { required = false }: { required?: boolean } = {},
  ) {
    return (
      <Field label={t(`form.field.${field}`)} required={required} error={errors[field] ? t(errors[field]!) : undefined}>
        {(control) => (
          <Select {...control} name={field} value={values[field]} onChange={set(field)}>
            <option value="">{t(required ? 'form.choose' : 'form.none')}</option>
            {options.map((option) => (
              <option key={option.value} value={option.value}>
                {option.label}
              </option>
            ))}
          </Select>
        )}
      </Field>
    );
  }

  const managerOptions =
    managers.state.status === 'ready'
      ? managers.state.data.items
          .map((m) => ({ value: m.id, label: `${pick(m.full_name_ar, m.full_name_en)} (${m.employee_code})` }))
      : [];

  const title = employee ? t('form.titleEdit', { name: pick(employee.full_name_ar, employee.full_name_en) }) : t('form.titleNew');

  return (
    <>
      <Link
        href={backHref}
        className="mb-4 inline-flex items-center gap-1 rounded-input text-sm text-primary outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring"
      >
        <ArrowRightIcon className="size-4 ltr:rotate-180" aria-hidden="true" />
        {t('common.back')}
      </Link>
      <PageHeader title={title} subtitle={t('form.requiredNote')} />
      <form ref={formRef} noValidate onSubmit={(event) => void onSubmit(event)} className="flex max-w-4xl flex-col gap-8">
        {hasErrors ? (
          <InlineMessage tone="danger" role="alert">
            {t('form.error.summary')}
          </InlineMessage>
        ) : null}
        {failure && !hasErrors ? <SaveFailureMessage failure={failure} /> : null}

        <FormSection title={t('form.section.names')}>
          {text('first_name_ar', { required: true })}
          {text('second_name_ar')}
          {text('third_name_ar')}
          {text('family_name_ar', { required: true })}
          {text('first_name_en', { required: true })}
          {text('second_name_en')}
          {text('third_name_en')}
          {text('family_name_en', { required: true })}
        </FormSection>

        <FormSection title={t('form.section.personal')}>
          {select(
            'gender',
            [
              { value: 'MALE', label: t('gender.MALE') },
              { value: 'FEMALE', label: t('gender.FEMALE') },
            ],
            { required: true },
          )}
          {text('birth_date', { type: 'date' })}
          <Field
            label={t('form.field.nationality')}
            required
            error={errors.nationality ? t(errors.nationality) : undefined}
          >
            {(control) => (
              <NationalitySelect {...control} name="nationality" value={values.nationality} onChange={set('nationality')} />
            )}
          </Field>
          {text('mobile', { type: 'tel', hint: t('form.hint.mobile') })}
        </FormSection>

        <FormSection title={t('form.section.identity')}>
          {select(
            'id_type',
            [
              { value: 'NATIONAL_ID', label: t('idType.NATIONAL_ID') },
              { value: 'IQAMA', label: t('idType.IQAMA') },
            ],
            { required: true },
          )}
          {text('id_number', { required: true, hint: t('form.hint.id_number') })}
          {text('passport_number')}
          {text('iban', { hint: t('form.hint.iban') })}
        </FormSection>

        <FormSection title={t('form.section.job')}>
          {text('employee_code', { required: true })}
          {text('hire_date', { required: true, type: 'date' })}
          {select(
            'legal_entity_id',
            lookups.entities.map((e) => ({ value: e.id, label: pick(e.name_ar, e.name_en) })),
            { required: true },
          )}
          {employee ? (
            // His place moves with a date and a reason (T-0200); what is stored goes back unchanged.
            <p className="text-sm text-muted-foreground sm:col-span-2">
              {t('form.jobElsewhere')}{' '}
              <Link
                href={PEOPLE_PATHS.employeeJob(employee.id)}
                className="rounded-input text-primary outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring"
              >
                {t('form.jobElsewhereLink')}
              </Link>
            </p>
          ) : (
            <>
              {select('org_unit_id', lookups.units.map((u) => ({ value: u.id, label: pick(u.name_ar, u.name_en) })))}
              {select('position_id', lookups.positions.map((p) => ({ value: p.id, label: pick(p.title_ar, p.title_en) })))}
              {select('manager_id', managerOptions)}
            </>
          )}
        </FormSection>

        <div className="flex flex-wrap gap-3">
          <Button type="submit" disabled={saving}>
            {saving ? t('common.saving') : t('common.save')}
          </Button>
          <Button asChild variant="outline">
            <Link href={backHref}>{t('common.cancel')}</Link>
          </Button>
        </div>
      </form>
    </>
  );
}

function FormSection({ title, children }: { title: string; children: ReactNode }) {
  return (
    <fieldset className="flex flex-col gap-4 rounded-card border border-border p-4">
      <legend className="px-1 text-base font-semibold">{title}</legend>
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">{children}</div>
    </fieldset>
  );
}
