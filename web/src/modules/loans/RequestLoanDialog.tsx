import { useEffect, useRef, useState } from 'react';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { Button } from '@/components/ui/button';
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
  monthlyPlan,
  installmentPlan,
  installmentsText,
  parseCount,
  payrollConflictKey,
  requestRefusal,
  validateLoan,
} from './loansModel';
import { Choice } from './ChangeFields';
import { Money, useMonthLabel } from './loansUi';
import { ConsentQuestion } from './LoanConsent';
import type { EligibilityCheck, Loan, LoanPreview } from './loanTypes';
import { useLoanTypeName } from './useLoanTypeName';
import { useLoansTranslation } from './useLoansTranslation';

const SERVER_FIELD: Record<string, keyof LoanFormValues> = {
  employee_id: 'employee_id',
  principal: 'amount',
  installment_count: 'installments',
  monthly_amount: 'monthly',
  first_month: 'first_month',
  note: 'note',
  guarantor_names: 'guarantors',
};

const SERVER_CODE: Record<string, string> = {
  OUT_OF_RANGE: 'form.invalid',
  TOO_SMALL: 'request.error.monthlySmall',
  TOO_MANY_FOR_PRINCIPAL: 'request.error.tooMany',
  IN_THE_PAST: 'request.error.pastMonth',
  AFTER_EMPLOYMENT_END: 'request.error.afterEnd',
  INACTIVE: 'request.error.inactive',
  NOT_LINKED: 'request.error.notLinked',
  TOO_LONG: 'form.tooLong',
  LOCKED_MONTH: 'conflict.LOCKED_MONTH',
};

/** The employee stops typing for this long before the server is asked what the request would take. */
const PREVIEW_DELAY_MS = 500;

/**
 * Request a loan of one of the company's types that are offered: amount (SAR), number of monthly installments, first month,
 * note — with the installment plan shown as it is typed. `onBehalf` = HR files for an employee.
 * The request goes to approval at once (PENDING). When it takes more of the wage than the limit, the employee reads how
 * much and may give his consent: it belongs to exactly these values, and only his own request carries it (T-0228).
 */
export function RequestLoanDialog({
  onBehalf,
  ownId,
  employee,
  onClose,
  onCreated,
}: {
  onBehalf: boolean;
  /** The reader himself, when he asks for his own loan. */
  ownId?: string;
  /** Chosen before the dialog opened: the request is for him, shown by name and not changed here. */
  employee?: Pick<DirectoryEmployee, 'id' | 'full_name_ar' | 'full_name_en' | 'employee_code'>;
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
  const typeName = useLoanTypeName();
  const [typed, setTyped] = useState<LoanFormValues>(() => ({ ...EMPTY_LOAN_FORM, first_month: currentMonth, employee_id: employee?.id ?? '' }));
  /** The types are those of his legal entity, which the server knows; '' = nobody is chosen yet. */
  const borrower = onBehalf ? typed.employee_id : ownId;
  const types = useApiLoad(() => loansApi.types(client, { employee_id: borrower }), [client, borrower]);
  /** null = the first type on offer; '' = the chosen one is not taken any more, and he picks again. */
  const [picked, setPicked] = useState<string | null>(null);
  const offered = types.state.status === 'ready' ? types.state.data.items.filter((type) => type.offered) : [];
  const type = picked === null ? offered[0] : offered.find(({ id }) => id === picked);
  const values: LoanFormValues = { ...typed, loan_type_id: type?.id ?? '', kind: type?.kind ?? 'LOAN' };
  const [errors, setErrors] = useState<LoanFormErrors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  /** A refusal from payroll (T-0164) said in words: PAYROLL_BUSY / LOCKED_MONTH. */
  const [conflict, setConflict] = useState<string | null>(null);
  /** The rules of the loan policy that stand against the request as a whole. */
  const [rules, setRules] = useState<string[]>([]);

  const set = (key: keyof LoanFormValues, value: string) => setTyped((current) => ({ ...current, [key]: value }));
  const amount = parseSar(values.amount);
  const count = parseCount(installmentsText(values));
  const monthly = parseSar(values.monthly);
  const month = /^\d{4}-\d{2}$/.test(values.first_month);
  const byCount =
    amount && count && count <= MAX_INSTALLMENTS && month ? installmentPlan(amount, count, values.first_month) : [];

  const plan = values.by === 'count' ? byCount : amount && monthly && monthly <= amount && month ? monthlyPlan(amount, monthly, values.first_month) : [];

  const body = validateLoan(values, { onBehalf, currentMonth }).body;
  const key = body ? JSON.stringify(body) : null;
  const [preview, setPreview] = useState<{ key: string; data: LoanPreview } | null>(null);
  const [agreedTo, setAgreedTo] = useState<string | null>(null);
  const shown = preview && preview.key === key && preview.data.consent_required ? preview.data : null;
  const asked = useRef({ client, body });
  useEffect(() => {
    asked.current = { client, body };
  });
  useEffect(() => {
    if (!key) return;
    let active = true;
    const timer = window.setTimeout(() => {
      const { client: api, body: now } = asked.current;
      if (!now) return;
      // A refusal here is said when the request is sent.
      void callApi(() => loansApi.preview(api, now)).then((outcome) => {
        if (active && outcome.ok) setPreview({ key, data: outcome.data });
      });
    }, PREVIEW_DELAY_MS);
    return () => {
      active = false;
      window.clearTimeout(timer);
    };
  }, [key]);

  async function submit() {
    const { errors: next, body } = validateLoan(values, { onBehalf, currentMonth });
    setErrors(next);
    if (!body) return true;
    setSaving(true);
    setFailure(null);
    setConflict(null);
    setRules([]);
    let needed = preview?.key === key ? preview.data : null;
    if (!needed) {
      // Never sent before he could read that his consent is asked for.
      const before = await callApi(() => loansApi.preview(client, body));
      if (!before.ok) {
        setSaving(false);
        return refused(before.failure);
      }
      needed = before.data;
      setPreview({ key: JSON.stringify(body), data: needed });
      if (needed.consent_required) {
        setSaving(false);
        requestAnimationFrame(() => document.getElementById('loan-consent')?.focus());
        return false;
      }
    }
    const consent = !onBehalf && needed.consent_required && agreedTo === key ? { consent: true } : {};
    const outcome = await callApi(() => loansApi.request(client, { ...body, ...consent }));
    setSaving(false);
    if (outcome.ok) {
      onCreated(outcome.data);
      return false;
    }
    return refused(outcome.failure, needed.checks);
  }

  /** The type is not taken any more: the list is read again, and nothing else is picked for him. */
  async function pickAgain() {
    setPicked('');
    const now = await callApi(() => loansApi.types(client, { employee_id: borrower }));
    if (now.ok) types.setData(now.data);
  }

  function refused(problem: ApiFailure, checks?: readonly EligibilityCheck[]): boolean {
    const policy = requestRefusal(problem, checks);
    const fields: LoanFormErrors = { ...policy.fields };
    if (fields.loan_type_id) void pickAgain();
    setRules(policy.rules);
    for (const detail of problem.details) {
      const field = SERVER_FIELD[detail.field] ?? (detail.code === 'NOT_LINKED' ? 'amount' : undefined);
      if (field && !fields[field]) fields[field] = SERVER_CODE[detail.code] ?? 'form.invalid';
    }
    if (Object.keys(fields).length > 0) {
      setErrors(fields);
      return true;
    }
    if (policy.rules.length > 0) return false;
    const conflictKey = payrollConflictKey(problem);
    if (conflictKey) setConflict(conflictKey);
    else setFailure(problem);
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
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('request.submit')}
      submitDisabled={types.state.status !== 'ready' || offered.length === 0}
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
      <Field label={t('request.kind')} hint={type ? (type.description ?? t(`kindHint.${type.kind}`)) : undefined} required error={err('loan_type_id')}>
        {(control) => (
          <Select
            {...control}
            name="loan_type"
            // Before somebody is chosen the types would be those of nobody's legal entity.
            disabled={offered.length === 0 || (onBehalf && !typed.employee_id)}
            value={type?.id ?? ''}
            onChange={(event) => {
              setPicked(event.target.value);
              setErrors((before) => ({ ...before, loan_type_id: undefined }));
            }}
          >
            {type ? null : <option value="">{t(types.state.status === 'loading' ? 'request.typesLoading' : 'request.pickType')}</option>}
            {offered.map((one) => (
              <option key={one.id} value={one.id}>
                {typeName({ loan_type: one, kind: one.kind })}
              </option>
            ))}
          </Select>
        )}
      </Field>
      {types.state.status === 'failed' ? (
        <InlineMessage tone="warning" role="alert">
          <p>{t('request.typesFailed')}</p>
          <Button type="button" size="sm" variant="outline" className="mt-2 max-sm:h-11" onClick={types.reload}>
            {t('request.typesRetry')}
          </Button>
        </InlineMessage>
      ) : types.state.status === 'ready' && offered.length === 0 ? (
        <InlineMessage role="status">{t('request.typesNone')}</InlineMessage>
      ) : null}
      <Field label={t('request.amount')} required error={err('amount')}>
        {(control) => <Input {...control} name="amount" inputMode="decimal" dir="ltr" value={values.amount} onChange={(event) => set('amount', event.target.value)} />}
      </Field>
      <Choice
        label={t('request.by.title')}
        name="plan_by"
        options={(['count', 'amount'] as const).map((key) => ({ key, label: t(`request.by.${key}`) }))}
        value={values.by}
        onChange={(by) => {
          set('by', by);
          setErrors((before) => ({ ...before, installments: undefined, monthly: undefined }));
        }}
      />
      {values.by === 'count' ? (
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
      ) : (
        <Field label={t('request.monthly')} hint={t('request.monthlyHint')} required error={err('monthly')}>
          {(control) => <Input {...control} name="monthly" inputMode="decimal" dir="ltr" value={values.monthly} onChange={(event) => set('monthly', event.target.value)} />}
        </Field>
      )}
      <Field label={t('request.firstMonth')} required error={err('first_month')}>
        {(control) => (
          <Input {...control} type="month" name="first_month" min={currentMonth} value={values.first_month} onChange={(event) => set('first_month', event.target.value)} />
        )}
      </Field>
      <Field label={t('request.note')} hint={t('request.noteHint', { max: NOTE_MAX })} error={err('note')}>
        {(control) => <Input {...control} name="note" maxLength={NOTE_MAX} value={values.note} onChange={(event) => set('note', event.target.value)} />}
      </Field>
      <Field label={t('words.guarantors')} hint={t('words.guarantorsHint')} error={err('guarantors')}>
        {(control) => <Input {...control} name="guarantors" maxLength={NOTE_MAX} value={values.guarantors} onChange={(event) => set('guarantors', event.target.value)} />}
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
      <div aria-live="polite" className="empty:hidden">
        {shown ? (
          <ConsentQuestion preview={shown} own={!onBehalf} agreed={agreedTo === key} onAgree={(agreed) => setAgreedTo(agreed ? key : null)} />
        ) : null}
      </div>
      {rules.length > 0 ? (
        <InlineMessage tone="danger" role="alert">
          <p>{t('request.policy.title')}</p>
          <ul className="mt-1 flex list-disc flex-col gap-1 ps-5">
            {rules.map((rule) => (
              <li key={rule}>{t(rule)}</li>
            ))}
          </ul>
        </InlineMessage>
      ) : null}
      {conflict ? (
        <InlineMessage tone="warning" role="alert">
          {t(conflict)}
        </InlineMessage>
      ) : null}
    </FormDialog>
  );
}
