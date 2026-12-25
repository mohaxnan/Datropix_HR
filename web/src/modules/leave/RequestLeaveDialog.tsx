import { PaperclipIcon } from 'lucide-react';
import { useEffect, useState } from 'react';
import { Attachments, UNSENT_OWNER_TYPE, type UnsentFiles, noUnsentFiles, unsentIds } from '@/components/attachments';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { FormDialog, usePick } from '@/modules/approvals/approvalsUi';
import {
  type CalendarChoice,
  EMPTY_LEAVE_FORM,
  type Errors,
  type LeaveFormField,
  type LeaveFormValues,
  NOTE_MAX,
  type OfferedType,
  accrualBalanceOf,
  PAPER_FILES_MAX,
  articleNumber,
  convertTyped,
  dayWords,
  eventKind,
  eventRuleHints,
  formRange,
  formatDaysX100,
  lawLineParts,
  needsMoreThan,
  paperError,
  paperRefusal,
  paperRequired,
  refusalMessage,
  serverFieldErrors,
  toCivil,
  toLeaveRequestInput,
  validateLeaveForm,
} from './leaveModel';
import { leaveApi } from './leaveApi';
import type { DayCountResult, LeaveBalance, LeaveRequest } from './leaveTypes';
import { useLeaveTranslation } from './useLeaveTranslation';

/** How long typing must pause before the day count is asked for. */
export const DAY_COUNT_DELAY_MS = 300;

type Count = { status: 'idle' } | { status: 'loading' } | { status: 'ready'; data: DayCountResult } | { status: 'failed' };
/** The balances read on the request's last day (T-0252 S2), for the dates they were read for. */
type LastDay = { key: string; items: readonly LeaveBalance[] } | null;

/**
 * Request leave: type, dates in Gregorian (date picker) or Hijri (typed, Umm al-Qura), the day count
 * from the server (working or calendar days per type, weekend + public holidays), an optional note.
 * T-0248 S4: the event date of a type with an event rule (its label per type), the law line under the type, the
 * server's rules R1–R7 / yearly limit / audience in words, one neutral sentence when a private type may not be
 * recorded for this employee.
 * T-0252 S2: the server checks an annual (ACCRUAL) request against the balance on its last day (accrued by then, or the
 * whole service year when the company says so), so the form reads the balances `as_of` the last day and warns against
 * that figure; `balances` (today) only fills the line under the type.
 * `employeeId`: HR requesting for someone else; omitted = for myself (`types` = the caller's `requestable_types`,
 * `ownEmployeeId` = whose balance is read on the last day).
 */
export function RequestLeaveDialog({
  types,
  balances,
  employeeId,
  ownEmployeeId,
  employeeName,
  initialDate,
  onClose,
  onSubmitted,
}: {
  types: readonly OfferedType[];
  balances: readonly LeaveBalance[];
  employeeId?: string;
  /** My own employee id when requesting for myself: the balance on the last day is read for it. */
  ownEmployeeId?: string;
  employeeName?: string;
  /** Starts with this one day filled in (the attendance sheet records a leave for an absent day). */
  initialDate?: string;
  onClose: () => void;
  onSubmitted: (request: LeaveRequest) => void;
}) {
  const { t } = useLeaveTranslation();
  const client = useApiClient();
  const pick = usePick();
  const dates = useDateFormatters();
  const [values, setValues] = useState<LeaveFormValues>({
    ...EMPTY_LEAVE_FORM,
    leave_type_code: types.length === 1 ? types[0]!.code : '',
    ...(initialDate ? { start_date: initialDate, end_date: initialDate } : {}),
  });
  const [errors, setErrors] = useState<Errors<LeaveFormField>>({});
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);
  const [count, setCount] = useState<Count>({ status: 'idle' });
  const [personError, setPersonError] = useState<string | null>(null);
  const [privateDenied, setPrivateDenied] = useState(false);
  // Sent while the form is still open; the request takes them over (T-0208).
  const [paper, setPaper] = useState<UnsentFiles>(noUnsentFiles);
  const [paperAsked, setPaperAsked] = useState(false);
  const [paperProblem, setPaperProblem] = useState<string | null>(null);

  const range = formRange(values);
  const code = values.leave_type_code;
  const rangeKey = range && code ? `${code}|${range.start}|${range.end}` : null;
  const whose = employeeId ?? ownEmployeeId;
  const accrual = types.find((type) => type.code === code)?.balance_rule === 'ACCRUAL';
  const lastDayKey = whose && range && accrual ? `${whose}|${range.end}` : null;
  const [lastDay, setLastDay] = useState<LastDay>(null);

  useEffect(() => {
    if (!rangeKey) {
      setCount({ status: 'idle' });
      return;
    }
    const [leave_type_code, start_date, end_date] = rangeKey.split('|') as [string, string, string];
    let active = true;
    setCount({ status: 'loading' });
    const timer = window.setTimeout(() => {
      void callApi(() => leaveApi.dayCount(client, { leave_type_code, start_date, end_date })).then((outcome) => {
        if (active) setCount(outcome.ok ? { status: 'ready', data: outcome.data } : { status: 'failed' });
      });
    }, DAY_COUNT_DELAY_MS);
    return () => {
      active = false;
      window.clearTimeout(timer);
    };
  }, [client, rangeKey]);

  useEffect(() => {
    if (!lastDayKey) return;
    const [id, asOf] = lastDayKey.split('|') as [string, string];
    let active = true;
    const timer = window.setTimeout(() => {
      // Unreadable (no right, network): the form just has no last-day line and no warning; the server still checks.
      void callApi(() => leaveApi.balances(client, id, asOf)).then((outcome) => {
        if (active) setLastDay(outcome.ok ? { key: lastDayKey, items: outcome.data.items } : null);
      });
    }, DAY_COUNT_DELAY_MS);
    return () => {
      active = false;
      window.clearTimeout(timer);
    };
  }, [client, lastDayKey]);

  function set<K extends keyof LeaveFormValues>(field: K, value: LeaveFormValues[K]) {
    setValues((prev) => ({ ...prev, [field]: value }));
    if (field in errors) setErrors((prev) => ({ ...prev, [field]: undefined }));
  }

  function switchCalendar(calendar: CalendarChoice) {
    setValues((prev) => ({
      ...prev,
      calendar,
      start_date: convertTyped(prev.start_date, prev.calendar, calendar),
      end_date: convertTyped(prev.end_date, prev.calendar, calendar),
      event_date: convertTyped(prev.event_date, prev.calendar, calendar),
    }));
    setErrors((prev) => ({ ...prev, start_date: undefined, end_date: undefined, event_date: undefined }));
  }

  async function submit(): Promise<boolean> {
    const found = validateLeaveForm(values, eventRule);
    setErrors(found);
    const paperFound = paperError(paper.files, needsPaper);
    setPaperProblem(paperFound);
    setFailure(null);
    setPersonError(null);
    setPrivateDenied(false);
    if (Object.keys(found).length > 0 || paperFound) return true;
    setSaving(true);
    const outcome = await callApi(() =>
      leaveApi.submitRequest(client, toLeaveRequestInput(values, employeeId, unsentIds(paper.files), eventRule)),
    );
    setSaving(false);
    if (outcome.ok) {
      onSubmitted(outcome.data);
      return false;
    }
    // s592-6: a private type for an employee outside the caller's paper circle is one 403 for every case; one neutral
    // sentence, never a hint whether she has another leave.
    if (outcome.failure.kind === 'denied' && employeeId && selected?.private) {
      setPrivateDenied(true);
      return false;
    }
    const server = serverFieldErrors(outcome.failure.details, ['leave_type_code', 'event_date', 'start_date', 'end_date', 'note', 'employee_id'] as const);
    const { employee_id: employeeError, ...fieldErrors } = server;
    setErrors(fieldErrors);
    // "Your user is not linked to an employee" / "inactive" belong to no field: shown instead of the generic failure.
    setPersonError(employeeError ?? null);
    const refusedPaper = paperRefusal(outcome.failure.details);
    setPaperProblem(refusedPaper);
    setFailure(employeeError ? null : outcome.failure);
    return Object.keys(fieldErrors).length > 0 || refusedPaper !== null;
  }

  const hijri = values.calendar === 'HIJRI';
  const selected = types.find((type) => type.code === code);
  const eventRule = selected?.event_rule ?? 'NONE';
  const error = (field: LeaveFormField) => {
    const key = errors[field];
    if (!key) return undefined;
    const said = refusalMessage(field, key, selected, !employeeId);
    return t(said.key, { n: said.n, days: said.days === undefined ? undefined : t('common.days', { ...dayWords(said.days) }) });
  };
  const balance = balances.find((item) => item.leave_type_code === code && item.balance_rule === 'ACCRUAL');
  const counted = count.status === 'ready' ? count.data.days : null;
  const paperRule = selected?.paper_after_days;
  const needsPaper = count.status === 'ready' && count.data.paper_required !== undefined ? count.data.paper_required : paperRequired(paperRule, counted);
  // Always in sight where a paper is usual or was chosen already; elsewhere one press away.
  const showPaper =
    !!selected && (paperAsked || needsPaper || typeof paperRule === 'number' || selected.balance_rule === 'SICK_TIERS' || paper.files.length > 0 || paperProblem !== null);
  // Only the figure read for the dates in the form: a stale answer for other dates is never shown.
  const byLastDay = lastDayKey && lastDay?.key === lastDayKey ? accrualBalanceOf(lastDay.items, code) : undefined;
  const short = needsMoreThan(counted, byLastDay?.available_x100);
  const law = selected
    ? lawLineParts(selected).map((part) =>
        t(part.key, {
          ref: part.ref ? (articleNumber(part.ref) ? t('request.law.article', { n: articleNumber(part.ref) }) : part.ref) : undefined,
          days: part.days === undefined ? undefined : t('common.days', { ...dayWords(part.days) }),
          pay: part.pay,
        }),
      )
    : [];

  const dateField = (field: 'start_date' | 'end_date' | 'event_date', label: string, required: boolean, rules: string[] = []) => {
    const civil = toCivil(values[field], values.calendar);
    const hint = [civil ? dates.civil(civil) : hijri ? t('request.hijriHint') : null, ...rules].filter(Boolean).join(' ');
    return (
      <Field label={label} required={required} hint={hint || undefined} error={error(field)}>
        {(control) => (
          <Input
            {...control}
            name={field}
            // Hijri dates are typed (browsers only have a Gregorian picker); both calendars show in the hint.
            type={hijri ? 'text' : 'date'}
            inputMode={hijri ? 'numeric' : undefined}
            placeholder={hijri ? '1448-07-01' : undefined}
            dir="ltr"
            value={values[field]}
            onChange={(event) => set(field, event.target.value)}
          />
        )}
      </Field>
    );
  };

  return (
    <FormDialog
      title={employeeName ? t('request.titleFor', { name: employeeName }) : t('request.title')}
      description={t('request.description')}
      saving={saving}
      failure={failure}
      hasErrors={Object.values(errors).some(Boolean) || paperProblem !== null}
      stickyActions
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('request.submit')}
    >
      {personError ? (
        <InlineMessage tone="danger" role="alert">
          {t(personError)}
        </InlineMessage>
      ) : null}
      {privateDenied ? (
        <InlineMessage tone="danger" role="alert">
          {t('request.privateDenied')}
        </InlineMessage>
      ) : null}
      <Field label={t('request.field.leave_type_code')} required error={error('leave_type_code')}>
        {(control) => (
          <Select
            {...control}
            name="leave_type_code"
            value={code}
            onChange={(event) => {
              set('leave_type_code', event.target.value);
              setPrivateDenied(false);
              setErrors((prev) => ({ ...prev, event_date: undefined }));
            }}
          >
            <option value="">{t('request.chooseType')}</option>
            {types.map((type) => (
              <option key={type.code} value={type.code}>
                {pick(type.name_ar, type.name_en)}
              </option>
            ))}
          </Select>
        )}
      </Field>
      {selected ? (
        <div className="-mt-2 flex flex-col gap-1 text-xs text-muted-foreground">
          {law.length > 0 ? <p className="font-medium text-foreground">{law.join(' · ')}</p> : null}
          <p>
            {t(`dayCount.${selected.day_count}`)}
            {balance ? ` · ${t('request.available', { n: formatDaysX100(balance.available_x100) })}` : ''}
            {typeof paperRule === 'number' ? ` · ${paperRule === 0 ? t('types.paperAlways') : t('types.paperAfter', { n: paperRule })}` : ''}
          </p>
          {!employeeId && selected.min_notice_days ? (
            <p>{t('request.notice', { days: t('common.days', { ...dayWords(selected.min_notice_days) }) })}</p>
          ) : null}
          {selected.private ? <p>{t(employeeId ? 'request.privateOf' : 'request.privateMine')}</p> : null}
        </div>
      ) : null}
      <fieldset className="flex flex-col gap-2">
        <legend className="mb-1 text-sm font-medium">{t('request.field.calendar')}</legend>
        <div className="flex flex-wrap gap-4">
          {(['GREGORIAN', 'HIJRI'] as const).map((calendar) => (
            <label key={calendar} className="inline-flex items-center gap-2 text-sm">
              <input
                type="radio"
                name="calendar"
                value={calendar}
                checked={values.calendar === calendar}
                onChange={() => switchCalendar(calendar)}
                className="size-4 accent-primary"
              />
              {t(`request.calendar.${calendar}`)}
            </label>
          ))}
        </div>
      </fieldset>
      {selected && eventRule !== 'NONE'
        ? dateField('event_date', t(`request.event.${eventKind(selected.code)}`), eventRule === 'REQUIRED', [
            ...(eventRule === 'OPTIONAL' ? [t('request.event.optional')] : []),
            ...eventRuleHints(selected).map((hint) => t(hint.key, { n: hint.n })),
          ])
        : null}
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
        {dateField('start_date', t('request.field.start_date'), true)}
        {dateField('end_date', t('request.field.end_date'), true)}
      </div>
      <div role="status" aria-live="polite">
        {count.status === 'loading' ? (
          <p className="text-sm text-muted-foreground">{t('request.counting')}</p>
        ) : count.status === 'failed' ? (
          <p className="text-sm text-muted-foreground">{t('request.countFailed')}</p>
        ) : count.status === 'ready' ? (
          <InlineMessage tone={short ? 'warning' : 'info'}>
            <p className="font-medium">
              {selected?.balance_rule !== 'ACCRUAL'
                ? t('request.counted', { n: count.data.days })
                : employeeId
                  ? t('request.countedOf', { n: count.data.days, name: employeeName })
                  : t('request.countedMine', { n: count.data.days })}
            </p>
            <p className="text-xs">
              {t('request.countBreakdown', { working: count.data.working_days, calendar: count.data.calendar_days })}
            </p>
            {byLastDay && range ? (
              <p className="text-xs">
                {t('request.availableByLastDay', { date: dates.civil(range.end), n: formatDaysX100(byLastDay.available_x100) })}
              </p>
            ) : null}
            {short ? <p className="mt-1 text-xs">{employeeId ? t('request.overBalanceOf', { name: employeeName }) : t('request.overBalance')}</p> : null}
          </InlineMessage>
        ) : null}
      </div>
      {showPaper ? (
        <Attachments
          ownerType={UNSENT_OWNER_TYPE}
          ownerId={paper.owner}
          title={t('paper.field')}
          help={`${t(needsPaper ? 'paper.needed' : 'paper.optional')} ${employeeId ? t('paper.audienceOf', { name: employeeName }) : t('paper.audienceMine')}`}
          required={needsPaper}
          error={paperProblem ? t(paperProblem) : undefined}
          max={PAPER_FILES_MAX}
          onFilesChange={(files) => {
            if (JSON.stringify(files) === JSON.stringify(paper.files)) return;
            setPaper((prev) => ({ ...prev, files }));
            setPaperProblem(null);
          }}
        />
      ) : selected ? (
        <Button type="button" variant="outline" className="self-start max-sm:h-11" onClick={() => setPaperAsked(true)}>
          <PaperclipIcon aria-hidden="true" />
          {t('paper.addOptional')}
        </Button>
      ) : null}
      <Field label={t('request.field.note')} hint={t('request.noteHint', { max: NOTE_MAX })} error={error('note')}>
        {(control) => (
          <textarea
            {...control}
            name="note"
            rows={3}
            maxLength={NOTE_MAX}
            className="w-full rounded-input border border-input bg-card px-3 py-2 text-sm text-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background aria-invalid:border-danger-border"
            value={values.note}
            onChange={(event) => set('note', event.target.value)}
          />
        )}
      </Field>
    </FormDialog>
  );
}
