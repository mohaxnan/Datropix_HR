import { useEffect, useState } from 'react';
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
  convertTyped,
  formRange,
  formatDaysX100,
  serverFieldErrors,
  toCivil,
  toLeaveRequestInput,
  validateLeaveForm,
} from './leaveModel';
import { leaveApi } from './leaveApi';
import type { DayCountResult, LeaveBalance, LeaveRequest, LeaveType } from './leaveTypes';
import { useLeaveTranslation } from './useLeaveTranslation';

/** How long typing must pause before the day count is asked for. */
export const DAY_COUNT_DELAY_MS = 300;

type Count = { status: 'idle' } | { status: 'loading' } | { status: 'ready'; data: DayCountResult } | { status: 'failed' };

/**
 * Request leave: type, dates in Gregorian (date picker) or Hijri (typed, Umm al-Qura), the day count
 * from the server (working or calendar days per type, weekend + public holidays), an optional note.
 * `employeeId`: HR requesting for someone else; omitted = for myself.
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
  types: readonly LeaveType[];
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

  const range = formRange(values);
  const code = values.leave_type_code;
  const rangeKey = range && code ? `${code}|${range.start}|${range.end}` : null;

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
    }));
    setErrors((prev) => ({ ...prev, start_date: undefined, end_date: undefined }));
  }

  async function submit(): Promise<boolean> {
    const found = validateLeaveForm(values);
    setErrors(found);
    setFailure(null);
    setPersonError(null);
    if (Object.keys(found).length > 0) return true;
    setSaving(true);
    const outcome = await callApi(() => leaveApi.submitRequest(client, toLeaveRequestInput(values, employeeId)));
    setSaving(false);
    if (outcome.ok) {
      onSubmitted(outcome.data);
      return false;
    }
    const server = serverFieldErrors(outcome.failure.details, ['leave_type_code', 'start_date', 'end_date', 'note', 'employee_id'] as const);
    const { employee_id: employeeError, ...fieldErrors } = server;
    setErrors(fieldErrors);
    // "Your user is not linked to an employee" / "inactive" belong to no field: shown instead of the generic failure.
    setPersonError(employeeError ?? null);
    setFailure(employeeError ? null : outcome.failure);
    return Object.keys(fieldErrors).length > 0;
  }

  const error = (field: LeaveFormField) => (errors[field] ? t(errors[field]!) : undefined);
  const hijri = values.calendar === 'HIJRI';
  const selected = types.find((type) => type.code === code);
  const balance = balances.find((item) => item.leave_type_code === code && item.balance_rule === 'ACCRUAL');
  const counted = count.status === 'ready' ? count.data.days : null;
  const short = balance && counted !== null && counted * 100 > balance.available_x100;

  const dateField = (field: 'start_date' | 'end_date') => {
    const civil = toCivil(values[field], values.calendar);
    return (
      <Field
        label={t(`request.field.${field}`)}
        required
        hint={civil ? dates.civil(civil) : hijri ? t('request.hijriHint') : undefined}
        error={error(field)}
      >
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
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('request.submit')}
    >
      {personError ? (
        <InlineMessage tone="danger" role="alert">
          {t(personError)}
        </InlineMessage>
      ) : null}
      <Field label={t('request.field.leave_type_code')} required error={error('leave_type_code')}>
        {(control) => (
          <Select {...control} name="leave_type_code" value={code} onChange={(event) => set('leave_type_code', event.target.value)}>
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
        <p className="-mt-2 text-xs text-muted-foreground">
          {t(`dayCount.${selected.day_count}`)}
          {selected.max_days ? ` · ${t('request.maxDays', { n: selected.max_days })}` : ''}
          {balance ? ` · ${t('request.available', { n: formatDaysX100(balance.available_x100) })}` : ''}
        </p>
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
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
        {dateField('start_date')}
        {dateField('end_date')}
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
            {short ? <p className="mt-1 text-xs">{employeeId ? t('request.overBalanceOf', { name: employeeName }) : t('request.overBalance')}</p> : null}
          </InlineMessage>
        ) : null}
      </div>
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
