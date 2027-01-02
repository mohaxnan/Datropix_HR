import type { Schemas } from '@datropix/api-client';
import { ArrowRightIcon } from 'lucide-react';
import { type FormEvent, useEffect, useMemo, useRef, useState } from 'react';
import { Link, navigate, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type ClientResult, callApi, useApiLoad } from '@/lib/apiResult';
import { useTodayCivilDate } from '@/lib/date';
import { usePermissions } from '@/lib/permissions';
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
import { FormSection, IdentityFields, JobFields, NameFields, type PersonForm, PersonalFields } from './EmployeeSections';
import { draftsApi, isFull } from './drafts/draftsApi';
import { useFieldDefinitions } from './fields/fieldDefinitions';
import { fieldsApi } from './fields/fieldsApi';
import { type ValueDraft, creationPlan, newEmployeeFields } from './fields/fieldsModel';
import { NewEmployeeFieldsSection } from './fields/NewEmployeeFields';
import { fromForm, isDirty, emptyDraft, problemsOf, toDraftData, unsavable } from './drafts/draftModel';
import { peopleApi } from './peopleApi';
import { PEOPLE_PATHS } from './paths';
import type { Employee, EmployeeInput } from './peopleTypes';
import { useBilingual } from './peopleUi';
import { usePeopleLookups } from './usePeopleLookups';
import { usePeopleTranslation } from './usePeopleTranslation';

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
  const { can } = usePermissions();
  // The company's own fields (T-0238 D3): asked only when a person is added; the file edits them afterwards.
  const definitions = useFieldDefinitions();
  const extra = useMemo(
    () => newEmployeeFields(!employee && definitions.state.status === 'ready' ? definitions.state.data.items : [], can),
    [employee, definitions.state, can],
  );
  const [fieldDrafts, setFieldDrafts] = useState<Record<string, ValueDraft>>({});
  const [fieldErrors, setFieldErrors] = useState<Record<string, string>>({});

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

  const form: PersonForm = {
    value: (field) => values[field as FormField],
    error: (field) => errors[field as FormField],
    set: (field, value) => {
      setValues((prev) => ({ ...prev, [field]: value }));
      if (errors[field as FormField]) setErrors((prev) => ({ ...prev, [field]: undefined }));
    },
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
    const { org_unit_id, position_id, manager_id, business_unit_id, grade_id } = now.data;
    return callApi(() => peopleApi.updateEmployee(client, id, { ...body, org_unit_id, position_id, manager_id, business_unit_id, grade_id }));
  }

  async function onSubmit(event: FormEvent) {
    event.preventDefault();
    setFailure(null);
    const found = validate(values, { today });
    // Required company fields are checked here: the server does not ask them at creation yet (T-0241).
    const plan = creationPlan(extra.asked, fieldDrafts);
    setErrors(found);
    setFieldErrors(plan.errors);
    if (Object.keys(found).length > 0 || Object.keys(plan.errors).length > 0) {
      focusFirstError();
      return;
    }
    setSaving(true);
    const body = toInput(values, employee);
    const outcome = employee ? await update(employee.id, body) : await callApi(() => peopleApi.createEmployee(client, body));
    if (outcome.ok) {
      const id = outcome.data.id;
      if (!employee && plan.values.length > 0) {
        // The person exists now: if his values are refused, his file opens on them and says they were not saved.
        const saved = await callApi(() => fieldsApi.saveValues(client, id, { values: plan.values }));
        setSaving(false);
        navigate(saved.ok ? PEOPLE_PATHS.employee(id) : PEOPLE_PATHS.employeeFields(id, { unsaved: true }));
        return;
      }
      setSaving(false);
      navigate(PEOPLE_PATHS.employee(id));
      return;
    }
    setSaving(false);
    const fieldErrors = serverFieldErrors(outcome.failure.details);
    setErrors(fieldErrors);
    setFailure(outcome.failure);
    if (Object.keys(fieldErrors).length > 0) focusFirstError();
  }

  /** Something is missing: what is typed here becomes an unfinished person and goes on in steps (T-0210). */
  async function finishLater() {
    setFailure(null);
    const typed = fromForm(values);
    if (!isDirty(typed, emptyDraft())) return navigate(PEOPLE_PATHS.newDraft);
    const bad = unsavable(typed);
    setErrors(bad);
    if (problemsOf('check', bad).length > 0) return focusFirstError();
    setSaving(true);
    const outcome = await callApi(() => draftsApi.create(client, toDraftData(typed, 'person')));
    setSaving(false);
    if (outcome.ok) navigate(PEOPLE_PATHS.draft(outcome.data.id));
    else setFailure(outcome.failure);
  }

  const backHref = employee ? PEOPLE_PATHS.employee(employee.id) : PEOPLE_PATHS.employees;
  const hasErrors = Object.values(errors).some(Boolean) || Object.values(fieldErrors).some(Boolean);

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
      {employee ? null : <p className="mb-6 max-w-4xl text-sm text-muted-foreground">{t('draft.laterHint')}</p>}
      <form ref={formRef} noValidate onSubmit={(event) => void onSubmit(event)} className="flex max-w-4xl flex-col gap-8">
        {hasErrors ? (
          <InlineMessage tone="danger" role="alert">
            {t('form.error.summary')}
          </InlineMessage>
        ) : null}
        {failure && !hasErrors ? (
          isFull(failure) ? (
            <InlineMessage tone="warning" role="alert">
              {t('draft.full')}{' '}
              <Link href={PEOPLE_PATHS.drafts} target="_blank" className="underline">
                {t('draft.openList')}
              </Link>
            </InlineMessage>
          ) : failure.details.some(({ field, code }) => field === 'month' && code === 'PAYROLL_BUSY') ? (
            // Another nationality or birth date changes his insurance, and a run that pays him is being worked on.
            <InlineMessage tone="warning" role="alert">
              {t('payrollDetails.refused.busy')}
            </InlineMessage>
          ) : (
            <SaveFailureMessage failure={failure} />
          )
        ) : null}

        <FormSection title={t('form.section.names')}>
          <NameFields form={form} />
        </FormSection>

        <FormSection title={t('form.section.personal')}>
          <PersonalFields form={form} />
        </FormSection>

        <FormSection title={t('form.section.identity')}>
          <IdentityFields form={form} />
        </FormSection>

        <FormSection title={t('form.section.job')}>
          <JobFields form={form} lookups={lookups} place={!employee} />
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
          ) : null}
        </FormSection>

        {employee ? null : (
          <NewEmployeeFieldsSection
            state={definitions.state}
            reload={definitions.reload}
            fields={extra}
            drafts={fieldDrafts}
            errors={fieldErrors}
            onChange={(fieldId, draft) => {
              setFieldDrafts((previous) => ({ ...previous, [fieldId]: draft }));
              setFieldErrors((previous) => ({ ...previous, [fieldId]: '' }));
            }}
          />
        )}

        <div className="flex flex-wrap gap-3">
          <Button type="submit" disabled={saving}>
            {saving ? t('common.saving') : t('common.save')}
          </Button>
          {employee ? null : (
            <Button type="button" variant="outline" disabled={saving} onClick={() => void finishLater()}>
              {t('draft.later')}
            </Button>
          )}
          <Button asChild variant="outline">
            <Link href={backHref}>{t('common.cancel')}</Link>
          </Button>
        </div>
      </form>
    </>
  );
}
