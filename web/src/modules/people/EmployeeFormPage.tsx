import { ArrowRightIcon } from 'lucide-react';
import { type FormEvent, type ReactNode, useRef, useState } from 'react';
import { usePeopleTranslation } from './usePeopleTranslation';
import { Link, navigate } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useTodayCivilDate } from '@/lib/date';
import {
  type FormErrors,
  type FormField,
  type FormValues,
  emptyValues,
  serverFieldErrors,
  toInput,
  validate,
  valuesFromEmployee,
} from './employeeForm';
import { peopleApi } from './peopleApi';
import { PEOPLE_PATHS } from './paths';
import { EMPLOYEE_STATUSES, type Employee, MARITAL_STATUSES } from './peopleTypes';
import { useBilingual } from './peopleUi';

/** Codes, numbers, e-mail and dates are Latin-script values: typed and shown left-to-right. */
const LTR_FIELDS: ReadonlySet<FormField> = new Set<FormField>([
  'employee_code',
  'first_name_en',
  'second_name_en',
  'third_name_en',
  'family_name_en',
  'nationality',
  'mobile',
  'work_email',
  'id_number',
  'iban',
]);

/** `/people/employees/new` and `/people/employees/<id>/edit`. */
export function EmployeeFormPage({ id }: { id?: string }) {
  const client = useApiClient();
  const existing = useApiLoad(
    () => (id ? peopleApi.getEmployee(client, id) : Promise.resolve({ data: null, response: new Response(null, { status: 200 }) })),
    [client, id],
  );
  if (existing.state.status === 'loading') return <LoadingState lines={8} />;
  if (existing.state.status === 'failed') return <ApiFailureState failure={existing.state.failure} onRetry={existing.reload} />;
  return <EmployeeForm employee={existing.state.data} />;
}

function EmployeeForm({ employee }: { employee: Employee | null }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const { pick } = useBilingual();
  const creating = employee === null;

  const entities = useApiLoad(() => client.GET('/v1/tenancy/legal-entities', { params: { query: { limit: 100 } } }), [client]);
  const units = useApiLoad(() => peopleApi.listOrgUnits(client), [client]);
  const positions = useApiLoad(() => peopleApi.listPositions(client, { limit: 100 }), [client]);
  const managers = useApiLoad(() => peopleApi.listEmployees(client, { status: 'ACTIVE', limit: 100 }), [client]);

  const [values, setValues] = useState<FormValues>(() => (employee ? valuesFromEmployee(employee) : emptyValues()));
  const [errors, setErrors] = useState<FormErrors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const formRef = useRef<HTMLFormElement>(null);

  const set = (field: FormField) => (event: { target: { value: string } }) => {
    const value = event.target.value;
    setValues((prev) => ({ ...prev, [field]: value }));
    if (errors[field]) setErrors((prev) => ({ ...prev, [field]: undefined }));
  };

  function focusFirstError(found: FormErrors) {
    // Next paint: the fields carry aria-invalid by then.
    requestAnimationFrame(() => {
      const first = formRef.current?.querySelector<HTMLElement>('[aria-invalid="true"]');
      first?.focus();
    });
    return found;
  }

  async function onSubmit(event: FormEvent) {
    event.preventDefault();
    setFailure(null);
    const found = validate(values, { creating, today });
    setErrors(found);
    if (Object.keys(found).length > 0) {
      focusFirstError(found);
      return;
    }
    setSaving(true);
    const body = toInput(values);
    const outcome = await callApi(() =>
      employee ? peopleApi.updateEmployee(client, employee.id, body) : peopleApi.createEmployee(client, body),
    );
    setSaving(false);
    if (outcome.ok) {
      navigate(PEOPLE_PATHS.employee(outcome.data.id));
      return;
    }
    const fieldErrors = serverFieldErrors(outcome.failure.details);
    setErrors(fieldErrors);
    setFailure(outcome.failure);
    if (Object.keys(fieldErrors).length > 0) focusFirstError(fieldErrors);
  }

  const backHref = employee ? PEOPLE_PATHS.employee(employee.id) : PEOPLE_PATHS.employees;
  const hasErrors = Object.values(errors).some(Boolean);

  function text(field: FormField, { required = false, type = 'text', hint }: { required?: boolean; type?: string; hint?: ReactNode } = {}) {
    const ltr = LTR_FIELDS.has(field);
    return (
      <Field label={t(`form.field.${field}`)} required={required} hint={hint} error={errors[field] ? t(errors[field]!) : undefined}>
        {(control) => (
          <Input
            {...control}
            name={field}
            type={type}
            dir={ltr ? 'ltr' : undefined}
            autoComplete="off"
            value={values[field]}
            onChange={set(field)}
          />
        )}
      </Field>
    );
  }

  function select(field: FormField, options: ReadonlyArray<{ value: string; label: string }>, { required = false, blank = 'choose' }: { required?: boolean; blank?: 'choose' | 'none' } = {}) {
    return (
      <Field label={t(`form.field.${field}`)} required={required} error={errors[field] ? t(errors[field]!) : undefined}>
        {(control) => (
          <Select {...control} name={field} value={values[field]} onChange={set(field)}>
            <option value="">{t(blank === 'none' ? 'form.none' : 'form.choose')}</option>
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

  const entityOptions =
    entities.state.status === 'ready' ? entities.state.data.items.map((e) => ({ value: e.id, label: pick(e.name_ar, e.name_en) })) : [];
  const unitOptions =
    units.state.status === 'ready' ? units.state.data.items.map((u) => ({ value: u.id, label: pick(u.name_ar, u.name_en) })) : [];
  const positionOptions =
    positions.state.status === 'ready'
      ? positions.state.data.items.map((p) => ({ value: p.id, label: pick(p.title_ar, p.title_en) }))
      : [];
  const managerOptions =
    managers.state.status === 'ready'
      ? managers.state.data.items
          .filter((m) => m.id !== employee?.id)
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
          {select('gender', [
            { value: 'MALE', label: t('gender.MALE') },
            { value: 'FEMALE', label: t('gender.FEMALE') },
          ], { required: true })}
          {text('birth_date', { type: 'date' })}
          {text('nationality', { required: true, hint: t('form.hint.nationality') })}
          {select('marital_status', MARITAL_STATUSES.map((m) => ({ value: m, label: t(`marital.${m}`) })), { blank: 'none' })}
          {text('mobile', { type: 'tel', hint: t('form.hint.mobile') })}
          {text('work_email', { type: 'email' })}
        </FormSection>

        <FormSection title={t('form.section.identity')}>
          {select('id_type', [
            { value: 'NATIONAL_ID', label: t('idType.NATIONAL_ID') },
            { value: 'IQAMA', label: t('idType.IQAMA') },
          ], { required: true })}
          {text('id_number', {
            required: creating,
            hint: employee ? t('form.hint.id_number_keep', { last4: employee.id_number_last4 }) : t('form.hint.id_number'),
          })}
          {text('iban', { hint: employee?.iban_last4 ? t('form.hint.iban_keep') : t('form.hint.iban') })}
        </FormSection>

        <FormSection title={t('form.section.job')}>
          {text('employee_code', { required: true })}
          {text('hire_date', { required: true, type: 'date' })}
          {select('status', EMPLOYEE_STATUSES.map((s) => ({ value: s, label: t(`status.${s}`) })), { required: true })}
          {select('legal_entity_id', entityOptions, { required: true })}
          {select('org_unit_id', unitOptions, { blank: 'none' })}
          {select('position_id', positionOptions, { blank: 'none' })}
          {select('manager_id', managerOptions, { blank: 'none' })}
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
