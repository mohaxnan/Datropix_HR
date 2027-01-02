import { daysBetween, isCivilDate } from '@datropix/date-utils';
import { type ReactNode, useId } from 'react';
import { Field, type FieldControlProps, InlineMessage, Input, Select } from '@/components/ui/field';
import { useTodayCivilDate } from '@/lib/date';
import { cn } from '@/lib/utils';
import { EmployeeSelect, type useEmployeeDirectory } from '@/modules/time/timeUi';
import { useEosTranslation } from '../useEosTranslation';
import {
  ACCESS_ENDS,
  ART87_CASES,
  DEFERRAL_MAX,
  DEFERRAL_MIN,
  type ExitErrors,
  type ExitReason,
  type ExitValues,
  INITIATORS,
  INTERNAL_REASON_MAX,
  REASONS,
  fieldsOf,
  lawNotice,
  reasonsOf,
} from './exitModel';

interface PartProps {
  values: ExitValues;
  errors: ExitErrors;
  onChange: (change: Partial<ExitValues>) => void;
}
type Directory = ReturnType<typeof useEmployeeDirectory>;

/** First step: who ended it, then the reasons the law knows for that. */
export function TypeFields({ values, errors, onChange }: PartProps) {
  const { t } = useEosTranslation();
  const who = values.initiated_by;
  return (
    <>
      <Cards
        name="initiated_by"
        legend={t('exit.form.who')}
        error={errors.initiated_by}
        value={who}
        options={INITIATORS.map((key) => ({ key, title: t(`exit.by.${key}`), text: t(`exit.byHint.${key}`) }))}
        onChange={(next) => onChange({ initiated_by: next, legal_reason: values.legal_reason && REASONS[values.legal_reason].by.includes(next) ? values.legal_reason : '' })}
      />
      {who ? (
        <Cards
          name="legal_reason"
          legend={t('exit.form.reason')}
          error={errors.legal_reason}
          value={values.legal_reason}
          options={reasonsOf(who).map((key) => ({ key, title: t(`exit.reason.${key}`), text: t(`exit.reasonHint.${key}`), side: t(`exit.articles.${key}`) }))}
          onChange={(legal_reason) => onChange({ legal_reason })}
        />
      ) : null}
      <p className="text-xs text-muted-foreground">{t('exit.form.helpOnly')}</p>
    </>
  );
}

/** Second step: the days and what the reason needs, then what the company decides about the leaving. */
export function DetailFields({ values, errors, onChange, directory, reason, mine, takeover }: PartProps & { directory: Directory; /** Who takes over by now, by name: kept in the list though he left. */ takeover?: string; reason: ExitReason; /** The reader's own employee record. */ mine: string | null }) {
  const { t } = useEosTranslation();
  const today = useTodayCivilDate();
  const takes = fieldsOf(reason);
  const err = (key: keyof ExitValues) => (errors[key] ? t(errors[key]) : undefined);
  const date = (key: 'resignation_submitted_on' | 'notice_date' | 'last_working_day' | 'deferred_until' | 'objection_heard_on' | 'consent_on' | 'art87_date', label: string, { hint, required = false, past = false }: { hint?: ReactNode; required?: boolean; past?: boolean } = {}) => (
    <Field label={label} hint={hint} required={required} error={err(key)}>
      {(control) => <Input {...control} type="date" name={key} max={past ? today : undefined} value={values[key]} onChange={(event) => onChange({ [key]: event.target.value })} />}
    </Field>
  );
  return (
    <>
      <Group title={t('exit.form.days')}>
        {takes.resignation ? date('resignation_submitted_on', t('exit.field.resignation_submitted_on'), { required: true, past: true }) : null}
        {date('notice_date', t('exit.field.notice_date'), { required: true, hint: t(takes.resignation ? 'exit.form.noticeDateHintResignation' : 'exit.form.noticeDateHint') })}
        {date('last_working_day', t('exit.field.last_working_day'), { required: true })}
        <NoticeLine values={values} reason={reason} />
        {takes.notice ? (
          <Field label={t('exit.field.notice_days')} hint={t('exit.form.noticeDaysHint')} error={err('notice_days')}>
            {(control) => <Input {...control} name="notice_days" inputMode="numeric" value={values.notice_days} onChange={(event) => onChange({ notice_days: event.target.value })} />}
          </Field>
        ) : null}
      </Group>

      {takes.objection || takes.consent || takes.art87 || takes.resignation ? (
        <Group title={t('exit.form.needed')}>
          {takes.objection ? date('objection_heard_on', t('exit.field.objection_heard_on'), { past: true, hint: t('exit.form.objectionHint') }) : null}
          {takes.art87 ? (
            <>
              <Field label={t('exit.field.art87_case')} hint={t('exit.form.art87Hint')} error={err('art87_case')}>
                {(control) => (
                  <Select {...control} name="art87_case" value={values.art87_case} onChange={(event) => onChange({ art87_case: event.target.value as ExitValues['art87_case'] })}>
                    <option value="">{t('exit.form.notYet')}</option>
                    {ART87_CASES.map((key) => (
                      <option key={key} value={key}>
                        {t(`exit.art87.${key}`)}
                      </option>
                    ))}
                  </Select>
                )}
              </Field>
              {date('art87_date', t('exit.field.art87_date'), { past: true })}
            </>
          ) : null}
          {takes.consent ? date('consent_on', t('exit.field.consent_on'), { past: true, hint: t(takes.resignation ? 'exit.form.consentHintResignation' : 'exit.form.consentHint') }) : null}
          {takes.resignation ? (
            <>
              {date('deferred_until', t('exit.field.deferred_until'), { hint: t('exit.form.deferredHint') })}
              {values.deferred_until || values.deferral_reason ? (
                <Field label={t('exit.field.deferral_reason')} hint={t('exit.form.deferralReasonHint', { min: DEFERRAL_MIN, max: DEFERRAL_MAX })} required error={err('deferral_reason')}>
                  {(control) => <Input {...control} name="deferral_reason" value={values.deferral_reason} onChange={(event) => onChange({ deferral_reason: event.target.value })} />}
                </Field>
              ) : null}
            </>
          ) : null}
        </Group>
      ) : null}

      <Group title={t('exit.form.company')}>
        <Field label={t('exit.field.access_ends')} hint={t('exit.form.accessHint')} error={err('access_ends')}>
          {(control) => (
            <Select {...control} name="access_ends" value={values.access_ends} onChange={(event) => onChange({ access_ends: event.target.value as ExitValues['access_ends'] })}>
              {ACCESS_ENDS.map((key) => (
                <option key={key} value={key}>
                  {t(`exit.access.${key}`)}
                </option>
              ))}
            </Select>
          )}
        </Field>
        <Field label={t('exit.field.takeover_employee_id')} hint={t('exit.form.takeoverHint')} error={err('takeover_employee_id')}>
          {(control) => <PersonSelect control={control} directory={directory} value={values.takeover_employee_id} without={[values.employee_id]} known={takeover} name="takeover_employee_id" placeholder={t('exit.form.takeoverNone')} onChange={(takeover_employee_id) => onChange({ takeover_employee_id })} mine={mine} />}
        </Field>
        <Field label={t('exit.field.rehire_eligible')} error={err('rehire_eligible')}>
          {(control) => (
            <Select {...control} name="rehire_eligible" value={values.rehire_eligible} onChange={(event) => onChange({ rehire_eligible: event.target.value as ExitValues['rehire_eligible'] })}>
              <option value="">{t('exit.rehire.unsaid')}</option>
              <option value="yes">{t('exit.rehire.yes')}</option>
              <option value="no">{t('exit.rehire.no')}</option>
            </Select>
          )}
        </Field>
        <Field label={t('exit.field.internal_reason')} hint={t('exit.form.internalHint', { max: INTERNAL_REASON_MAX })} error={err('internal_reason')}>
          {(control) => <Input {...control} name="internal_reason" value={values.internal_reason} onChange={(event) => onChange({ internal_reason: event.target.value })} />}
        </Field>
      </Group>
    </>
  );
}

/** Somebody of the company; `without` is not offered, and the reader himself is called so. */
export function PersonSelect({ control, directory, value, without, known, name, placeholder, onChange, mine }: { known?: string; control: FieldControlProps; directory: Directory; value: string; without: ReadonlyArray<string | null>; name: string; placeholder: string; onChange: (id: string) => void; mine?: string | null }) {
  const { t } = useEosTranslation();
  const { status } = directory.people.state;
  if (status === 'failed') {
    return (
      <p id={control.id} className="text-sm text-danger-fg">
        {t('exit.form.peopleFailed')}{' '}
        <button type="button" className="min-h-11 underline underline-offset-4" onClick={directory.people.reload}>
          {t('exit.form.retry')}
        </button>
      </p>
    );
  }
  const people = directory.list.filter(({ id }) => !without.includes(id)).map((one) => (one.id === mine ? { ...one, full_name_ar: `${one.full_name_ar} (${t('exit.form.you')})`, full_name_en: `${one.full_name_en} (${t('exit.form.you')})` } : one));
  // Somebody chosen before who is not in the list: an empty choice must not stand in his place.
  if (value && !people.some(({ id }) => id === value)) people.unshift({ id: value, employee_code: '…', full_name_ar: known || t('common.unknownEmployee'), full_name_en: known || t('common.unknownEmployee') });
  return (
    <>
      <EmployeeSelect control={control} employees={people} value={value} onChange={onChange} name={name} disabled={status === 'loading'} placeholder={status === 'loading' ? t('calc.loadingEmployees') : placeholder} />
      {directory.truncated ? <p className="text-xs text-muted-foreground">{t('exit.form.truncated')}</p> : null}
    </>
  );
}

/** How much notice the two dates give, beside what the law asks. The contract is read by the server, so this speaks of both kinds. */
export function NoticeLine({ values, reason }: { values: Pick<ExitValues, 'notice_date' | 'last_working_day' | 'notice_days'>; reason: ExitReason }) {
  const { t } = useEosTranslation();
  const { notice_date: from, last_working_day: to } = values;
  const law = lawNotice(reason);
  const given = isCivilDate(from) && isCivilDate(to) && to >= from ? daysBetween(from, to) : null;
  const own = /^\d+$/.test(values.notice_days.trim()) ? Number(values.notice_days) : 0;
  const required = law === null ? 0 : Math.max(law, own);
  const short = given !== null && required > given ? required - given : 0;
  return (
    <InlineMessage tone={short > 0 ? 'warning' : 'info'} role="status">
      {given === null ? null : <p>{t('exit.notice.given', { days: t('exit.days', { count: given }) })}</p>}
      <p>{law === null ? t('exit.notice.none') : required > 0 ? t(`exit.notice.law.${REASONS[reason].notice}`, { days: t('exit.days', { count: required }) }) : t('exit.notice.agreed')}</p>
      {short > 0 ? <p className="font-medium">{t('exit.notice.short', { days: t('exit.days', { count: short }) })}</p> : null}
    </InlineMessage>
  );
}

function Group({ title, children }: { title: string; children: ReactNode }) {
  const id = useId();
  return (
    <section aria-labelledby={id} className="flex flex-col gap-4 border-t border-border pt-5 first:border-0 first:pt-0">
      <h3 id={id} className="font-semibold">
        {title}
      </h3>
      {children}
    </section>
  );
}

/** One choice of a few, each with a line that explains it. */
function Cards<K extends string>({ name, legend, error, value, options, onChange }: { name: string; legend: string; error?: string; value: K | ''; options: ReadonlyArray<{ key: K; title: string; text: string; side?: string }>; onChange: (key: K) => void }) {
  const { t } = useEosTranslation();
  const id = useId();
  return (
    <fieldset className="flex min-w-0 flex-col gap-2" aria-describedby={error ? `${id}-error` : undefined}>
      <legend className="mb-2 text-sm font-medium">
        {legend}
        <span aria-hidden="true" className="text-danger-fg">
          {' '}*
        </span>
      </legend>
      {options.map(({ key, title, text, side }) => (
        <label key={key} className={cn('flex min-h-11 cursor-pointer items-start gap-3 rounded-card border border-border bg-card p-3 has-focus-visible:ring-2 has-focus-visible:ring-ring', value === key && 'border-primary bg-accent')}>
          <input type="radio" name={`${id}-${name}`} value={key} className="mt-1 size-4 shrink-0 accent-primary" checked={value === key} aria-invalid={error ? true : undefined} aria-labelledby={`${id}-${key}-name`} aria-describedby={`${id}-${key}`} onChange={() => onChange(key)} />
          <span className="flex min-w-0 flex-col">
            <span id={`${id}-${key}-name`} className="text-sm font-medium">
              {title}
            </span>
            <span id={`${id}-${key}`} className="text-xs text-muted-foreground">
              {text}
              {side ? <span className="block">{side}</span> : null}
            </span>
          </span>
        </label>
      ))}
      {error ? (
        <p id={`${id}-error`} className="text-xs font-medium text-danger-fg">
          {t(error)}
        </p>
      ) : null}
    </fieldset>
  );
}
