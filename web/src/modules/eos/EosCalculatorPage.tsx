import { CalculatorIcon } from 'lucide-react';
import { type FormEvent, useRef, useState } from 'react';
import { Link, navigate, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { DeniedState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, type FieldControlProps, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { EmployeeSelect, useEmployeeDirectory } from '@/modules/time/timeUi';
import { isPayrollBusy } from './salary/salaryModel';
import { eosApi } from './eosApi';
import { type CalculatorErrors, type CalculatorValues, EMPTY_CALCULATOR, NOTE_MAX, validateCalculator } from './eosModel';
import { TERMINATION_TYPES, type TerminationType } from './eosTypes';
import { EOS_PATHS, readCalculatorQuery } from './paths';
import { useEosTranslation } from './useEosTranslation';

/**
 * Server field codes → the form's message keys. TERMS_FROM_EXIT_CASE (409 on recalculate, q917-5): the last working
 * day and the reason of a settlement that belongs to an exit case are changed on the case.
 */
export function eosFieldErrors(details: ReadonlyArray<{ field: string; code: string }>): CalculatorErrors {
  const errors: CalculatorErrors = {};
  for (const detail of details) {
    const key = detail.field as keyof CalculatorValues;
    if (!(key in EMPTY_CALCULATOR)) continue;
    errors[key] =
      detail.code === 'BEFORE_HIRE_DATE'
        ? 'calc.error.beforeHire'
        : detail.code === 'TERMS_FROM_EXIT_CASE'
          ? 'terms.error.fromExitCase'
          : detail.code === 'TOO_LONG'
            ? 'form.tooLong'
            : 'form.invalid';
  }
  return errors;
}

/**
 * `/eos/new[?employee=]` — the end-of-service calculator: employee, reason, last working day →
 * the server calculates and SAVES A DRAFT (decision E2: the backend has no unsaved preview), then
 * the settlement page shows the breakdown, recalculates, sends for approval and prints.
 */
export function EosCalculatorPage() {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const permissions = usePermissions();
  const search = useLocationSearch();
  const directory = useEmployeeDirectory({ activeOnly: true });
  const [values, setValues] = useState<CalculatorValues>(() => ({ ...EMPTY_CALCULATOR, employee_id: readCalculatorQuery(search).employee ?? '' }));
  const [errors, setErrors] = useState<CalculatorErrors>({});
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [payrollBusy, setPayrollBusy] = useState(false);
  const [conflict, setConflict] = useState(false);
  const [busy, setBusy] = useState(false);
  const formRef = useRef<HTMLFormElement>(null);

  if (!permissions.can(PERMISSION.eosManage)) return <DeniedState />;

  const set = <K extends keyof CalculatorValues>(key: K, value: CalculatorValues[K]) => {
    setValues((current) => ({ ...current, [key]: value }));
    setConflict(false);
  };

  const focusFirstError = () =>
    requestAnimationFrame(() => formRef.current?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus());

  async function calculate(event: FormEvent) {
    event.preventDefault();
    const hire = directory.byId.get(values.employee_id)?.hire_date ?? null;
    const next = validateCalculator(values, hire);
    setErrors(next);
    setPayrollBusy(false);
    setConflict(false);
    if (Object.keys(next).length > 0) {
      focusFirstError();
      return;
    }
    setBusy(true);
    setFailure(null);
    const outcome = await callApi(() =>
      eosApi.create(client, {
        employee_id: values.employee_id,
        termination_type: values.termination_type as TerminationType,
        last_working_day: values.last_working_day,
        note: values.note.trim() || null,
      }),
    );
    setBusy(false);
    if (outcome.ok) {
      navigate(`${EOS_PATHS.settlement(outcome.data.id)}?new=1`);
      return;
    }
    if (isPayrollBusy(outcome.failure)) {
      setPayrollBusy(true);
      return;
    }
    if (outcome.failure.code === 'CONFLICT') {
      setConflict(true);
      return;
    }
    const fields = eosFieldErrors(outcome.failure.details);
    if (Object.keys(fields).length > 0) {
      setErrors(fields);
      focusFirstError();
    } else setFailure(outcome.failure);
  }

  return (
    <>
      <PageHeader
        title={t('calc.title')}
        subtitle={t('calc.subtitle')}
        actions={
          <Link href={EOS_PATHS.list} className="text-sm text-primary underline-offset-4 hover:underline">
            {t('calc.back')}
          </Link>
        }
      />
      <form ref={formRef} noValidate onSubmit={(event) => void calculate(event)} className="flex flex-col gap-4 lg:max-w-3xl">
        {Object.keys(errors).length > 0 ? (
          <InlineMessage tone="danger" role="alert">
            {t('form.summary')}
          </InlineMessage>
        ) : null}
        <div className="grid gap-4 sm:grid-cols-2">
          <Field label={t('calc.employee')} required error={errors.employee_id ? t(errors.employee_id) : undefined}>
            {(control) => (
              <EmployeeSelect
                control={control}
                employees={directory.list}
                value={values.employee_id}
                onChange={(id) => set('employee_id', id)}
                placeholder={directory.people.state.status === 'loading' ? t('calc.loadingEmployees') : t('calc.pickEmployee')}
              />
            )}
          </Field>
          <Field label={t('calc.type')} required error={errors.termination_type ? t(errors.termination_type) : undefined}>
            {(control) => <TerminationSelect control={control} value={values.termination_type} onChange={(type) => set('termination_type', type)} />}
          </Field>
          <Field label={t('calc.endDate')} hint={t('calc.endDateHint')} required error={errors.last_working_day ? t(errors.last_working_day) : undefined}>
            {(control) => (
              <Input
                {...control}
                type="date"
                name="last_working_day"
                value={values.last_working_day}
                onChange={(event) => set('last_working_day', event.target.value)}
              />
            )}
          </Field>
          <Field label={t('calc.note')} hint={t('calc.noteHint', { max: NOTE_MAX })} error={errors.note ? t(errors.note) : undefined}>
            {(control) => <Input {...control} name="note" value={values.note} maxLength={NOTE_MAX} onChange={(event) => set('note', event.target.value)} />}
          </Field>
        </div>
        {values.termination_type ? <p className="text-sm text-muted-foreground">{t(`typeHint.${values.termination_type}`)}</p> : null}
        {failure ? <SaveFailureMessage failure={failure} /> : null}
        {payrollBusy ? (
          <InlineMessage tone="warning" role="alert">
            {t('salary.busy')}
          </InlineMessage>
        ) : null}
        {conflict ? (
          <InlineMessage tone="warning" role="alert">
            {t('calc.error.open')}{' '}
            <Link href={EOS_PATHS.list} className="underline underline-offset-4">
              {t('calc.openList')}
            </Link>
          </InlineMessage>
        ) : null}
        <p className="text-sm text-muted-foreground">{t('calc.savesDraft')}</p>
        <div>
          <Button type="submit" disabled={busy}>
            <CalculatorIcon aria-hidden="true" />
            {busy ? t('calc.calculating') : t('calc.calculate')}
          </Button>
        </div>
      </form>
    </>
  );
}

/** The termination reasons (shared by the calculator and the "change terms" dialog). */
export function TerminationSelect({
  control,
  value,
  onChange,
}: {
  control: FieldControlProps;
  value: TerminationType | '';
  onChange: (type: TerminationType) => void;
}) {
  const { t } = useEosTranslation();
  return (
    <Select {...control} name="termination_type" value={value} onChange={(event) => onChange(event.target.value as TerminationType)}>
      <option value="">{t('calc.pickType')}</option>
      {TERMINATION_TYPES.map((type) => (
        <option key={type} value={type}>
          {t(`type.${type}`)}
        </option>
      ))}
    </Select>
  );
}
