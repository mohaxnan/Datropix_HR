import { useEffect, useState } from 'react';
import { addDays } from '@datropix/date-utils';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type ClientResult, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { timeApi } from './timeApi';
import {
  type Hours,
  PROBLEM_FIELD,
  SHORT_DAYS_AHEAD,
  type ShortAbsenceField,
  type ShortAbsenceValues,
  edgesOf,
  hasFixedTimes,
  hoursOf,
  isRealDay,
  monthUse,
  readRefusal,
  validateShortAbsence,
} from './shortAbsenceModel';
import { type Errors, REASON_MAX } from './timeModel';
import type { ShortAbsence, ShortAbsencePeriod, ShortAbsencePreview } from './timeTypes';
import { ClockRange, useDuration, useMonthLabel } from './timeUi';
import { useTimeTranslation } from './useTimeTranslation';

/** A time field changes with every key: the server is asked once the typing stops. */
const SETTLE_MS = 300;

function useSettled(value: string): string {
  const [settled, setSettled] = useState(value);
  useEffect(() => {
    const id = window.setTimeout(() => setSettled(value), SETTLE_MS);
    return () => window.clearTimeout(id);
  }, [value]);
  return settled;
}

const NOTHING: ClientResult<null> = { data: null, response: new Response() };
const NO_PERIODS: readonly ShortAbsencePeriod[] = [];

/**
 * Ask to be away for some hours of one work day (T-0207). While the form is filled the server says what the
 * hours cover, what is left of the month's limit and what an approval would do; nothing is stored before sending.
 * `employeeId` + `employeeName`: HR for somebody else; omitted = for myself.
 */
export function ShortAbsenceDialog({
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
  onSubmitted: (absence: ShortAbsence) => void;
}) {
  const { t } = useTimeTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const today = useTodayCivilDate();
  const [values, setValues] = useState<ShortAbsenceValues>({ work_date: date ?? today, from: '', to: '', reason: '' });
  const [errors, setErrors] = useState<Errors<ShortAbsenceField>>({});
  const [general, setGeneral] = useState<string[]>([]);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);

  const askable = isRealDay(values.work_date) && values.work_date <= addDays(today, SHORT_DAYS_AHEAD) ? values.work_date : '';
  const day = useApiLoad<ShortAbsencePreview | null>(
    () => (askable ? timeApi.previewShortAbsence(client, { work_date: askable, employee_id: employeeId }) : Promise.resolve(NOTHING)),
    [client, askable, employeeId],
  );
  // For one render after the day changed the hook still holds the old day.
  const schedule = day.state.status === 'ready' && day.state.data?.work_date === askable ? day.state.data : null;
  const periods = schedule?.periods ?? NO_PERIODS;
  const hours = hoursOf(values, periods);

  const typed = useSettled(schedule && hours && !schedule.problem ? `${hours.starts_at}|${hours.ends_at}` : '');
  const [starts_at = '', ends_at = ''] = typed.split('|');
  const check = useApiLoad<ShortAbsencePreview | null>(
    () =>
      askable && starts_at && ends_at
        ? timeApi.previewShortAbsence(client, { work_date: askable, starts_at, ends_at, employee_id: employeeId })
        : Promise.resolve(NOTHING),
    [client, askable, starts_at, ends_at, employeeId],
  );
  // The answer counts only for the hours that are in the form now.
  const current = hours !== null && typed === `${hours.starts_at}|${hours.ends_at}`;
  const answer = current && check.state.status === 'ready' && check.state.data?.work_date === askable ? check.state.data : null;
  const problem = answer?.problem ?? schedule?.problem ?? null;

  function set(field: ShortAbsenceField, value: string) {
    setValues((prev) => ({ ...prev, [field]: value }));
    setErrors((prev) => ({ ...prev, [field]: undefined }));
    setGeneral([]);
  }

  async function submit(): Promise<boolean> {
    setFailure(null);
    setGeneral([]);
    let known: Hours | null = hours;
    if (!schedule && askable) {
      // Sent before the day was read: where the night ends depends on it.
      const read = await callApi(() => timeApi.previewShortAbsence(client, { work_date: askable, employee_id: employeeId }));
      known = hoursOf(values, read.ok ? read.data.periods : NO_PERIODS);
    }
    const found = validateShortAbsence(values, today, known);
    setErrors(found);
    if (Object.keys(found).length > 0 || !known) return true;
    if (problem) {
      const field = PROBLEM_FIELD[problem];
      if (field) setErrors({ [field]: `time:short.refused.${problem}` });
      return field !== null;
    }
    setSaving(true);
    const body = { work_date: values.work_date, ...known, reason: values.reason.trim(), ...(employeeId ? { employee_id: employeeId } : {}) };
    const outcome = await callApi(() => timeApi.submitShortAbsence(client, body));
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
      // Another request or a new limit came in between: what is shown is read again.
      day.reload();
      check.reload();
    } else setFailure(outcome.failure);
    return onFields;
  }

  const shownProblem = (field: ShortAbsenceField) => (problem && PROBLEM_FIELD[problem] === field ? `time:short.refused.${problem}` : undefined);
  const error = (field: ShortAbsenceField) => {
    const key = errors[field] ?? shownProblem(field);
    return key ? t(key) : undefined;
  };
  const edges = edgesOf(periods);

  let dayHint = askable ? dates.civil(askable) : undefined;
  if (dayHint && day.state.status === 'loading') dayHint = `${dayHint} · ${t('short.form.readingDay')}`;

  return (
    <FormDialog
      title={employeeName ? t('short.form.titleFor', { name: employeeName }) : t('short.form.title')}
      description={t('short.form.description')}
      saving={saving}
      failure={failure}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('short.form.submit')}
      stickyActions
    >
      {general.map((key) => (
        <InlineMessage key={key} tone="danger" role="alert">
          {t(key)}
        </InlineMessage>
      ))}
      <Field label={t('short.form.work_date')} required hint={dayHint} error={error('work_date')}>
        {(control) => (
          <Input
            {...control}
            type="date"
            dir="ltr"
            name="work_date"
            max={addDays(today, SHORT_DAYS_AHEAD)}
            value={values.work_date}
            onChange={(event) => set('work_date', event.target.value)}
          />
        )}
      </Field>
      {day.state.status === 'failed' ? (
        <InlineMessage tone="warning">
          <p>{t('short.form.dayFailed')}</p>
          <Button type="button" size="sm" variant="outline" className="mt-2 text-foreground" onClick={day.reload}>
            {t('common.retry')}
          </Button>
        </InlineMessage>
      ) : schedule && !schedule.problem ? (
        <p className="text-sm">
          {hasFixedTimes(periods) ? (
            <>
              {t('short.form.workTime')}{' '}
              {periods.map((period, index) => (
                <span key={period.starts_at}>
                  {index > 0 ? ' · ' : null}
                  <ClockRange from={period.starts_at} to={period.ends_at} />
                </span>
              ))}
            </>
          ) : (
            t('short.form.openDay')
          )}
        </p>
      ) : null}
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
        {(['from', 'to'] as const).map((field) => (
          <div key={field} className="flex flex-col items-start gap-2">
            <Field label={t(`short.form.${field}`)} required hint={t('short.form.timeHint')} error={error(field)} className="w-full">
              {(control) => (
                <Input {...control} type="time" dir="ltr" name={field} value={values[field]} onChange={(event) => set(field, event.target.value)} />
              )}
            </Field>
            {edges ? (
              <Button type="button" size="sm" variant="outline" className="max-sm:h-11" aria-pressed={values[field] === edges[field]} onClick={() => set(field, edges[field])}>
                {t(`short.form.edge_${field}`)} <bdi dir="ltr">{edges[field]}</bdi>
              </Button>
            ) : null}
          </div>
        ))}
      </div>
      <Outcome month={values.work_date.slice(0, 7)} schedule={schedule} answer={answer} checking={hours !== null && !answer && check.state.status !== 'failed'} />
      <Field label={t('short.form.reason')} required hint={t('short.form.reasonHint', { max: REASON_MAX })} error={error('reason')}>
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

/** Before sending: what the hours cover, what is left of the month, whether it warns or stops, what an approval does. */
function Outcome({
  month,
  schedule,
  answer,
  checking,
}: {
  month: string;
  schedule: ShortAbsencePreview | null;
  answer: ShortAbsencePreview | null;
  checking: boolean;
}) {
  const { t } = useTimeTranslation();
  const duration = useDuration();
  const monthLabel = useMonthLabel();
  const shown = answer ?? schedule;
  if (!shown || shown.problem === 'NOT_A_WORK_DAY') return null;
  const use = monthUse(shown);
  const stopped = shown.problem === 'MONTHLY_LIMIT';
  return (
    <div className="flex flex-col gap-3" aria-live="polite">
      <dl className="grid grid-cols-2 gap-x-6 gap-y-3 rounded-input border border-border p-3 text-sm">
        <div>
          <dt className="text-xs text-muted-foreground">{t('short.form.covers')}</dt>
          <dd className="font-semibold">{answer?.minutes ? duration(answer.minutes) : checking ? t('short.form.checking') : '—'}</dd>
        </div>
        <div>
          <dt className="text-xs text-muted-foreground">{t('short.limit.used', { month: monthLabel(month) })}</dt>
          <dd>{duration(use.used)}</dd>
        </div>
        {use.limit === null ? null : (
          <>
            <div>
              <dt className="text-xs text-muted-foreground">{t('short.limit.limit')}</dt>
              <dd>
                {duration(use.limit)}
                {shown.limit_stops === undefined ? null : (
                  <span className="block text-xs text-muted-foreground">{t(shown.limit_stops ? 'short.limit.stops' : 'short.limit.warns')}</span>
                )}
              </dd>
            </div>
            <div>
              <dt className="text-xs text-muted-foreground">{t(use.restAfter === null ? 'short.limit.left' : 'short.limit.leftAfter')}</dt>
              <dd className="font-semibold">{duration(use.restAfter ?? use.rest)}</dd>
            </div>
          </>
        )}
      </dl>
      {use.limit === null ? <p className="text-xs text-muted-foreground">{t('short.limit.none')}</p> : null}
      {answer && use.over > 0 ? (
        <InlineMessage tone={stopped ? 'danger' : 'warning'}>{t(stopped ? 'short.limit.stop' : 'short.limit.warn', { over: duration(use.over) })}</InlineMessage>
      ) : null}
      <InlineMessage tone={shown.effect === 'SHEET' ? 'info' : 'warning'}>
        <p>{t(`short.effect.${shown.effect}`)}</p>
      </InlineMessage>
    </div>
  );
}
