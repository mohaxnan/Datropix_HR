import { useState } from 'react';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useTodayCivilDate } from '@/lib/date';
import { FormDialog, usePick } from '@/modules/approvals/approvalsUi';
import type { DirectoryEmployee } from '@/modules/people/employeeDirectory';
import { monthOf } from '@/modules/leave/leaveModel';
import { parseSar } from '@/modules/payroll/payrollModel';
import { EmployeeSelect, useEmployeeDirectory } from '@/modules/time/timeUi';
import { loansApi } from './loansApi';
import {
  EMPTY_LOAN_FORM,
  type LoanFormErrors,
  type LoanFormValues,
  MAX_INSTALLMENTS,
  NOTE_MAX,
  installmentPlan,
  installmentsText,
  parseCount,
  payrollConflictKey,
  validateLoan,
} from './loansModel';
import { Money, useMonthLabel } from './loansUi';
import type { Loan, LoanKind } from './loanTypes';
import { useLoansTranslation } from './useLoansTranslation';

const SERVER_FIELD: Record<string, keyof LoanFormValues> = {
  employee_id: 'employee_id',
  kind: 'kind',
  principal: 'amount',
  installment_count: 'installments',
  first_month: 'first_month',
  note: 'note',
};

const SERVER_CODE: Record<string, string> = {
  OUT_OF_RANGE: 'form.invalid',
  TOO_MANY_FOR_PRINCIPAL: 'request.error.tooMany',
  IN_THE_PAST: 'request.error.pastMonth',
  AFTER_EMPLOYMENT_END: 'request.error.afterEnd',
  INACTIVE: 'request.error.inactive',
  NOT_LINKED: 'request.error.notLinked',
  TOO_LONG: 'form.tooLong',
  LOCKED_MONTH: 'conflict.LOCKED_MONTH',
};

/**
 * Request a loan or a salary advance: amount (SAR), number of monthly installments, first month,
 * note — with the installment plan shown as it is typed. `onBehalf` = HR files for an employee.
 * The request goes to approval at once (PENDING).
 */
export function RequestLoanDialog({
  onBehalf,
  employee,
  onClose,
  onCreated,
}: {
  onBehalf: boolean;
  /** Chosen before the dialog opened: the request is for him, shown by name and not changed here. */
  employee?: DirectoryEmployee;
  onClose: () => void;
  onCreated: (loan: Loan) => void;
}) {
  const { t } = useLoansTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const currentMonth = monthOf(today);
  const monthLabel = useMonthLabel();
  const directory = useEmployeeDirectory({ activeOnly: true });
  const pick = usePick();
  const employeeName = employee ? pick(employee.full_name_ar, employee.full_name_en) : '';
  const [values, setValues] = useState<LoanFormValues>(() => ({ ...EMPTY_LOAN_FORM, first_month: currentMonth, employee_id: employee?.id ?? '' }));
  const [errors, setErrors] = useState<LoanFormErrors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  /** A refusal from payroll (T-0164) said in words: PAYROLL_BUSY / LOCKED_MONTH. */
  const [conflict, setConflict] = useState<string | null>(null);

  const set = (key: keyof LoanFormValues, value: string) => setValues((current) => ({ ...current, [key]: value }));
  const amount = parseSar(values.amount);
  const count = parseCount(installmentsText(values));
  const plan =
    amount && count && count <= MAX_INSTALLMENTS && /^\d{4}-\d{2}$/.test(values.first_month) ? installmentPlan(amount, count, values.first_month) : [];

  async function submit() {
    const { errors: next, body } = validateLoan(values, { onBehalf, currentMonth });
    setErrors(next);
    if (!body) return true;
    setSaving(true);
    setFailure(null);
    setConflict(null);
    const outcome = await callApi(() => loansApi.request(client, body));
    setSaving(false);
    if (outcome.ok) {
      onCreated(outcome.data);
      return false;
    }
    const fields: LoanFormErrors = {};
    for (const detail of outcome.failure.details) {
      const key = SERVER_FIELD[detail.field] ?? (detail.code === 'NOT_LINKED' ? 'amount' : undefined);
      if (key) fields[key] = SERVER_CODE[detail.code] ?? 'form.invalid';
    }
    if (Object.keys(fields).length > 0) {
      setErrors(fields);
      return true;
    }
    const conflictKey = payrollConflictKey(outcome.failure);
    if (conflictKey) setConflict(conflictKey);
    else setFailure(outcome.failure);
    return false;
  }

  const err = (key: keyof LoanFormValues) => (errors[key] ? t(errors[key]!) : undefined);
  const first = plan[0];
  const last = plan[plan.length - 1];

  return (
    <FormDialog
      title={employee ? t('request.titleForName', { name: employeeName }) : onBehalf ? t('request.titleFor') : t('request.title')}
      description={t('request.hint')}
      saving={saving}
      failure={failure}
      hasErrors={Object.keys(errors).length > 0}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('request.submit')}
    >
      {onBehalf ? (
        <Field label={t('request.employee')} required error={err('employee_id')}>
          {(control) =>
            employee ? (
              <Input {...control} name="employee" readOnly className="bg-muted" value={`${employeeName} · ${employee.employee_code}`} />
            ) : (
              <EmployeeSelect
                control={control}
                employees={directory.list}
                value={values.employee_id}
                onChange={(id) => set('employee_id', id)}
                placeholder={t('request.pickEmployee')}
              />
            )
          }
        </Field>
      ) : null}
      <Field label={t('request.kind')} hint={t(`kindHint.${values.kind}`)} required error={err('kind')}>
        {(control) => (
          <Select {...control} name="kind" value={values.kind} onChange={(event) => set('kind', event.target.value as LoanKind)}>
            <option value="LOAN">{t('kind.LOAN')}</option>
            <option value="ADVANCE">{t('kind.ADVANCE')}</option>
          </Select>
        )}
      </Field>
      <Field label={t('request.amount')} required error={err('amount')}>
        {(control) => <Input {...control} name="amount" inputMode="decimal" dir="ltr" value={values.amount} onChange={(event) => set('amount', event.target.value)} />}
      </Field>
      <Field label={t('request.installments')} hint={t('request.installmentsHint', { max: MAX_INSTALLMENTS })} required error={err('installments')}>
        {(control) => (
          <Input
            {...control}
            name="installments"
            inputMode="numeric"
            dir="ltr"
            placeholder={values.kind === 'ADVANCE' ? '1' : undefined}
            value={values.installments}
            onChange={(event) => set('installments', event.target.value)}
          />
        )}
      </Field>
      <Field label={t('request.firstMonth')} required error={err('first_month')}>
        {(control) => (
          <Input {...control} type="month" name="first_month" min={currentMonth} value={values.first_month} onChange={(event) => set('first_month', event.target.value)} />
        )}
      </Field>
      <Field label={t('request.note')} hint={t('request.noteHint', { max: NOTE_MAX })} error={err('note')}>
        {(control) => <Input {...control} name="note" maxLength={NOTE_MAX} value={values.note} onChange={(event) => set('note', event.target.value)} />}
      </Field>
      <div aria-live="polite" className="rounded-card bg-muted p-3 text-sm">
        {first && last ? (
          <p>
            {t('request.plan', { count: plan.length, from: monthLabel(first.due_month), to: monthLabel(last.due_month) })}{' '}
            <Money halalas={first.amount} unit />
            {last.amount !== first.amount ? (
              <>
                {' '}
                {t('request.planLast')} <Money halalas={last.amount} unit />
              </>
            ) : null}
          </p>
        ) : (
          <p className="text-muted-foreground">{t('request.planEmpty')}</p>
        )}
      </div>
      {conflict ? (
        <InlineMessage tone="warning" role="alert">
          {t(conflict)}
        </InlineMessage>
      ) : null}
    </FormDialog>
  );
}
