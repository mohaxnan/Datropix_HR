import { useId, useState, type ReactNode } from 'react';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useTodayCivilDate } from '@/lib/date';
import { toLatinDigits } from '@/lib/digits';
import { FormDialog, usePick } from '@/modules/approvals/approvalsUi';
import { type Errors, type TypeVersionField, type TypeVersionValues, dayWords, serverFieldErrors, toTypeVersionInput, typeToVersionValues, validateTypeVersion } from './leaveModel';
import { leaveApi } from './leaveApi';
import { DAY_COUNTS, EVENT_RULES, type EventRule, type LeaveType } from './leaveTypes';
import { type HalfDayTypeRefusal, halfDayTypeRefusal, mayAllowHalfDays, serverHalfDayTypeRefusal } from './halfDayModel';
import {
  type AudienceValues,
  type CompanyTypeField,
  type CompanyTypeValues,
  type FloorField,
  audienceValuesOf,
  belowFloor,
  codeFromName,
  companyTypeServerErrors,
  emptyCompanyType,
  floorMessage,
  serverBelowFloor,
  toCreateInput,
  toLeaveAudience,
  validateCompanyType,
} from './leaveTypesModel';
import { LeaveAudienceFields } from './LeaveAudienceFields';
import { useLawSourceText } from './leaveUi';
import type { WindowMode, WindowRule } from './requestWindowModel';
import { useLeaveTranslation } from './useLeaveTranslation';

type PaperRule = TypeVersionValues['paper_rule'];

/** A check box with its own help and refusal, linked for assistive tech (CheckboxField has neither). */
export function Flag({
  name,
  label,
  checked,
  onChange,
  hint,
  error,
}: {
  name: string;
  label: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
  hint?: ReactNode;
  error?: ReactNode;
}) {
  const id = useId();
  const describedBy = [hint ? `${id}-hint` : null, error ? `${id}-error` : null].filter(Boolean).join(' ') || undefined;
  return (
    <div className="flex flex-col gap-1">
      <label className="flex min-h-(--control-height) items-center gap-2 text-sm font-medium">
        <input
          type="checkbox"
          name={name}
          className="size-4 accent-primary"
          checked={checked}
          aria-describedby={describedBy}
          aria-invalid={error ? true : undefined}
          onChange={(event) => onChange(event.target.checked)}
        />
        {label}
      </label>
      {hint ? (
        <p id={`${id}-hint`} className="text-xs text-muted-foreground">
          {hint}
        </p>
      ) : null}
      {error ? (
        <p id={`${id}-error`} className="text-xs font-medium text-danger-fg">
          {error}
        </p>
      ) : null}
    </div>
  );
}

/** "Attachment required" as a switch over `paper_after_days` (T-0248 S6 row 1): off = never, on = always or after N days. */
function PaperSwitch({
  rule,
  days,
  onRule,
  onDays,
  daysError,
  error,
}: {
  rule: PaperRule;
  days: string;
  onRule: (rule: PaperRule) => void;
  onDays: (days: string) => void;
  daysError?: string;
  error?: string;
}) {
  const { t } = useLeaveTranslation();
  return (
    <div className="flex flex-col gap-3">
      <Flag
        name="paper_required"
        label={t('types.field.paper_required')}
        hint={t('types.hint.paper')}
        error={error}
        checked={rule !== 'NEVER'}
        onChange={(on) => onRule(on ? 'ALWAYS' : 'NEVER')}
      />
      {rule === 'NEVER' ? null : (
        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
          <Field label={t('types.field.paper_when')}>
            {(control) => (
              <Select {...control} name="paper_rule" value={rule} onChange={(event) => onRule(event.target.value as PaperRule)}>
                <option value="ALWAYS">{t('types.paperRule.ALWAYS')}</option>
                <option value="AFTER">{t('types.paperRule.AFTER')}</option>
              </Select>
            )}
          </Field>
          {rule === 'AFTER' ? (
            <Field label={t('types.field.paper_days')} required error={daysError}>
              {(control) => <Input {...control} name="paper_days" dir="ltr" inputMode="numeric" value={days} onChange={(event) => onDays(event.target.value)} />}
            </Field>
          ) : null}
        </div>
      )}
    </div>
  );
}

function EventRuleField({ value, onChange, error }: { value: EventRule; onChange: (rule: EventRule) => void; error?: string }) {
  const { t } = useLeaveTranslation();
  return (
    <Field label={t('types.field.event_rule')} hint={t('types.hint.event_rule')} error={error}>
      {(control) => (
        <Select {...control} name="event_rule" value={value} onChange={(event) => onChange(event.target.value as EventRule)}>
          {EVENT_RULES.map((rule) => (
            <option key={rule} value={rule}>
              {t(`types.eventRule.${rule}`)}
            </option>
          ))}
        </Select>
      )}
    </Field>
  );
}

type WindowSide = 'past' | 'future';

/**
 * The type's own request window (T-0254 S1): each side as the company setting, no limit, or a number of days (0 = not
 * before / after today). The values of the version before are kept unless changed.
 */
export function RequestWindowFields({
  past,
  future,
  onChange,
  errors,
}: {
  past: WindowRule;
  future: WindowRule;
  onChange: (side: WindowSide, rule: WindowRule) => void;
  errors: { past?: string; future?: string };
}) {
  const { t } = useLeaveTranslation();
  const side = (which: WindowSide, rule: WindowRule) => (
    <div className="flex flex-col gap-3">
      <Field label={t(`window.type.${which}`)}>
        {(control) => (
          <Select
            {...control}
            name={`request_max_${which}_days_mode`}
            value={rule.mode}
            onChange={(event) => onChange(which, { ...rule, mode: event.target.value as WindowMode })}
          >
            <option value="COMPANY">{t('window.type.COMPANY')}</option>
            <option value="NONE">{t('window.type.NONE')}</option>
            <option value="DAYS">{t('window.type.DAYS')}</option>
          </Select>
        )}
      </Field>
      {rule.mode === 'DAYS' ? (
        <Field label={t(`window.type.${which}Days`)} required hint={t(`window.type.${which}Zero`)} error={errors[which]}>
          {(control) => (
            <Input
              {...control}
              name={`request_max_${which}_days`}
              dir="ltr"
              inputMode="numeric"
              autoComplete="off"
              value={rule.days}
              onChange={(event) => onChange(which, { ...rule, days: event.target.value })}
            />
          )}
        </Field>
      ) : null}
    </div>
  );
  return (
    <fieldset className="flex flex-col gap-3 rounded-card border border-border p-4">
      <legend className="px-1 text-sm font-medium">{t('window.type.legend')}</legend>
      <p className="text-xs text-muted-foreground">{t('window.type.hint')}</p>
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
        {side('past', past)}
        {side('future', future)}
      </div>
    </fieldset>
  );
}

const WINDOW_FIELD = { past: 'request_max_past_days', future: 'request_max_future_days' } as const;

/**
 * "May be taken as half a day" (T-0253): the type's own switch; the company setting must be on too. What the server
 * would refuse is said as it is ticked: a type with an event date takes whole days, and a half day needs full pay
 * until payroll reads it.
 */
function HalfDayFlag({ checked, onChange, refusal }: { checked: boolean; onChange: (on: boolean) => void; refusal: HalfDayTypeRefusal | null }) {
  const { t } = useLeaveTranslation();
  return (
    <Flag
      name="half_day_allowed"
      label={t('types.halfDay.field')}
      hint={t('types.halfDay.hint')}
      checked={checked}
      onChange={onChange}
      error={refusal ? t(`types.halfDay.${refusal}`) : undefined}
    />
  );
}

/** A new version of a type from a date. Statutory: what gives less than the law is refused as it is typed, with the law's value. */
export function TypeVersionDialog({ type, onClose, onSaved }: { type: LeaveType; onClose: () => void; onSaved: (type: LeaveType) => void }) {
  const { t } = useLeaveTranslation();
  const client = useApiClient();
  const pick = usePick();
  const lawSourceText = useLawSourceText();
  const today = useTodayCivilDate();
  const company = type.origin === 'COMPANY';
  const [values, setValues] = useState<TypeVersionValues>(() => typeToVersionValues(type, today));
  const [audience, setAudience] = useState<AudienceValues>(() => audienceValuesOf(type.audience));
  const [monthsError, setMonthsError] = useState<string | undefined>();
  const [errors, setErrors] = useState<Errors<TypeVersionField>>({});
  const [serverBelow, setServerBelow] = useState<{ fields: FloorField[]; other: boolean }>({ fields: [], other: false });
  const [tried, setTried] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);
  const [halfRefused, setHalfRefused] = useState<HalfDayTypeRefusal | null>(null);
  // Offered where the server takes it (the annual leave, a company type), and wherever it is on, so it can be taken off.
  const halfOffered = mayAllowHalfDays(type) || values.half_day_allowed;
  const halfProblem: HalfDayTypeRefusal | null =
    (!mayAllowHalfDays(type) && values.half_day_allowed ? 'NOT_ALLOWED' : null) ??
    halfDayTypeRefusal({
      allowed: values.half_day_allowed,
      tiered: values.balance_rule === 'SICK_TIERS',
      event: values.event_rule !== 'NONE',
      paidInFull: Number(toLatinDigits(values.pay_percent.trim())) === 100,
    }) ??
    halfRefused;
  const floor = company ? null : (type.floor ?? null);
  const below = floor ? belowFloor(values, floor) : [];
  const yearlyOffered = company || values.max_days_per_year !== '' || !!floor?.max_days_per_year_allowed;

  function set<K extends keyof TypeVersionValues>(field: K, value: TypeVersionValues[K]) {
    setValues((prev) => ({ ...prev, [field]: value }));
    if (field in errors) setErrors((prev) => ({ ...prev, [field]: undefined }));
    setServerBelow({ fields: [], other: false });
    setHalfRefused(null);
  }

  async function submit(): Promise<boolean> {
    const found = validateTypeVersion(values);
    setErrors(found);
    setFailure(null);
    setTried(true);
    setHalfRefused(null);
    const chosen = company ? toLeaveAudience(audience) : null;
    setMonthsError(chosen === undefined ? t('types.audienceMonths') : undefined);
    if (Object.keys(found).length > 0 || below.length > 0 || chosen === undefined || halfProblem) return true;
    setSaving(true);
    const body = { ...toTypeVersionInput(values), ...(company ? { audience: chosen } : {}) };
    const outcome = await callApi(() => leaveApi.createTypeVersion(client, type.code, body));
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data);
      return false;
    }
    const fields: readonly TypeVersionField[] = [
      'effective_from',
      'name_ar',
      'name_en',
      'day_count',
      'annual_days',
      'annual_days_after',
      'threshold_years',
      'min_days',
      'max_days',
      'min_service_days',
      'gender',
      'max_days_per_year',
    ];
    const details = outcome.failure.details.filter((detail) => detail.code !== 'BELOW_STATUTORY_MINIMUM');
    const windowFields = serverFieldErrors(details, ['request_max_past_days', 'request_max_future_days'] as const);
    const server = serverFieldErrors(details, fields);
    const pay = serverFieldErrors(details, ['pay_bp'] as const);
    const paper = serverFieldErrors(details, ['paper_after_days'] as const);
    const all = {
      ...server,
      ...(pay.pay_bp ? { pay_percent: pay.pay_bp } : {}),
      ...(paper.paper_after_days ? { paper_days: paper.paper_after_days } : {}),
      ...(windowFields.request_max_past_days ? { request_max_past_days: 'leave:window.daysRange' } : {}),
      ...(windowFields.request_max_future_days ? { request_max_future_days: 'leave:window.daysRange' } : {}),
    };
    const refusedByLaw = serverBelowFloor(outcome.failure.details);
    const refusedHalf = serverHalfDayTypeRefusal(outcome.failure.details);
    setErrors(all);
    setServerBelow(refusedByLaw);
    setHalfRefused(refusedHalf);
    setFailure(outcome.failure);
    return Object.keys(all).length > 0 || refusedByLaw.fields.length > 0 || refusedHalf !== null;
  }

  const lawText = (field: FloorField): string | undefined => {
    if (!below.includes(field) && !serverBelow.fields.includes(field)) return undefined;
    if (!floor) return t('types.floor.general');
    const message = floorMessage(field, floor);
    const n = message.values?.n;
    // u635-4: a count of days is said with its plural form («21 يومًا», «5 أيام»).
    return t(message.key, { ...message.values, days: n === undefined ? undefined : t('common.days', { ...dayWords(n) }) });
  };
  const error = (field: TypeVersionField) => (errors[field] ? t(errors[field]!) : undefined);
  const text = (field: TypeVersionField, label: string, options: { required?: boolean; hint?: string; numeric?: boolean; law?: FloorField } = {}) => (
    <Field label={label} required={options.required} hint={options.hint} error={error(field) ?? (options.law ? lawText(options.law) : undefined)}>
      {(control) => (
        <Input
          {...control}
          name={field}
          dir={options.numeric || field === 'name_en' ? 'ltr' : undefined}
          inputMode={options.numeric ? 'numeric' : undefined}
          type={field === 'effective_from' ? 'date' : 'text'}
          value={values[field] as string}
          onChange={(event) => set(field, event.target.value as never)}
        />
      )}
    </Field>
  );
  const accrual = values.balance_rule === 'ACCRUAL';
  const hasErrors =
    Object.values(errors).some(Boolean) || serverBelow.fields.length > 0 || (tried && below.length > 0) || !!monthsError || (tried && halfProblem !== null);

  return (
    <FormDialog
      title={t('types.dialogTitle', { name: pick(type.name_ar, type.name_en) })}
      description={company ? t('types.dialogDescription') : t('types.dialogDescriptionLaw')}
      saving={saving}
      failure={failure}
      hasErrors={hasErrors}
      onClose={onClose}
      onSubmit={submit}
      wide
      stickyActions
    >
      {floor && type.law_ref ? <p className="text-sm text-muted-foreground">{t('types.lawLine', { source: lawSourceText(type.law_ref) })}</p> : null}
      {serverBelow.other ? <InlineMessage tone="danger">{t('types.floor.general')}</InlineMessage> : null}
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
        {text('effective_from', t('types.field.effective_from'), { required: true, hint: t('types.hint.effective_from') })}
        <div />
        {text('name_ar', t('types.field.name_ar'), { required: true })}
        {text('name_en', t('types.field.name_en'), { required: true })}
        <Field label={t('types.field.day_count')} required error={error('day_count') ?? lawText('day_count')}>
          {(control) => (
            <Select {...control} name="day_count" value={values.day_count} onChange={(event) => set('day_count', event.target.value as TypeVersionValues['day_count'])}>
              {DAY_COUNTS.map((count) => (
                <option key={count} value={count}>
                  {t(`dayCount.${count}`)}
                </option>
              ))}
            </Select>
          )}
        </Field>
        {values.balance_rule !== 'SICK_TIERS'
          ? text('pay_percent', t('types.field.pay_percent'), { required: true, numeric: true, hint: t('types.hint.pay'), law: 'pay_percent' })
          : null}
        {accrual ? (
          <>
            {text('annual_days', t('types.field.annual_days'), { required: true, numeric: true, law: 'annual_days' })}
            {text('threshold_years', t('types.field.threshold_years'), { numeric: true, law: 'threshold_years' })}
            {text('annual_days_after', t('types.field.annual_days_after'), { numeric: true, law: 'annual_days_after' })}
          </>
        ) : null}
        {text('min_days', t('types.field.min_days'), { numeric: true, law: 'min_days' })}
        {text('max_days', t('types.field.max_days'), { numeric: true, law: 'max_days' })}
        {yearlyOffered ? text('max_days_per_year', t('types.field.max_days_per_year'), { numeric: true, hint: t('types.hint.yearly'), law: 'max_days_per_year' }) : null}
        {text('min_service_days', t('types.field.min_service_days'), { required: true, numeric: true, law: 'min_service_days' })}
        <Field label={t('types.field.gender')} error={error('gender') ?? lawText('gender')}>
          {(control) => (
            <Select {...control} name="gender" value={values.gender} onChange={(event) => set('gender', event.target.value as TypeVersionValues['gender'])}>
              <option value="">{t('types.gender.ANY')}</option>
              <option value="MALE">{t('types.gender.MALE')}</option>
              <option value="FEMALE">{t('types.gender.FEMALE')}</option>
            </Select>
          )}
        </Field>
        <EventRuleField value={values.event_rule} onChange={(rule) => set('event_rule', rule)} error={lawText('event_rule')} />
      </div>
      {values.balance_rule === 'SICK_TIERS' ? <p className="text-xs text-muted-foreground">{t('types.tiersKept')}</p> : null}
      <PaperSwitch
        rule={values.paper_rule}
        days={values.paper_days}
        onRule={(rule) => set('paper_rule', rule)}
        onDays={(days) => set('paper_days', days)}
        daysError={error('paper_days')}
        error={lawText('paper')}
      />
      <Flag name="once_per_employment" label={t('types.field.once')} checked={values.once_per_employment} onChange={(v) => set('once_per_employment', v)} error={lawText('once_per_employment')} />
      <Flag
        name="self_service"
        label={t('types.field.self_service')}
        hint={t('types.hint.self_service')}
        checked={values.self_service}
        onChange={(v) => set('self_service', v)}
        error={lawText('self_service')}
      />
      <Flag
        name="private"
        label={t('types.field.private')}
        hint={t('types.hint.private')}
        checked={values.private}
        onChange={(v) => set('private', v)}
        error={lawText('private')}
      />
      {halfOffered ? <HalfDayFlag checked={values.half_day_allowed} onChange={(v) => set('half_day_allowed', v)} refusal={halfProblem} /> : null}
      <Flag
        name="enabled"
        label={t('types.field.enabled')}
        hint={company ? t('types.hint.enabled') : undefined}
        checked={values.enabled}
        onChange={(v) => set('enabled', v)}
        error={lawText('enabled')}
      />
      <RequestWindowFields
        past={values.request_max_past_days}
        future={values.request_max_future_days}
        onChange={(which, rule) => set(WINDOW_FIELD[which], rule)}
        errors={{ past: error('request_max_past_days'), future: error('request_max_future_days') }}
      />
      {company ? (
        <LeaveAudienceFields
          value={audience}
          onChange={(next) => {
            setAudience(next);
            setMonthsError(undefined);
          }}
          monthsError={monthsError}
          failure={failure}
        />
      ) : null}
    </FormDialog>
  );
}

/** «إضافة نوع خاص بالمنشأة» (T-0248 R10): version 1 of the company's own type; it is never deleted, only switched off. */
export function CompanyTypeDialog({ onClose, onSaved }: { onClose: () => void; onSaved: (type: LeaveType) => void }) {
  const { t } = useLeaveTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const [values, setValues] = useState<CompanyTypeValues>(() => emptyCompanyType(today));
  const [audience, setAudience] = useState<AudienceValues>(() => audienceValuesOf(null));
  const [monthsError, setMonthsError] = useState<string | undefined>();
  const [errors, setErrors] = useState<Errors<CompanyTypeField>>({});
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);
  const [halfRefused, setHalfRefused] = useState<HalfDayTypeRefusal | null>(null);
  const [tried, setTried] = useState(false);
  const halfProblem =
    halfDayTypeRefusal({ allowed: values.half_day_allowed, tiered: false, event: values.event_rule !== 'NONE', paidInFull: values.paid }) ?? halfRefused;

  function set<K extends keyof CompanyTypeValues>(field: K, value: CompanyTypeValues[K]) {
    setHalfRefused(null);
    setValues((prev) => {
      const next = { ...prev, [field]: value };
      if (field === 'name_en' && !prev.code_typed) next.code = codeFromName(String(value));
      if (field === 'code') next.code_typed = true;
      return next;
    });
    if (field in errors || (field === 'name_en' && errors.code)) setErrors((prev) => ({ ...prev, [field]: undefined, ...(field === 'name_en' ? { code: undefined } : {}) }));
  }

  async function submit(): Promise<boolean> {
    const found = validateCompanyType(values);
    const chosen = toLeaveAudience(audience);
    setErrors(found);
    setFailure(null);
    setTried(true);
    setMonthsError(chosen === undefined ? t('types.audienceMonths') : undefined);
    if (Object.keys(found).length > 0 || chosen === undefined || halfProblem) return true;
    setSaving(true);
    const outcome = await callApi(() => leaveApi.createType(client, toCreateInput(values, chosen)));
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data);
      return false;
    }
    const server = companyTypeServerErrors(outcome.failure.details);
    const refusedHalf = serverHalfDayTypeRefusal(outcome.failure.details);
    setErrors(server);
    setHalfRefused(refusedHalf);
    setFailure(outcome.failure);
    return Object.keys(server).length > 0 || refusedHalf !== null;
  }

  const error = (field: CompanyTypeField) => (errors[field] ? t(errors[field]!) : undefined);
  const text = (
    field: Exclude<CompanyTypeField, 'request_max_past_days' | 'request_max_future_days'>,
    label: string,
    options: { required?: boolean; hint?: string; numeric?: boolean; ltr?: boolean } = {},
  ) => (
    <Field label={label} required={options.required} hint={options.hint} error={error(field)}>
      {(control) => (
        <Input
          {...control}
          name={field}
          autoComplete="off"
          dir={options.numeric || options.ltr ? 'ltr' : undefined}
          inputMode={options.numeric ? 'numeric' : undefined}
          type={field === 'effective_from' ? 'date' : 'text'}
          value={values[field]}
          onChange={(event) => set(field, event.target.value)}
        />
      )}
    </Field>
  );

  return (
    <FormDialog
      title={t('types.create.title')}
      description={t('types.create.description')}
      saving={saving}
      failure={failure}
      hasErrors={Object.values(errors).some(Boolean) || !!monthsError || (tried && halfProblem !== null)}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('types.create.submit')}
      wide
      stickyActions
    >
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
        {text('name_ar', t('types.field.name_ar'), { required: true })}
        {text('name_en', t('types.field.name_en'), { required: true, ltr: true })}
        {text('code', t('types.create.code'), { required: true, ltr: true, hint: t('types.create.codeHint') })}
        {text('effective_from', t('types.field.effective_from'), { required: true, hint: t('types.hint.effective_from') })}
        <Field label={t('types.create.pay')} required>
          {(control) => (
            <Select {...control} name="paid" value={values.paid ? 'PAID' : 'UNPAID'} onChange={(event) => set('paid', event.target.value === 'PAID')}>
              <option value="PAID">{t('types.create.paid')}</option>
              <option value="UNPAID">{t('types.create.unpaid')}</option>
            </Select>
          )}
        </Field>
        <Field label={t('types.field.day_count')} required>
          {(control) => (
            <Select {...control} name="day_count" value={values.day_count} onChange={(event) => set('day_count', event.target.value as CompanyTypeValues['day_count'])}>
              {DAY_COUNTS.map((count) => (
                <option key={count} value={count}>
                  {t(`dayCount.${count}`)}
                </option>
              ))}
            </Select>
          )}
        </Field>
        {text('max_days', t('types.field.max_days'), { numeric: true, hint: t('types.hint.noLimit') })}
        {text('max_days_per_year', t('types.field.max_days_per_year'), { numeric: true, hint: t('types.hint.yearly') })}
        {text('min_service_days', t('types.field.min_service_days'), { required: true, numeric: true })}
        <EventRuleField value={values.event_rule} onChange={(rule) => set('event_rule', rule)} />
      </div>
      <PaperSwitch
        rule={values.paper_rule}
        days={values.paper_days}
        onRule={(rule) => set('paper_rule', rule)}
        onDays={(days) => set('paper_days', days)}
        daysError={error('paper_days')}
      />
      <Flag name="once_per_employment" label={t('types.field.once')} checked={values.once_per_employment} onChange={(v) => set('once_per_employment', v)} />
      <Flag name="self_service" label={t('types.field.self_service')} hint={t('types.hint.self_service')} checked={values.self_service} onChange={(v) => set('self_service', v)} />
      <Flag name="private" label={t('types.field.private')} hint={t('types.hint.private')} checked={values.private} onChange={(v) => set('private', v)} />
      <HalfDayFlag checked={values.half_day_allowed} onChange={(v) => set('half_day_allowed', v)} refusal={halfProblem} />
      <RequestWindowFields
        past={values.request_max_past_days}
        future={values.request_max_future_days}
        onChange={(which, rule) => set(WINDOW_FIELD[which], rule)}
        errors={{ past: error('request_max_past_days'), future: error('request_max_future_days') }}
      />
      <LeaveAudienceFields
        value={audience}
        onChange={(next) => {
          setAudience(next);
          setMonthsError(undefined);
        }}
        monthsError={monthsError}
        failure={failure}
      />
    </FormDialog>
  );
}
