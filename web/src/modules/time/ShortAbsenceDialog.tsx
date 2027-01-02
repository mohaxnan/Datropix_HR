import { useEffect, useId, useState } from 'react';
import { addDays } from '@datropix/date-utils';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type ClientResult, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { DayEffectFigures, ExcusePolicyFacts, ExcuseProblemMessage } from './ShortAbsenceParts';
import { timeApi } from './timeApi';
import {
  EXCUSE_PROBLEM_PLACE,
  type Hours,
  PROBLEM_FIELD,
  REASON_KINDS,
  SHORT_DAYS_AHEAD,
  type ShortAbsenceField,
  type ShortAbsenceValues,
  edgesOf,
  excuseProblemKey,
  hasFixedTimes,
  hoursOf,
  isRealDay,
  monthUse,
  readRefusal,
  validateShortAbsence,
  wholeDayProblem,
} from './shortAbsenceModel';
import { type Errors, REASON_MAX } from './timeModel';
import type { ExcusePolicyProblem, ExcuseReasonKind, ShortAbsence, ShortAbsencePeriod, ShortAbsencePreview } from './timeTypes';
import { ClockRange, useDuration, useMonthLabel } from './timeUi';
import { useTimeTranslation } from './useTimeTranslation';

/** What is asked for: hours of the day, or the whole of it. */
const SPANS = ['hours', 'whole'] as const;
type Span = (typeof SPANS)[number];
/** Stands for the two times while the whole day is asked for. */
const WHOLE = 'whole';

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
 * Ask to be away for some hours of one work day (T-0207), or for the whole of it (T-0237: `whole_day`, no times). While the form is filled the server says what the
 * hours cover, what is left of the month's limit and what an approval would do; nothing is stored before sending.
 * Since T-0237 slice 2 the request names its kind of reason (personal / work): the employee's excuse policy limits
 * each apart, and the preview answers with that policy, what it leaves, why it would refuse, and the day's minutes
 * before and after an approval.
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
  const [span, setSpan] = useState<Span>('hours');
  const whole = span === 'whole';
  const [errors, setErrors] = useState<Errors<ShortAbsenceField>>({});
  const [general, setGeneral] = useState<string[]>([]);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);
  const [reasonKind, setReasonKind] = useState<ExcuseReasonKind>('PERSONAL');
  /** The excuse policy's refusal of the request as it was sent; gone with the next change of the form. */
  const [sentProblem, setSentProblem] = useState<ExcusePolicyProblem | null>(null);
  const reasonKindId = useId();
  const spanId = useId();

  const askable = isRealDay(values.work_date) && values.work_date <= addDays(today, SHORT_DAYS_AHEAD) ? values.work_date : '';
  const day = useApiLoad<ShortAbsencePreview | null>(
    () => (askable ? timeApi.previewShortAbsence(client, { work_date: askable, employee_id: employeeId }) : Promise.resolve(NOTHING)),
    [client, askable, employeeId],
  );
  // For one render after the day changed the hook still holds the old day.
  const schedule = day.state.status === 'ready' && day.state.data?.work_date === askable ? day.state.data : null;
  const periods = schedule?.periods ?? NO_PERIODS;
  const hours = hoursOf(values, periods);

  const inForm = whole ? WHOLE : hours ? `${hours.starts_at}|${hours.ends_at}` : '';
  const typed = useSettled(schedule && !schedule.problem ? inForm : '');
  const [starts_at = '', ends_at = ''] = typed.split('|');
  const asked = typed === WHOLE ? { whole_day: true } : starts_at && ends_at ? { starts_at, ends_at } : null;
  const check = useApiLoad<ShortAbsencePreview | null>(
    () =>
      askable && asked
        ? timeApi.previewShortAbsence(client, { work_date: askable, ...asked, employee_id: employeeId, reason_kind: reasonKind })
        : Promise.resolve(NOTHING),
    [client, askable, typed, employeeId, reasonKind],
  );
  // The answer counts only for what is in the form now.
  const current = inForm !== '' && typed === inForm;
  const checked = current && check.state.status === 'ready' && check.state.data?.work_date === askable ? check.state.data : null;
  // For one render after the kind of reason changed the hook still holds the answer for the other kind.
  const answer = checked && (checked.reason_kind ?? reasonKind) === reasonKind ? checked : null;
  const problem = answer?.problem ?? schedule?.problem ?? null;
  // His excuse policy is said only when the day and the hours themselves can be asked for.
  const policyProblem = problem ? null : (sentProblem ?? answer?.policy_problem ?? null);
  const policyPlace = policyProblem ? EXCUSE_PROBLEM_PLACE[policyProblem] : null;
  const remaining = answer?.policy?.remaining ?? null;
  const kind = whole ? 'FULL_DAY' : answer?.kind;
  // The whole day has no time field: a refusal of it stands at the choice itself. A day that is no work day is said at the day.
  const wholeProblem = whole && !schedule?.problem ? wholeDayProblem(problem) : null;

  function set(field: ShortAbsenceField, value: string) {
    setValues((prev) => ({ ...prev, [field]: value }));
    setErrors((prev) => ({ ...prev, [field]: undefined }));
    setGeneral([]);
    setSentProblem(null);
  }

  function chooseSpan(next: Span) {
    setSpan(next);
    setErrors((prev) => ({ ...prev, from: undefined, to: undefined }));
    setGeneral([]);
    setSentProblem(null);
  }

  function chooseReasonKind(kind: ExcuseReasonKind) {
    setReasonKind(kind);
    setGeneral([]);
    setSentProblem(null);
  }

  async function submit(): Promise<boolean> {
    setFailure(null);
    setGeneral([]);
    setSentProblem(null);
    let known: Hours | null = hours;
    if (!whole && !schedule && askable) {
      // Sent before the day was read: where the night ends depends on it.
      const read = await callApi(() => timeApi.previewShortAbsence(client, { work_date: askable, employee_id: employeeId }));
      known = hoursOf(values, read.ok ? read.data.periods : NO_PERIODS);
    }
    const found = validateShortAbsence(values, today, known, whole);
    setErrors(found);
    if (Object.keys(found).length > 0 || (!whole && !known)) return true;
    // Said already at the choice of the whole day.
    if (wholeProblem) return false;
    if (problem) {
      const field = PROBLEM_FIELD[problem];
      if (field) setErrors({ [field]: `time:short.refused.${problem}` });
      return field !== null;
    }
    const refusedByPolicy = answer?.policy_problem ?? null;
    if (refusedByPolicy) {
      // Said already where it belongs (the field, the kind of reason, or with the figures): nothing is sent.
      const place = EXCUSE_PROBLEM_PLACE[refusedByPolicy];
      return (!whole && place === 'from') || place === 'work_date';
    }
    setSaving(true);
    const body = {
      work_date: values.work_date,
      ...(whole ? { whole_day: true } : known),
      reason: values.reason.trim(),
      reason_kind: reasonKind,
      ...(employeeId ? { employee_id: employeeId } : {}),
    };
    const outcome = await callApi(() => timeApi.submitShortAbsence(client, body));
    setSaving(false);
    if (outcome.ok) {
      onSubmitted(outcome.data);
      return false;
    }
    const refusal = readRefusal(outcome.failure.details, whole);
    const onFields = Object.keys(refusal.errors).length > 0;
    setErrors(refusal.errors);
    setGeneral(refusal.general);
    setSentProblem(refusal.policy);
    if (onFields || refusal.general.length > 0 || refusal.policy) {
      // Another request or a new limit came in between: what is shown is read again.
      day.reload();
      check.reload();
    } else setFailure(outcome.failure);
    const policyField = refusal.policy ? EXCUSE_PROBLEM_PLACE[refusal.policy] : null;
    return onFields || (!whole && policyField === 'from') || policyField === 'work_date';
  }

  const shownProblem = (field: ShortAbsenceField) =>
    problem && !wholeProblem && PROBLEM_FIELD[problem] === field
      ? `time:short.refused.${problem}`
      : policyProblem && policyPlace === field
        ? `time:${excuseProblemKey(policyProblem, kind)}`
        : undefined;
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
            t(whole ? 'short.form.openDayWhole' : 'short.form.openDay')
          )}
        </p>
      ) : null}
      <fieldset className="flex flex-col gap-1" aria-describedby={whole ? `${spanId}-hint` : undefined}>
        <legend className="text-sm font-medium">{t('short.form.span')}</legend>
        <div className="flex flex-wrap gap-x-6">
          {SPANS.map((option) => (
            <label key={option} className="flex min-h-(--control-height) items-center gap-2 text-sm">
              <input type="radio" name="span" className="size-4 accent-primary" checked={span === option} onChange={() => chooseSpan(option)} />
              {t(`short.form.spans.${option}`)}
            </label>
          ))}
        </div>
        {whole ? (
          <p id={`${spanId}-hint`} className="text-xs text-muted-foreground">
            {t('short.form.wholeHint')}
          </p>
        ) : null}
        {wholeProblem ? (
          <InlineMessage tone="danger" role="alert">
            {t(wholeProblem)}
          </InlineMessage>
        ) : null}
        {whole && policyProblem && policyPlace === 'from' ? <ExcuseProblemMessage problem={policyProblem} remaining={remaining} kind={kind} /> : null}
      </fieldset>
      {whole ? null : (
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
      )}
      <fieldset className="flex flex-col gap-1" aria-describedby={`${reasonKindId}-hint`}>
        <legend className="text-sm font-medium">{t('short.form.reasonKind')}</legend>
        <div className="flex flex-wrap gap-x-6">
          {REASON_KINDS.map((kind) => (
            <label key={kind} className="flex min-h-(--control-height) items-center gap-2 text-sm">
              <input type="radio" name="reason_kind" className="size-4 accent-primary" checked={reasonKind === kind} onChange={() => chooseReasonKind(kind)} />
              {t(`short.reasonKind.${kind}`)}
            </label>
          ))}
        </div>
        <p id={`${reasonKindId}-hint`} className="text-xs text-muted-foreground">
          {t('short.form.reasonKindHint')}
        </p>
        {policyProblem && policyPlace === 'reason_kind' ? <ExcuseProblemMessage problem={policyProblem} remaining={remaining} kind={kind} /> : null}
      </fieldset>
      <Outcome
        month={values.work_date.slice(0, 7)}
        schedule={schedule}
        answer={answer}
        whole={whole}
        checking={inForm !== '' && !answer && !schedule?.problem && check.state.status !== 'failed'}
        refused={policyProblem !== null || wholeProblem !== null}
      />
      {policyProblem && policyPlace === null ? <ExcuseProblemMessage problem={policyProblem} remaining={remaining} kind={kind} /> : null}
      {answer?.day_effect && !policyProblem ? <DayEffectFigures effect={answer.day_effect} month={values.work_date.slice(0, 7)} /> : null}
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
  whole,
  checking,
  refused,
}: {
  month: string;
  schedule: ShortAbsencePreview | null;
  answer: ShortAbsencePreview | null;
  whole: boolean;
  checking: boolean;
  /** The excuse policy or the day refuses the request: what an approval would do is not said, nothing can be approved (u878-3). */
  refused: boolean;
}) {
  const { t } = useTimeTranslation();
  const duration = useDuration();
  const monthLabel = useMonthLabel();
  const shown = answer ?? schedule;
  if (!shown || schedule?.problem === 'NOT_A_WORK_DAY') return null;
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
      {answer?.policy ? <ExcusePolicyFacts policy={answer.policy} /> : null}
      {refused ? null : (
        <InlineMessage tone={shown.effect === 'SHEET' ? 'info' : 'warning'}>
          <p>{t(whole && shown.effect === 'SHEET' ? 'short.effect.SHEET_WHOLE' : `short.effect.${shown.effect}`)}</p>
        </InlineMessage>
      )}
    </div>
  );
}
