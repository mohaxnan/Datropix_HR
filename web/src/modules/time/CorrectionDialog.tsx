import { useState } from 'react';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type ClientResult, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import {
  type CorrectionFormField,
  type CorrectionFormValues,
  type Errors,
  REASON_MAX,
  saudiTimeOf,
  serverFieldErrors,
  toCorrectionInput,
  validateCorrectionForm,
} from './timeModel';
import { policiesApi } from './policies/policiesApi';
import { type EffectiveTimePolicies, type PunchCorrectionRules, outsideWindow } from './policies/policyModel';
import { timeApi } from './timeApi';
import type { AttendanceCorrection, AttendanceDay } from './timeTypes';
import { useMyEmployee } from './timeUi';
import { useTimeTranslation } from './useTimeTranslation';

const FIELDS = ['work_date', 'check_in', 'check_out', 'reason', 'employee_id'] as const;

const NOTHING: ClientResult<null> = { data: null, response: new Response() };

/** The punch-correction policy of the employee (his own when `employeeId` is not given); null data = none known. */
function useCorrectionPolicy(employeeId: string | undefined) {
  const client = useApiClient();
  const me = useMyEmployee();
  const target = employeeId ?? (me.state.status === 'ready' ? me.state.data.employee_id : null);
  return useApiLoad<EffectiveTimePolicies | null>(
    () => (target ? policiesApi.effective(client, target) : Promise.resolve(NOTHING)),
    [client, target],
  );
}

/** What his policy allows, said before he sends (T-0237): how many days after the day, how many a month. */
function CorrectionPolicyNote({ name, rules }: { name: string | null; rules: PunchCorrectionRules }) {
  const { t } = useTimeTranslation();
  if (rules.submit_within_days === null && rules.monthly_requests === null) return null;
  return (
    <InlineMessage tone="info">
      <p>{t('correction.policy.name', { name: name ?? t('correction.policy.default') })}</p>
      {rules.submit_within_days !== null ? (
        <p>{rules.submit_within_days === 0 ? t('correction.policy.sameDay') : t('correction.policy.window', { n: rules.submit_within_days })}</p>
      ) : null}
      {rules.monthly_requests !== null ? <p>{t('correction.policy.cap', { n: rules.monthly_requests })}</p> : null}
    </InlineMessage>
  );
}

/**
 * Request an attendance correction: the real check-in / check-out of a day and why. It becomes an
 * approvals request (manager → HR, backend D6); once approved it replaces that side of the day.
 * `employeeId` + `employeeName`: on behalf of someone else; omitted = for myself.
 */
export function CorrectionDialog({
  day,
  workDate,
  employeeId,
  employeeName,
  note,
  onClose,
  onSubmitted,
}: {
  day?: AttendanceDay | null;
  workDate: string;
  employeeId?: string;
  employeeName?: string;
  /** Something to know before asking (the month's sheet is already confirmed). */
  note?: string;
  onClose: () => void;
  onSubmitted: (correction: AttendanceCorrection) => void;
}) {
  const { t } = useTimeTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const today = useTodayCivilDate();
  const [values, setValues] = useState<CorrectionFormValues>({
    work_date: workDate,
    check_in: day?.check_in ? saudiTimeOf(day.check_in) : '',
    check_out: day?.check_out ? saudiTimeOf(day.check_out) : '',
    reason: '',
  });
  const [errors, setErrors] = useState<Errors<CorrectionFormField>>({});
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [personError, setPersonError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const rules = useCorrectionPolicy(employeeId);
  const policy = rules.state.status === 'ready' ? (rules.state.data?.punch_correction ?? null) : null;

  function set<K extends keyof CorrectionFormValues>(field: K, value: CorrectionFormValues[K]) {
    setValues((prev) => ({ ...prev, [field]: value }));
    if (field in errors) setErrors((prev) => ({ ...prev, [field]: undefined }));
  }

  async function submit(): Promise<boolean> {
    const found = validateCorrectionForm(values, today);
    // The policy's window is said before sending; the server checks it again (and the monthly cap).
    if (!found.work_date && outsideWindow(policy?.rules, values.work_date, today)) found.work_date = 'time:error.OUTSIDE_WINDOW';
    setErrors(found);
    setFailure(null);
    setPersonError(null);
    if (Object.keys(found).length > 0) return true;
    setSaving(true);
    const outcome = await callApi(() => timeApi.submitCorrection(client, toCorrectionInput(values, employeeId)));
    setSaving(false);
    if (outcome.ok) {
      onSubmitted(outcome.data);
      return false;
    }
    const server = serverFieldErrors(outcome.failure.details, FIELDS, { check_in_at: 'check_in', check_out_at: 'check_out' });
    const { employee_id: employeeError, ...fieldErrors } = server;
    setErrors(fieldErrors);
    setPersonError(employeeError ?? null);
    setFailure(employeeError || Object.keys(fieldErrors).length > 0 ? null : outcome.failure);
    return Object.keys(fieldErrors).length > 0;
  }

  const error = (field: CorrectionFormField) => (errors[field] ? t(errors[field]!) : undefined);
  const outNextDay = Boolean(values.check_in && values.check_out && values.check_out <= values.check_in);

  return (
    <FormDialog
      title={employeeName ? t('correction.titleFor', { name: employeeName }) : t('correction.title')}
      description={t('correction.description')}
      saving={saving}
      failure={failure}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('correction.submit')}
    >
      {note ? <InlineMessage tone="info">{note}</InlineMessage> : null}
      {policy ? <CorrectionPolicyNote name={policy.name} rules={policy.rules} /> : null}
      {personError ? (
        <InlineMessage tone="danger" role="alert">
          {t(personError)}
        </InlineMessage>
      ) : null}
      <Field
        label={t('correction.field.work_date')}
        required
        hint={values.work_date ? dates.civil(values.work_date) : undefined}
        error={error('work_date')}
      >
        {(control) => (
          <Input
            {...control}
            type="date"
            dir="ltr"
            name="work_date"
            max={today}
            value={values.work_date}
            onChange={(event) => set('work_date', event.target.value)}
          />
        )}
      </Field>
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
        <Field label={t('correction.field.check_in')} hint={t('correction.field.timeHint')} error={error('check_in')}>
          {(control) => (
            <Input {...control} type="time" dir="ltr" name="check_in" value={values.check_in} onChange={(event) => set('check_in', event.target.value)} />
          )}
        </Field>
        <Field
          label={t('correction.field.check_out')}
          hint={outNextDay ? t('correction.field.nextDay') : t('correction.field.timeHint')}
          error={error('check_out')}
        >
          {(control) => (
            <Input {...control} type="time" dir="ltr" name="check_out" value={values.check_out} onChange={(event) => set('check_out', event.target.value)} />
          )}
        </Field>
      </div>
      <Field label={t('correction.field.reason')} required hint={t('correction.field.reasonHint', { max: REASON_MAX })} error={error('reason')}>
        {(control) => (
          <textarea
            {...control}
            name="reason"
            rows={3}
            maxLength={REASON_MAX}
            className="w-full rounded-input border border-input bg-card px-3 py-2 text-sm text-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background aria-invalid:border-danger-border"
            value={values.reason}
            onChange={(event) => set('reason', event.target.value)}
          />
        )}
      </Field>
    </FormDialog>
  );
}
