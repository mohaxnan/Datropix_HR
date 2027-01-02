import { PaperclipIcon } from 'lucide-react';
import { useEffect, useId, useState } from 'react';
import { Attachments, UNSENT_OWNER_TYPE, type UnsentFiles, noUnsentFiles, unsentIds } from '@/components/attachments';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { usePermissions } from '@/lib/permissions';
import { FormDialog, usePick } from '@/modules/approvals/approvalsUi';
import {
  type CalendarChoice,
  EMPTY_LEAVE_FORM,
  type Errors,
  type LeaveFormField,
  type LeaveFormValues,
  NOTE_MAX,
  type OfferedType,
  PAPER_FILES_MAX,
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
  settledRefusal,
  serverFieldErrors,
  toCivil,
  toLeaveRequestInput,
  validateLeaveForm,
  withHalfDay,
} from './leaveModel';
import { availabilityKey } from './balanceYearModel';
import { DAY_PARTS, halfDayRefusal, offersHalfDay } from './halfDayModel';
import { leaveApi } from './leaveApi';
import type { DayCountResult, DayPart, LeaveBalance, LeaveRequest } from './leaveTypes';
import { useHalfDayText } from './HalfDayUi';
import { useLawSourceText } from './leaveUi';
import {
  OUTSIDE_WINDOW_PERMISSION,
  WINDOW_REASON_MAX,
  startWindowOf,
  windowMiss,
  windowReasonError,
  windowReasonRefusal,
  windowSentence,
} from './requestWindowModel';
import { useCompanyLeaveSettings } from './useCompanyWindow';
import { useLeaveTranslation } from './useLeaveTranslation';

/** How long typing must pause before the day count is asked for. */
export const DAY_COUNT_DELAY_MS = 300;

type Count =
  | { status: 'idle' }
  | { status: 'loading' }
  | { status: 'ready'; data: DayCountResult }
  | { status: 'failed' }
  // T-0253: the half cannot be taken on that day (no shift, an open pattern…): the server's reason, said under the choice.
  | { status: 'refused'; key: string };

/**
 * Request leave: type, dates in Gregorian (date picker) or Hijri (typed, Umm al-Qura), the day count
 * from the server (working or calendar days per type, weekend + public holidays), an optional note.
 * T-0248 S4: the event date of a type with an event rule (its label per type), the law line under the type, the
 * server's rules R1–R7 / yearly limit / audience in words, one neutral sentence when a private type may not be
 * recorded for this employee.
 * T-0252 S2/S3 (u666-6): the server checks an annual (ACCRUAL) request against the balance for its dates: earned by its
 * last day, or the whole balance year of the last day when the company says so. The day count gives that very figure
 * and the rule (`available_x100`, `availability`, pending requests taken off), so the line and the warning are exact
 * under both rules; `balances` (today) only fills the line under the type.
 * `employeeId`: HR requesting for someone else (his balance is counted); omitted = for myself (`types` = the caller's
 * `requestable_types`).
 * T-0254 S1: the allowed start dates of the type (the caller's own from `requestable_types`, for someone else worked
 * out from the type and the company settings when readable) bound the date picker and are said under the type; a start
 * outside is refused with those dates. A holder of `leave.request.outside_window` recording for someone else gives a
 * reason instead (the server checks his reach; it asks for the reason itself when the form could not tell).
 * T-0253: a type that takes half days offers "whole days / first half / second half". A half is one day (no end date);
 * the day count is asked with the half, so the form shows the half's clock times from the employee's shift and half a
 * day, or the server's reason why that day cannot be cut.
 */
export function RequestLeaveDialog({
  types,
  balances,
  employeeId,
  employeeName,
  initialDate,
  onClose,
  onSubmitted,
}: {
  types: readonly OfferedType[];
  balances: readonly LeaveBalance[];
  employeeId?: string;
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
  const permissions = usePermissions();
  const today = useTodayCivilDate();
  const company = useCompanyLeaveSettings(!!employeeId);
  const partErrorId = useId();
  const typeInfoId = useId();
  const windowNoteId = useId();
  const lawSourceText = useLawSourceText();
  const halfText = useHalfDayText();
  // What the server said of the half when the request was sent; the day count says it earlier (`count` refused).
  const [partRefused, setPartRefused] = useState<string | null>(null);
  const [windowReason, setWindowReason] = useState('');
  const [reasonProblem, setReasonProblem] = useState<string | null>(null);
  // The server asked for a reason (the form could not tell the date was outside), or refused one (no right on him).
  const [reasonAsked, setReasonAsked] = useState(false);
  const [windowDenied, setWindowDenied] = useState(false);

  const code = values.leave_type_code;
  const chosenType = types.find((type) => type.code === code);
  const halfOffered = !!chosenType && offersHalfDay(chosenType, company.halfDay);
  // A half kept from another type is not sent with a type that takes whole days only.
  const part: DayPart | '' = halfOffered ? values.day_part : '';
  const asked = withHalfDay({ ...values, day_part: part });
  const range = formRange(asked);
  const rangeKey = range && code ? `${code}|${range.start}|${range.end}|${part}` : null;
  const accrual = chosenType?.balance_rule === 'ACCRUAL';

  useEffect(() => {
    if (!rangeKey) {
      setCount({ status: 'idle' });
      return;
    }
    const [leave_type_code, start_date, end_date, day_part] = rangeKey.split('|') as [string, string, string, DayPart | ''];
    let active = true;
    setCount({ status: 'loading' });
    const timer = window.setTimeout(() => {
      void callApi(() =>
        leaveApi.dayCount(client, { leave_type_code, start_date, end_date, employee_id: employeeId, day_part: day_part || undefined }),
      ).then((outcome) => {
        if (!active) return;
        if (outcome.ok) {
          setCount({ status: 'ready', data: outcome.data });
          return;
        }
        const refused = halfDayRefusal(outcome.failure.details);
        setCount(refused ? { status: 'refused', key: refused } : { status: 'failed' });
      });
    }, DAY_COUNT_DELAY_MS);
    return () => {
      active = false;
      window.clearTimeout(timer);
    };
  }, [client, rangeKey, employeeId]);

  function set<K extends keyof LeaveFormValues>(field: K, value: LeaveFormValues[K]) {
    setValues((prev) => ({ ...prev, [field]: value }));
    // Other dates or another type may be outside the settlement.
    setPersonError((prev) => (prev?.startsWith('leave:settled.') ? null : prev));
    if (field in errors) setErrors((prev) => ({ ...prev, [field]: undefined }));
    // Another date or type: what the server said about the window was about the old one.
    if (field === 'start_date' || field === 'leave_type_code') {
      setReasonAsked(false);
      setWindowDenied(false);
    }
    if (field === 'start_date' || field === 'leave_type_code' || field === 'day_part') setPartRefused(null);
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
    const found = validateLeaveForm(asked, eventRule);
    if (!found.start_date && miss && !askReason) found.start_date = `leave:error.${miss}_REQUEST_WINDOW`;
    setErrors(found);
    const paperFound = paperError(paper.files, needsPaper);
    setPaperProblem(paperFound);
    const reasonFound = askReason ? windowReasonError(windowReason) : null;
    setReasonProblem(reasonFound);
    setFailure(null);
    setPersonError(null);
    setPrivateDenied(false);
    setPartRefused(null);
    if (Object.keys(found).length > 0 || paperFound || reasonFound) return true;
    setSaving(true);
    const outcome = await callApi(() =>
      leaveApi.submitRequest(
        client,
        toLeaveRequestInput(asked, employeeId, unsentIds(paper.files), eventRule, askReason ? windowReason : null),
      ),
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
    const settled = settledRefusal(outcome.failure.details, !employeeId);
    setPersonError(employeeError ?? settled);
    const refusedPaper = paperRefusal(outcome.failure.details);
    setPaperProblem(refusedPaper);
    const refusedReason = windowReasonRefusal(outcome.failure.details);
    if (refusedReason) setReasonAsked(true);
    // Outside the window and not passed: the right does not reach this employee, so no reason can help.
    if (/^leave:error\.(BEFORE|AFTER)_REQUEST_WINDOW$/.test(fieldErrors.start_date ?? '')) {
      setWindowDenied(true);
      setReasonAsked(false);
    }
    setReasonProblem(refusedReason);
    const refusedPart = halfDayRefusal(outcome.failure.details);
    setPartRefused(refusedPart);
    setFailure(employeeError || settled ? null : outcome.failure);
    return Object.keys(fieldErrors).length > 0 || refusedPaper !== null || refusedReason !== null || refusedPart !== null;
  }

  const hijri = values.calendar === 'HIJRI';
  const selected = chosenType;
  const eventRule = selected?.event_rule ?? 'NONE';
  const startWindow = startWindowOf(selected, company.window, today);
  const partProblem = part ? (count.status === 'refused' ? count.key : partRefused) : null;
  const miss = windowMiss(toCivil(values.start_date, values.calendar), startWindow);
  const mayPass = !!employeeId && permissions.can(OUTSIDE_WINDOW_PERMISSION) && !windowDenied;
  const askReason = (miss !== null && mayPass) || reasonAsked;
  const allowed = windowSentence(startWindow);
  const windowLine = allowed
    ? `${t(`window.${allowed.form}`, { from: allowed.from ? dates.civil(allowed.from) : undefined, to: allowed.to ? dates.civil(allowed.to) : undefined })} ${t('window.today')}`
    : null;
  const error = (field: LeaveFormField) => {
    const key = errors[field];
    if (!key) return undefined;
    const said = refusalMessage(field, key, selected, !employeeId, startWindow);
    return t(said.key, {
      days: said.days === undefined ? undefined : t('common.days', { ...dayWords(said.days) }),
      from: said.from ? dates.civil(said.from) : undefined,
      to: said.to ? dates.civil(said.to) : undefined,
    });
  };
  const balance = balances.find((item) => item.leave_type_code === code && item.balance_rule === 'ACCRUAL');
  const counted = count.status === 'ready' ? count.data.days : null;
  // What the request takes from a balance: half a day for a half (its `days` stays 1, the counted date).
  const countedX100 = count.status === 'ready' ? (count.data.days_x100 ?? count.data.days * 100) : null;
  const countedText = countedX100 === null ? '' : formatDaysX100(countedX100);
  const half = count.status === 'ready' ? (count.data.half_day ?? null) : null;
  const paperRule = selected?.paper_after_days;
  const needsPaper = count.status === 'ready' && count.data.paper_required !== undefined ? count.data.paper_required : paperRequired(paperRule, counted);
  // Always in sight where a paper is usual or was chosen already; elsewhere one press away.
  const showPaper =
    !!selected && (paperAsked || needsPaper || typeof paperRule === 'number' || selected.balance_rule === 'SICK_TIERS' || paper.files.length > 0 || paperProblem !== null);
  // The balance for the dates in the form, as the server checks it; absent = not given (no right, other rule).
  const forDates = count.status === 'ready' && accrual ? (count.data.available_x100 ?? undefined) : undefined;
  const rule = count.status === 'ready' ? availabilityKey(count.data.availability) : 'ACCRUED';
  const short = needsMoreThan(countedX100 === null ? null : countedX100 / 100, forDates);
  const law = selected
    ? lawLineParts(selected).map((part) =>
        part.ref
          ? lawSourceText(part.ref)
          : t(part.key, {
              days: part.days === undefined ? undefined : t('common.days', { ...dayWords(part.days) }),
              pay: part.pay,
            }),
      )
    : [];

  const dateField = (
    field: 'start_date' | 'end_date' | 'event_date',
    label: string,
    required: boolean,
    rules: string[] = [],
    bounds: { min?: string; max?: string } = {},
    /** Ids of notes elsewhere on the form that are about this date. */
    described: string[] = [],
  ) => {
    const civil = toCivil(values[field], values.calendar);
    const hint = [civil ? dates.civil(civil) : hijri ? t('request.hijriHint') : null, ...rules].filter(Boolean).join(' · ');
    return (
      <Field label={label} required={required} hint={hint || undefined} error={error(field)}>
        {(control) => (
          <Input
            {...control}
            aria-describedby={[control['aria-describedby'], ...described].filter(Boolean).join(' ') || undefined}
            name={field}
            // Hijri dates are typed (browsers only have a Gregorian picker); both calendars show in the hint.
            type={hijri ? 'text' : 'date'}
            inputMode={hijri ? 'numeric' : undefined}
            placeholder={hijri ? '1448-07-01' : undefined}
            min={hijri ? undefined : bounds.min}
            max={hijri ? undefined : bounds.max}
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
      hasErrors={Object.values(errors).some(Boolean) || paperProblem !== null || reasonProblem !== null || partProblem !== null}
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
            aria-describedby={[control['aria-describedby'], selected ? typeInfoId : null].filter(Boolean).join(' ') || undefined}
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
        <div id={typeInfoId} className="-mt-2 flex flex-col gap-1 text-xs text-muted-foreground">
          {law.length > 0 ? <p className="font-medium text-foreground">{law.join(' · ')}</p> : null}
          <p>
            {t(`dayCount.${selected.day_count}`)}
            {balance && forDates === undefined ? ` · ${t('request.available', { days: t('common.days', { ...dayWords(formatDaysX100(balance.available_x100)) }) })}` : ''}
            {typeof paperRule === 'number' ? ` · ${paperRule === 0 ? t('types.paperAlways') : t('types.paperAfter', { days: t('common.days', { ...dayWords(paperRule) }) })}` : ''}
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
            ...eventRuleHints(selected).map((hint) =>
              t(hint.key, { days: hint.n === undefined ? undefined : t('common.days', { ...dayWords(hint.n) }) }),
            ),
          ])
        : null}
      {halfOffered ? (
        <fieldset className="flex flex-col gap-2">
          <legend className="mb-1 text-sm font-medium">{t('half.legend')}</legend>
          <div className="flex flex-wrap gap-x-4 gap-y-2">
            {(['', ...DAY_PARTS] as const).map((option) => (
              <label key={option || 'WHOLE'} className="inline-flex items-center gap-2 text-sm">
                <input
                  type="radio"
                  name="day_part"
                  value={option}
                  checked={part === option}
                  onChange={() => set('day_part', option)}
                  aria-invalid={partProblem && part === option ? true : undefined}
                  aria-describedby={partProblem && part === option ? partErrorId : undefined}
                  className="size-4 accent-primary"
                />
                {t(`half.choice.${option || 'WHOLE'}`)}
              </label>
            ))}
          </div>
          <p className="text-xs text-muted-foreground">{t(employeeId ? 'half.hintOf' : 'half.hintMine')}</p>
          {partProblem ? (
            <p id={partErrorId} role="alert" className="text-xs font-medium text-danger-fg">
              {t(partProblem)}
            </p>
          ) : null}
        </fieldset>
      ) : null}
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
        {dateField(
          'start_date',
          part ? t('half.day') : t('request.field.start_date'),
          true,
          windowLine ? [windowLine] : [],
          // The picker offers only the allowed days, unless the reader may pass them with a reason.
          mayPass ? {} : { min: startWindow.earliest ?? undefined, max: startWindow.latest ?? undefined },
          // u708-5: the note that a reason is now needed is read with the date that caused it.
          askReason ? [windowNoteId] : [],
        )}
        {part ? null : dateField('end_date', t('request.field.end_date'), true)}
      </div>
      {/* A status region stays mounted so that what appears in it is announced. Empty, it is taken out of the column:
          otherwise it is a flex child without height and the gap is there twice (u889-2). */}
      <div role="status" aria-live="polite" className="empty:absolute">
        {askReason ? (
          <InlineMessage tone="warning">
            <span id={windowNoteId}>{t(miss && mayPass ? 'window.outsideMayPass' : 'window.reasonAsked')}</span>
          </InlineMessage>
        ) : null}
      </div>
      {askReason ? (
        <div className="flex flex-col gap-3">
          <Field
            label={t('window.reason')}
            required
            hint={t('window.reasonHint', { max: WINDOW_REASON_MAX })}
            error={reasonProblem ? t(reasonProblem, { max: WINDOW_REASON_MAX }) : undefined}
          >
            {(control) => (
              <textarea
                {...control}
                name="outside_window_reason"
                rows={2}
                className="w-full rounded-input border border-input bg-card px-3 py-2 text-sm text-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background aria-invalid:border-danger-border"
                value={windowReason}
                onChange={(event) => {
                  setWindowReason(event.target.value);
                  setReasonProblem(null);
                }}
              />
            )}
          </Field>
        </div>
      ) : null}
      <div role="status" aria-live="polite" className="empty:absolute">
        {count.status === 'loading' ? (
          <p className="text-sm text-muted-foreground">{t('request.counting')}</p>
        ) : count.status === 'failed' ? (
          <p className="text-sm text-muted-foreground">{t('request.countFailed')}</p>
        ) : count.status === 'ready' ? (
          <InlineMessage tone={short ? 'warning' : 'info'}>
            <p className="font-medium">
              {selected?.balance_rule !== 'ACCRUAL'
                ? t('request.counted', { n: countedText })
                : employeeId
                  ? t('request.countedOf', { n: countedText, name: employeeName })
                  : t('request.countedMine', { n: countedText })}
            </p>
            <p className="text-xs">
              {half ? halfText(half) : t('request.countBreakdown', { working: count.data.working_days, calendar: count.data.calendar_days })}
            </p>
            {forDates !== undefined && range ? (
              <p className="text-xs">
                {t(`request.availableFor.${rule}`, {
                  date: dates.civil(range.end),
                  days: t('common.days', { ...dayWords(formatDaysX100(forDates)) }),
                })}
              </p>
            ) : accrual ? (
              <p className="text-xs">{t('request.balanceUnread')}</p>
            ) : null}
            {short ? <p className="mt-1 text-xs">{employeeId ? t(`request.overOf.${rule}`, { name: employeeName }) : t(`request.over.${rule}`)}</p> : null}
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
