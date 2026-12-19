import { useEffect, useState } from 'react';
import { addDays } from '@datropix/date-utils';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type ClientResult, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import {
  OVERTIME_DAYS_AHEAD,
  type OvertimeField,
  type OvertimeValues,
  PROBLEM_FIELD,
  fieldsOf,
  minutesOf,
  offerOf,
  readRefusal,
  validateOvertime,
} from './overtimeRequestModel';
import { type OvertimeRequestPolicy, POLICY_PROBLEM_FIELD, multiplierText } from './policies/policyModel';
import { isRealDay } from './shortAbsenceModel';
import { timeApi } from './timeApi';
import { type Errors, REASON_MAX } from './timeModel';
import type { OvertimeRequest, OvertimeRequestPreview } from './timeTypes';
import { useDuration } from './timeUi';
import { useTimeTranslation } from './useTimeTranslation';

/** A number field changes with every key: the server is asked once the typing stops. */
const SETTLE_MS = 300;

function useSettled<T>(value: T): T {
  const [settled, setSettled] = useState(value);
  useEffect(() => {
    const id = window.setTimeout(() => setSettled(value), SETTLE_MS);
    return () => window.clearTimeout(id);
  }, [value]);
  return settled;
}

const NOTHING: ClientResult<null> = { data: null, response: new Response() };

/**
 * Ask for the overtime of one day, before or after it is worked (T-0207 slice 2). While the form is filled the
 * server says what attendance counted on the day, whether it counts overtime at all, and how an approval reaches
 * the salary. Nothing is stored before sending. `employeeId` + `employeeName`: HR for somebody else.
 */
export function OvertimeRequestDialog({
  date,
  employeeId,
  employeeName,
  onClose,
  onSubmitted,
}: {
  date?: string | null;
  employeeId?: string;
  employeeName?: string;
  onClose: () => void;
  onSubmitted: (request: OvertimeRequest) => void;
}) {
  const { t } = useTimeTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const duration = useDuration();
  const today = useTodayCivilDate();
  const [values, setValues] = useState<OvertimeValues>({ work_date: date ?? today, hours: '', minutes: '', reason: '' });
  const [errors, setErrors] = useState<Errors<OvertimeField>>({});
  const [general, setGeneral] = useState<string[]>([]);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);

  const askable = isRealDay(values.work_date) && values.work_date <= addDays(today, OVERTIME_DAYS_AHEAD) ? values.work_date : '';
  const day = useApiLoad<OvertimeRequestPreview | null>(
    () => (askable ? timeApi.previewOvertimeRequest(client, { work_date: askable, employee_id: employeeId }) : Promise.resolve(NOTHING)),
    [client, askable, employeeId],
  );
  // For one render after the day changed the hook still holds the old day.
  const shownDay = day.state.status === 'ready' && day.state.data?.work_date === askable ? day.state.data : null;
  const typed = minutesOf(values);
  const settled = useSettled(shownDay && !shownDay.problem && typed !== null && typed >= 1 && typed <= 1440 ? typed : null);
  const check = useApiLoad<OvertimeRequestPreview | null>(
    () =>
      askable && settled !== null
        ? timeApi.previewOvertimeRequest(client, { work_date: askable, minutes: settled, employee_id: employeeId })
        : Promise.resolve(NOTHING),
    [client, askable, settled, employeeId],
  );
  // The answer counts only for the minutes that are in the form now.
  const answer = settled !== null && settled === typed && check.state.status === 'ready' && check.state.data?.work_date === askable ? check.state.data : null;
  const shown = answer ?? shownDay;
  const problem = shown?.problem ?? null;
  // His overtime policy is asked only when the day itself allows overtime (T-0237).
  const policyProblem = problem ? null : (shown?.policy_problem ?? null);
  const policyPlace = policyProblem ? POLICY_PROBLEM_FIELD[policyProblem] : null;

  function set(field: OvertimeField, value: string) {
    setValues((prev) => ({ ...prev, [field]: value }));
    setErrors((prev) => ({ ...prev, [field]: undefined, ...(field === 'hours' || field === 'minutes' ? { hours: undefined, minutes: undefined } : {}) }));
    setGeneral([]);
  }

  async function submit(): Promise<boolean> {
    setFailure(null);
    setGeneral([]);
    const found = validateOvertime(values, today);
    setErrors(found);
    const minutes = minutesOf(values);
    if (Object.keys(found).length > 0 || minutes === null) return true;
    if (problem) {
      setErrors({ [PROBLEM_FIELD[problem]]: `time:overtime.refused.${problem}` });
      return true;
    }
    // NO_POLICY stays shown above the fields; the others mark their field.
    if (policyProblem && policyPlace) {
      if (policyPlace !== 'general') setErrors({ [policyPlace]: `time:overtime.refused.${policyProblem}` });
      return true;
    }
    setSaving(true);
    const body = { work_date: values.work_date, minutes, reason: values.reason.trim(), ...(employeeId ? { employee_id: employeeId } : {}) };
    const outcome = await callApi(() => timeApi.submitOvertimeRequest(client, body));
    setSaving(false);
    if (outcome.ok) {
      onSubmitted(outcome.data);
      return false;
    }
    const refusal = readRefusal(outcome.failure.details);
    const onFields = Object.keys(refusal.errors).length > 0;
    setErrors(refusal.errors);
    setGeneral(refusal.general);
    if (onFields || refusal.general.length > 0) {
      // Another request or a leave came in between: what is shown is read again.
      day.reload();
      check.reload();
    } else setFailure(outcome.failure);
    return onFields;
  }

  const shownProblem = (field: OvertimeField) => {
    if (problem) return PROBLEM_FIELD[problem] === field ? `time:overtime.refused.${problem}` : undefined;
    return policyProblem && policyPlace === field ? `time:overtime.refused.${policyProblem}` : undefined;
  };
  const noPolicy = policyProblem && policyPlace === 'general' && !general.includes(`time:overtime.refused.${policyProblem}`);
  const error = (field: OvertimeField) => {
    const key = errors[field] ?? shownProblem(field);
    return key ? t(key) : undefined;
  };

  let dayHint = askable ? dates.civil(askable) : undefined;
  if (dayHint && day.state.status === 'loading') dayHint = `${dayHint} · ${t('overtime.form.readingDay')}`;
  const worked = shownDay?.worked_minutes ?? null;

  return (
    <FormDialog
      title={employeeName ? t('overtime.form.titleFor', { name: employeeName }) : t('overtime.form.title')}
      description={t('overtime.form.description')}
      saving={saving}
      failure={failure}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('overtime.form.submit')}
      stickyActions
    >
      {general.map((key) => (
        <InlineMessage key={key} tone="danger" role="alert">
          {t(key)}
        </InlineMessage>
      ))}
      {noPolicy ? (
        <InlineMessage tone="danger" role="alert">
          {t(`overtime.refused.${policyProblem}`)}
        </InlineMessage>
      ) : null}
      <Field label={t('overtime.form.work_date')} required hint={dayHint} error={error('work_date')}>
        {(control) => (
          <Input
            {...control}
            type="date"
            dir="ltr"
            name="work_date"
            max={addDays(today, OVERTIME_DAYS_AHEAD)}
            value={values.work_date}
            onChange={(event) => set('work_date', event.target.value)}
          />
        )}
      </Field>
      {day.state.status === 'failed' ? (
        <InlineMessage tone="warning">
          <p>{t('overtime.form.dayFailed')}</p>
          <Button type="button" size="sm" variant="outline" className="mt-2 text-foreground" onClick={day.reload}>
            {t('common.retry')}
          </Button>
        </InlineMessage>
      ) : shownDay && !shownDay.problem ? (
        <div className="flex flex-col items-start gap-2 text-sm">
          <p>{worked === null ? t('overtime.form.notOver') : t('overtime.form.worked', { value: duration(worked) })}</p>
          {worked !== null && worked > 0 ? (
            <Button
              type="button"
              size="sm"
              variant="outline"
              className="max-sm:h-11"
              aria-pressed={typed === worked}
              onClick={() => setValues((prev) => ({ ...prev, ...fieldsOf(worked) }))}
            >
              {t('overtime.form.useWorked', { value: duration(worked) })}
            </Button>
          ) : null}
        </div>
      ) : null}
      <fieldset className="flex flex-col gap-2">
        <legend className="mb-1 text-sm font-medium">{t('overtime.form.amount')}</legend>
        <div className="grid grid-cols-2 gap-4">
          {(['hours', 'minutes'] as const).map((field) => (
            <Field key={field} label={t(`overtime.form.${field}`)} error={error(field)}>
              {(control) => (
                <Input
                  {...control}
                  name={field}
                  inputMode="numeric"
                  dir="ltr"
                  autoComplete="off"
                  className="max-w-32"
                  value={values[field]}
                  onChange={(event) => set(field, event.target.value)}
                />
              )}
            </Field>
          ))}
        </div>
        <p className="text-xs text-muted-foreground">
          {shown?.min_minutes ? t('overtime.form.amountHintMin', { min: duration(shown.min_minutes) }) : t('overtime.form.amountHint')}
        </p>
      </fieldset>
      {shown && !problem && shown.policy ? <PolicyFacts policy={shown.policy} /> : null}
      <Outcome
        shown={shown}
        asked={answer && !policyProblem ? typed : null}
        checking={settled !== null && !answer && check.state.status !== 'failed'}
      />
      <Field label={t('overtime.form.reason')} required hint={t('overtime.form.reasonHint', { max: REASON_MAX })} error={error('reason')}>
        {(control) => (
          <textarea
            {...control}
            name="reason"
            rows={2}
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

/** The overtime policy the request is checked against: its name, what an hour pays, what is left of its limits. */
function PolicyFacts({ policy }: { policy: OvertimeRequestPolicy }) {
  const { t } = useTimeTranslation();
  const duration = useDuration();
  const premium = Math.round((policy.multiplier_bp - 10_000) / 100);
  return (
    <section aria-label={t('overtime.policy.title')} className="flex flex-col gap-1 rounded-card border border-border bg-muted px-3 py-2 text-sm">
      <p className="font-medium">{t('overtime.policy.name', { name: policy.name ?? t('overtime.policy.default') })}</p>
      <p>{t('overtime.policy.rate', { rate: multiplierText(policy.multiplier_bp), premium })}</p>
      <p>
        {policy.remaining_minutes === null
          ? t('overtime.policy.noLimit')
          : t('overtime.policy.remaining', { value: duration(policy.remaining_minutes) })}
      </p>
    </section>
  );
}

/** Before sending: what the sheet will offer, whether the pattern pays it anyway, how it reaches the salary. */
function Outcome({ shown, asked, checking }: { shown: OvertimeRequestPreview | null; asked: number | null; checking: boolean }) {
  const { t } = useTimeTranslation();
  const duration = useDuration();
  if (!shown || shown.problem === 'NOT_COUNTED' || shown.problem === 'ON_LEAVE' || shown.problem === 'ALREADY_ASKED') return null;
  const offer = asked === null ? null : offerOf(asked, shown.worked_minutes);
  return (
    <div className="flex flex-col gap-3" aria-live="polite">
      {asked !== null && !shown.problem ? (
        <p className="text-sm">
          {offer === null
            ? t('overtime.form.offerLater', { asked: duration(asked) })
            : offer < asked
              ? t('overtime.form.offerLess', { offer: duration(offer), asked: duration(asked) })
              : t('overtime.form.offer', { offer: duration(offer) })}
        </p>
      ) : checking ? (
        <p className="text-sm text-muted-foreground">{t('short.form.checking')}</p>
      ) : null}
      {shown.counted_without_request ? <InlineMessage tone="info">{t('overtime.form.byPattern')}</InlineMessage> : null}
      <InlineMessage tone={shown.effect === 'SHEET' ? 'info' : 'warning'}>
        <p>{t(`overtime.effect.${shown.effect}`)}</p>
        <p className="mt-1">{t('overtime.form.notPayment')}</p>
      </InlineMessage>
    </div>
  );
}
