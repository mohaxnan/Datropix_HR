import { addDays } from '@datropix/date-utils';
import { ArrowRightIcon, CopyIcon, MoonIcon, PlusIcon, Trash2Icon } from 'lucide-react';
import { type FormEvent, type ReactNode, useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Link, navigate, useLocationSearch, usePathname } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, DeniedState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { CheckboxField, Ltr, Notice, usePick } from '@/modules/approvals/approvalsUi';
import { NotFoundPage } from '@/modules/home/NotFoundPage';
import { TIME_PATHS, readNewPatternQuery, readPatternPath } from './paths';
import { scheduleApi } from './scheduleApi';
import {
  type DaysForm,
  type FormErrors,
  MAX_PERIODS_PER_DAY,
  type PatternForm,
  SAUDI_WEEK,
  copyForm,
  dayWork,
  effectivePeriods,
  endsNextDay,
  firstWorkingDay,
  formToInput,
  hasSeveralPeriods,
  newPatternForm,
  patternNotices,
  patternToForm,
  validatePatternForm,
} from './scheduleModel';
import { PATTERN_COLORS, type PatternKind, type PatternWarning, type WorkPattern } from './scheduleTypes';
import {
  PatternSwatch,
  RadioGroup,
  RefusalMessage,
  WarningList,
  textareaClasses,
  useHours,
  useMessage,
  usePatterns,
} from './scheduleUi';
import { useScheduleTranslation } from './useScheduleTranslation';

/** The warnings the server returned on the last save, shown once on the page it lands on. */
let savedFlash: { id: string; warnings: PatternWarning[] } | null = null;

/** `/admin/time/patterns/new?kind=…&copy=…` and `/admin/time/patterns/<id>` (spec ux/07 §2). */
export function PatternEditorRoutePage() {
  const id = readPatternPath(usePathname());
  const search = useLocationSearch();
  const permissions = usePermissions();
  if (!id) return <NotFoundPage />;
  if (!permissions.can(PERMISSION.timeShiftManage)) return <DeniedState />;
  if (id === 'new') {
    const query = readNewPatternQuery(search);
    return query.copy ? <CopyPattern key={`${query.copy}-${query.kind}`} sourceId={query.copy} kind={query.kind} /> : <NewPattern key={query.kind} kind={query.kind} />;
  }
  return <EditPattern key={id} id={id} />;
}

function nextColor(patterns: readonly WorkPattern[]): number {
  const used = new Set(patterns.filter((pattern) => pattern.active).map((pattern) => pattern.color));
  return PATTERN_COLORS.find((color) => !used.has(color)) ?? 1;
}

function NewPattern({ kind }: { kind: PatternKind }) {
  const patterns = usePatterns();
  if (patterns.load.state.status === 'loading') return <LoadingState lines={8} />;
  return <PatternEditor initial={newPatternForm(kind, { color: nextColor(patterns.list) })} pattern={null} />;
}

function CopyPattern({ sourceId, kind }: { sourceId: string; kind: PatternKind }) {
  const client = useApiClient();
  const { i18n } = useTranslation();
  const patterns = usePatterns();
  const source = useApiLoad(() => scheduleApi.getPattern(client, sourceId), [client, sourceId]);
  if (source.state.status === 'loading' || patterns.load.state.status === 'loading') return <LoadingState lines={8} />;
  if (source.state.status === 'failed') return <ApiFailureState failure={source.state.failure} onRetry={source.reload} />;
  const pattern = source.state.data;
  const names = {
    name_ar: i18n.getFixedT('ar', 'schedule')('patterns.editor.copyOf', { name: pattern.name_ar }),
    name_en: i18n.getFixedT('en', 'schedule')('patterns.editor.copyOf', { name: pattern.name_en }),
  };
  return <PatternEditor initial={{ ...copyForm(pattern, kind, names), color: nextColor(patterns.list) }} pattern={null} />;
}

function EditPattern({ id }: { id: string }) {
  const { t } = useScheduleTranslation();
  const client = useApiClient();
  const pattern = useApiLoad(() => scheduleApi.getPattern(client, id), [client, id]);
  const [flash] = useState(() => {
    const value = savedFlash?.id === id ? savedFlash : null;
    savedFlash = null;
    return value;
  });
  if (pattern.state.status === 'loading') return <LoadingState lines={8} />;
  if (pattern.state.status === 'failed') {
    if (pattern.state.failure.code === 'NOT_FOUND') {
      return <EmptyState title={t('patterns.editor.notFoundTitle')} description={t('patterns.editor.notFound')} />;
    }
    return <ApiFailureState failure={pattern.state.failure} onRetry={pattern.reload} />;
  }
  return (
    <PatternEditor
      initial={patternToForm(pattern.state.data)}
      pattern={pattern.state.data}
      savedWarnings={flash?.warnings ?? null}
      onSaved={(saved) => pattern.setData(saved)}
    />
  );
}

const SECTIONS = ['basics', 'days', 'tolerance', 'overtime', 'ramadan'] as const;
type Section = (typeof SECTIONS)[number];

/** Simple text / number fields of the form: server details with these names land under their field. */
const SERVER_FIELDS = [
  'name_ar',
  'name_en',
  'note',
  'late_grace_minutes',
  'early_leave_grace_minutes',
  'check_in_opens_before',
  'check_in_closes_after',
  'check_out_closes_after',
  'check_out_opens_before',
  'flexible_start_minutes',
  'ot_min_minutes',
  'open_earliest',
  'open_latest',
] as const;

function PatternEditor({
  initial,
  pattern,
  savedWarnings = null,
  onSaved,
}: {
  initial: PatternForm;
  pattern: WorkPattern | null;
  savedWarnings?: PatternWarning[] | null;
  onSaved?: (saved: WorkPattern) => void;
}) {
  const { t } = useScheduleTranslation();
  const client = useApiClient();
  const pick = usePick();
  const dates = useDateFormatters();
  const today = useTodayCivilDate();
  const message = useMessage();
  const formRef = useRef<HTMLFormElement>(null);
  const [form, setForm] = useState<PatternForm>(initial);
  const [baseline, setBaseline] = useState<PatternForm>(initial);
  const [errors, setErrors] = useState<FormErrors>({});
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const [leaving, setLeaving] = useState(false);
  const [notice, setNotice] = useState<string | null>(savedWarnings ? t('patterns.save.done') : null);
  const [serverWarnings, setServerWarnings] = useState<PatternWarning[]>(savedWarnings ?? []);
  const editing = pattern !== null;
  const fixed = form.kind === 'FIXED';
  const dirty = JSON.stringify(form) !== JSON.stringify(baseline);
  const notices = patternNotices(form);

  useEffect(() => {
    if (!dirty) return;
    const warn = (event: BeforeUnloadEvent) => event.preventDefault();
    window.addEventListener('beforeunload', warn);
    return () => window.removeEventListener('beforeunload', warn);
  }, [dirty]);

  function update(patch: Partial<PatternForm>) {
    setForm((previous) => ({ ...previous, ...patch }));
    setNotice(null);
  }

  const error = (field: string) => (errors[field] ? message(errors[field]!) : undefined);

  function focusFirstError() {
    requestAnimationFrame(() => formRef.current?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus());
  }

  function submit(event: FormEvent) {
    event.preventDefault();
    const found = validatePatternForm(form);
    setErrors(found);
    setFailure(null);
    if (Object.keys(found).length > 0) {
      focusFirstError();
      return;
    }
    if (editing && pattern.people_count > 0) setConfirming(true);
    else void save(editing ? addDays(today, 1) : undefined);
  }

  async function save(applyFrom: string | undefined): Promise<void> {
    setSaving(true);
    const body = formToInput(form, { applyFrom });
    const outcome = await callApi(() =>
      editing ? scheduleApi.updatePattern(client, pattern.id, body) : scheduleApi.createPattern(client, body),
    );
    setSaving(false);
    if (!outcome.ok) {
      const server: FormErrors = {};
      for (const detail of outcome.failure.details) {
        if ((SERVER_FIELDS as readonly string[]).includes(detail.field)) server[detail.field] = { key: `error.${detail.code}` };
      }
      setErrors(server);
      setFailure(outcome.failure);
      if (Object.keys(server).length > 0) focusFirstError();
      return;
    }
    setConfirming(false);
    if (!editing) {
      savedFlash = { id: outcome.data.id, warnings: outcome.data.warnings };
      setBaseline(form);
      navigate(TIME_PATHS.pattern(outcome.data.id), { replace: true });
      return;
    }
    setBaseline(form);
    setServerWarnings(outcome.data.warnings);
    setNotice(t('patterns.save.done'));
    onSaved?.(outcome.data);
  }

  function cancel() {
    if (dirty) setLeaving(true);
    else navigate(TIME_PATHS.patterns);
  }

  const title = editing
    ? t('patterns.editor.edit', { name: pick(pattern.name_ar, pattern.name_en) })
    : fixed
      ? t('patterns.editor.newFixed')
      : t('patterns.editor.newOpen');
  const sections: Section[] = fixed ? [...SECTIONS] : ['basics', 'days', 'overtime'];

  return (
    <>
      <Link
        href={TIME_PATHS.patterns}
        onClick={(event) => {
          if (!dirty) return;
          event.preventDefault();
          setLeaving(true);
        }}
        className="mb-2 inline-flex items-center gap-1 text-sm text-muted-foreground hover:underline"
      >
        <ArrowRightIcon className="size-4 ltr:rotate-180" aria-hidden="true" />
        {t('patterns.editor.back')}
      </Link>
      <PageHeader
        title={title}
        subtitle={
          editing ? (
            <span className="flex flex-wrap gap-x-3">
              <span>
                {t('patterns.editor.code')}: <Ltr>{pattern.code}</Ltr>
              </span>
              <span>
                {pattern.applies_from
                  ? t('patterns.editor.appliesFrom', { date: dates.civil(pattern.applies_from) })
                  : t('patterns.editor.appliesSinceStart')}
              </span>
            </span>
          ) : undefined
        }
      />
      <Notice text={notice} />
      {serverWarnings.length > 0 && !dirty ? <WarningList warnings={serverWarnings} title={t('patterns.warn.serverTitle')} /> : null}
      <div className="lg:grid lg:grid-cols-12 lg:gap-6">
        <nav aria-label={t('patterns.editor.sections')} className="hidden lg:col-span-2 lg:block">
          <ul className="sticky top-4 flex flex-col gap-1 text-sm">
            {sections.map((section) => (
              <li key={section}>
                <a href={`#pattern-${section}`} className="block rounded-input px-3 py-2 hover:bg-muted">
                  {t(`patterns.section.${section}`)}
                </a>
              </li>
            ))}
          </ul>
        </nav>
        <form ref={formRef} noValidate onSubmit={submit} className="flex min-w-0 flex-col gap-4 pb-24 lg:col-span-10">
          {Object.keys(errors).length > 0 ? (
            <InlineMessage tone="danger" role="alert">
              {t('patterns.err.summary')}
            </InlineMessage>
          ) : failure ? (
            <RefusalMessage failure={failure} />
          ) : null}

          <EditorSection id="basics" title={t('patterns.section.basics')}>
            <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
              <Field label={t('patterns.field.name_ar')} required error={error('name_ar')}>
                {(control) => (
                  <Input {...control} name="name_ar" dir="rtl" maxLength={100} value={form.name_ar} onChange={(event) => update({ name_ar: event.target.value })} />
                )}
              </Field>
              <Field label={t('patterns.field.name_en')} required error={error('name_en')}>
                {(control) => (
                  <Input {...control} name="name_en" dir="ltr" maxLength={100} value={form.name_en} onChange={(event) => update({ name_en: event.target.value })} />
                )}
              </Field>
            </div>
            <fieldset className="flex flex-col gap-2">
              <legend className="mb-1 text-sm font-medium">{t('patterns.field.color')}</legend>
              <div className="flex flex-wrap gap-2">
                {PATTERN_COLORS.map((color) => (
                  <label key={color} className="inline-flex min-h-(--control-height) items-center gap-1.5 rounded-input border border-border px-2 text-sm has-checked:border-primary has-checked:bg-accent">
                    <input type="radio" name="color" value={color} checked={form.color === color} onChange={() => update({ color })} className="size-4 accent-primary" />
                    <PatternSwatch color={color} className="size-4" />
                    <span className="tabular-nums">
                      <span className="sr-only">{t('patterns.field.colorN', { n: color })}</span>
                      <span aria-hidden="true">{color}</span>
                    </span>
                  </label>
                ))}
              </div>
              <p className="text-xs text-muted-foreground">{t('patterns.field.colorHint')}</p>
            </fieldset>
            {editing ? (
              <div className="flex flex-col gap-1 text-sm">
                <span className="font-medium">{t('patterns.field.kind')}</span>
                <span>{fixed ? t('patterns.kind.fixed') : t('patterns.kind.open')}</span>
                <span className="text-xs text-muted-foreground">{t('patterns.field.kindHint')}</span>
              </div>
            ) : (
              <RadioGroup
                legend={t('patterns.field.kind')}
                name="kind"
                value={form.kind}
                onChange={(kind) =>
                  update({
                    kind,
                    ot_mode: kind === 'OPEN' && form.ot_mode === 'AFTER_END' ? 'AFTER_TARGET' : kind === 'FIXED' && form.ot_mode === 'AFTER_TARGET' ? 'AFTER_END' : form.ot_mode,
                  })
                }
                options={[
                  { value: 'FIXED', label: t('patterns.new.fixed'), help: t('patterns.field.kindHint') },
                  { value: 'OPEN', label: t('patterns.new.open') },
                ]}
              />
            )}
            <Field label={t('patterns.field.note')} hint={t('patterns.field.noteHint')} error={error('note')}>
              {(control) => (
                <textarea {...control} name="note" rows={2} maxLength={300} className={textareaClasses} value={form.note} onChange={(event) => update({ note: event.target.value })} />
              )}
            </Field>
            {editing ? null : (
              <div className="flex flex-col gap-1">
                <CheckboxField name="is_default" label={t('patterns.field.is_default')} checked={form.is_default} onChange={(is_default) => update({ is_default })} />
                <p className="text-xs text-muted-foreground">{t('patterns.field.is_defaultHint')}</p>
              </div>
            )}
          </EditorSection>

          <EditorSection id="days" title={t('patterns.section.days')}>
            {fixed ? (
              <DayGrid prefix="days" days={form.days} errors={errors} onChange={(days) => update({ days })} caption={t('patterns.day.caption')} />
            ) : (
              <OpenFields form={form} update={update} error={error} />
            )}
            {errors.work_days ? <p className="text-xs font-medium text-danger-fg">{error('work_days')}</p> : null}
            <WarningList warnings={notices.filter((notice) => !notice.code.startsWith('RAMADAN'))} title={t('patterns.warn.title')} note={t('patterns.warn.note')} />
          </EditorSection>

          {fixed ? (
            <EditorSection id="tolerance" title={t('patterns.section.tolerance')}>
              <div className="sm:max-w-md">
                <MinutesField
                  name="flexible_start_minutes"
                  label={t('patterns.flexible.label')}
                  hint={t(hasSeveralPeriods(form) ? 'patterns.flexible.onePeriod' : 'patterns.flexible.help')}
                  value={form.flexible_start_minutes}
                  error={error('flexible_start_minutes')}
                  onChange={(value) => update({ flexible_start_minutes: value })}
                />
              </div>
              <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
                <MinutesField name="late_grace_minutes" label={t('patterns.late_grace')} hint={t('patterns.late_grace_help')} value={form.late_grace_minutes} error={error('late_grace_minutes')} onChange={(value) => update({ late_grace_minutes: value })} />
                <MinutesField name="early_leave_grace_minutes" label={t('patterns.early_grace')} hint={t('patterns.early_grace_help')} value={form.early_leave_grace_minutes} error={error('early_leave_grace_minutes')} onChange={(value) => update({ early_leave_grace_minutes: value })} />
              </div>
              <RadioGroup
                legend={t('patterns.late_from.label')}
                name="late_counts_from"
                value={form.late_counts_from}
                onChange={(late_counts_from) => update({ late_counts_from })}
                options={[
                  { value: 'PERIOD_START', label: t('patterns.late_from.start') },
                  { value: 'AFTER_GRACE', label: t('patterns.late_from.after_grace') },
                ]}
              />
              <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
                <MinutesField name="check_in_opens_before" label={t('patterns.window.in_before')} hint={t('patterns.window.in_before_help')} value={form.check_in_opens_before} error={error('check_in_opens_before')} onChange={(value) => update({ check_in_opens_before: value })} />
                <MinutesField name="check_in_closes_after" label={t('patterns.window.in_after')} hint={`${t('patterns.window.in_after_help')}${form.check_in_closes_after.trim() === '' ? ` ${t('patterns.window.in_after_empty')}` : ''}`} value={form.check_in_closes_after} error={error('check_in_closes_after')} onChange={(value) => update({ check_in_closes_after: value })} required={false} />
                <MinutesField name="check_out_opens_before" label={t('patterns.window.out_before')} hint={t('patterns.window.out_before_help')} value={form.check_out_opens_before} error={error('check_out_opens_before')} onChange={(value) => update({ check_out_opens_before: value })} required={false} />
                <MinutesField name="check_out_closes_after" label={t('patterns.window.out_after')} value={form.check_out_closes_after} error={error('check_out_closes_after')} onChange={(value) => update({ check_out_closes_after: value })} />
              </div>
              <RadioGroup
                legend={t('patterns.missing_out.label')}
                name="missing_out_rule"
                value={form.missing_out_rule}
                onChange={(missing_out_rule) => update({ missing_out_rule })}
                options={[
                  { value: 'INCOMPLETE', label: t('patterns.missing_out.incomplete') },
                  { value: 'UNTIL_END', label: t('patterns.missing_out.until_end') },
                ]}
              />
              <p className="text-xs text-muted-foreground">{t('patterns.money_note')}</p>
            </EditorSection>
          ) : null}

          <EditorSection id="overtime" title={t('patterns.section.overtime')}>
            <RadioGroup
              legend={t('patterns.ot.mode.label')}
              name="ot_mode"
              value={form.ot_mode}
              onChange={(ot_mode) => update({ ot_mode })}
              options={[
                { value: 'NONE', label: t('patterns.ot.mode.none') },
                fixed ? { value: 'AFTER_END', label: t('patterns.ot.mode.after_end') } : { value: 'AFTER_TARGET', label: t('patterns.ot.mode.after_target') },
              ]}
            />
            <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
              <MinutesField name="ot_min_minutes" label={t('patterns.ot.min')} hint={t('patterns.ot.min_help')} value={form.ot_min_minutes} error={error('ot_min_minutes')} onChange={(value) => update({ ot_min_minutes: value })} />
              <Field label={t('patterns.ot.cap')} required hint={t('patterns.ot.cap_help')} error={error('daily_cap_hours')}>
                {(control) => (
                  <Input {...control} name="daily_cap_hours" type="number" inputMode="decimal" min={1} max={10} step={0.5} dir="ltr" value={form.daily_cap_hours} onChange={(event) => update({ daily_cap_hours: event.target.value })} />
                )}
              </Field>
            </div>
            <div className="flex flex-col gap-1">
              <CheckboxField name="ot_needs_assignment" label={t('patterns.ot.needs_assignment')} checked={form.ot_needs_assignment} onChange={(ot_needs_assignment) => update({ ot_needs_assignment })} />
              {form.ot_needs_assignment ? null : <p className="text-xs text-muted-foreground">{t('patterns.ot.needs_assignment_off')}</p>}
            </div>
            <label className="flex min-h-(--control-height) items-start gap-2 text-sm">
              <input type="checkbox" checked readOnly disabled className="mt-1 size-4 accent-primary" />
              <span>
                <span className="font-medium">{t('patterns.ot.rest_days_label')}</span>
                <span className="block text-xs text-muted-foreground">{t('patterns.ot.rest_days')}</span>
              </span>
            </label>
            <p className="text-xs text-muted-foreground">{t('patterns.ot.pay_note')}</p>
          </EditorSection>

          {fixed ? (
            <EditorSection id="ramadan" title={t('patterns.section.ramadan')}>
              <CheckboxField name="ramadan" label={t('patterns.ramadan.toggle')} checked={form.ramadanEnabled} onChange={(ramadanEnabled) => update({ ramadanEnabled })} />
              <p className="text-xs text-muted-foreground">{t('patterns.ramadan.help')}</p>
              {form.ramadanEnabled ? (
                <>
                  <p className="text-xs text-muted-foreground">{t('patterns.ramadan.prefill')}</p>
                  <DayGrid prefix="ramadanDays" days={form.ramadanDays} errors={errors} onChange={(ramadanDays) => update({ ramadanDays })} caption={t('patterns.ramadan.caption')} />
                  {errors.ramadan_work_days ? <p className="text-xs font-medium text-danger-fg">{error('ramadan_work_days')}</p> : null}
                  <WarningList warnings={notices.filter((notice) => notice.code.startsWith('RAMADAN'))} title={t('patterns.warn.title')} note={t('patterns.warn.note')} />
                </>
              ) : null}
            </EditorSection>
          ) : null}

          <div className="sticky bottom-0 z-10 -mx-4 flex flex-wrap justify-end gap-2 border-t border-border bg-background/95 px-4 py-3 sm:mx-0 sm:rounded-card sm:border">
            <Button type="button" variant="outline" onClick={cancel} disabled={saving}>
              {t('common.cancel')}
            </Button>
            <Button type="submit" disabled={saving}>
              {saving ? t('common.saving') : t('patterns.save.do')}
            </Button>
          </div>
        </form>
      </div>
      {confirming && pattern ? (
        <ApplyFromDialog
          people={pattern.people_count}
          today={today}
          saving={saving}
          failure={failure}
          onClose={() => setConfirming(false)}
          onConfirm={(date) => void save(date)}
        />
      ) : null}
      {leaving ? (
        <Dialog open onOpenChange={(open) => (!open ? setLeaving(false) : undefined)}>
          <DialogContent closeLabel={t('common.close')}>
            <DialogTitle>{t('patterns.unsaved.title')}</DialogTitle>
            <DialogDescription>{t('patterns.unsaved.text')}</DialogDescription>
            <DialogFooter>
              <Button type="button" variant="outline" onClick={() => setLeaving(false)}>
                {t('patterns.unsaved.stay')}
              </Button>
              <Button type="button" variant="destructive" onClick={() => navigate(TIME_PATHS.patterns)}>
                {t('patterns.unsaved.leave')}
              </Button>
            </DialogFooter>
          </DialogContent>
        </Dialog>
      ) : null}
    </>
  );
}

/** One editor section: an accordion item (open by default) with an anchor for the desktop side list. */
function EditorSection({ id, title, children }: { id: Section; title: string; children: ReactNode }) {
  return (
    <section id={`pattern-${id}`} aria-labelledby={`pattern-${id}-title`} className="scroll-mt-4 rounded-card border border-border bg-card">
      <details open className="group">
        <summary className="flex min-h-(--control-height) cursor-pointer list-none items-center justify-between gap-2 px-4 py-3">
          <h2 id={`pattern-${id}-title`} className="text-base font-semibold">
            {title}
          </h2>
          <span aria-hidden="true" className="text-muted-foreground transition-transform group-open:rotate-180">
            ▾
          </span>
        </summary>
        <div className="flex flex-col gap-4 border-t border-border px-4 py-4">{children}</div>
      </details>
    </section>
  );
}

function MinutesField({
  name,
  label,
  hint,
  value,
  error,
  onChange,
  required = true,
}: {
  name: string;
  label: string;
  hint?: string;
  value: string;
  error?: string;
  onChange: (value: string) => void;
  required?: boolean;
}) {
  return (
    <Field label={label} hint={hint} error={error} required={required}>
      {(control) => (
        <Input {...control} name={name} type="number" inputMode="numeric" min={0} step={1} dir="ltr" value={value} onChange={(event) => onChange(event.target.value)} />
      )}
    </Field>
  );
}

/** The weekly grid of a FIXED pattern: per weekday on/off, 1–3 periods with breaks; other days follow the first. */
function DayGrid({
  prefix,
  days,
  errors,
  onChange,
  caption,
}: {
  prefix: 'days' | 'ramadanDays';
  days: DaysForm;
  errors: FormErrors;
  onChange: (days: DaysForm) => void;
  caption: string;
}) {
  const { t } = useScheduleTranslation();
  const message = useMessage();
  const hours = useHours();
  const first = firstWorkingDay(days);
  const firstName = first ? t(`weekday.${first}`) : '';
  const week = SAUDI_WEEK.reduce((sum, day) => sum + dayWork(effectivePeriods(days, day)).work, 0);

  function setDay(weekday: number, patch: Partial<DaysForm[number]>) {
    onChange({ ...days, [weekday]: { ...days[weekday]!, ...patch } });
  }

  function setPeriod(weekday: number, index: number, patch: Partial<DaysForm[number]['periods'][number]>) {
    const periods = days[weekday]!.periods.map((period, i) => (i === index ? { ...period, ...patch } : period));
    setDay(weekday, { periods });
  }

  function copyFirstToAll() {
    if (!first) return;
    onChange(Object.fromEntries(SAUDI_WEEK.map((day) => [day, { ...days[day]!, custom: false }])));
  }

  return (
    <div role="group" aria-label={caption} className="flex flex-col gap-3">
      <div className="hidden grid-cols-12 gap-3 px-3 text-xs font-medium text-muted-foreground md:grid" aria-hidden="true">
        <span className="col-span-2">{t('patterns.day.col.day')}</span>
        <span className="col-span-2">{t('patterns.day.col.working')}</span>
        <span className="col-span-8">{t('patterns.day.col.periods')}</span>
      </div>
      {SAUDI_WEEK.map((weekday) => {
        const day = days[weekday]!;
        const name = t(`weekday.${weekday}`);
        const follows = day.working && first !== weekday && !day.custom;
        const editable = day.working && !follows;
        const total = dayWork(effectivePeriods(days, weekday)).work;
        const overlap = errors[`${prefix}.${weekday}.overlap`];
        return (
          <fieldset key={weekday} className="rounded-input border border-border p-3 md:grid md:grid-cols-12 md:items-start md:gap-3">
            <legend className="sr-only">{name}</legend>
            <span aria-hidden="true" className="font-medium md:col-span-2">
              {name}
            </span>
            <label className="flex min-h-(--control-height) items-center gap-2 text-sm md:col-span-2">
              <input
                type="checkbox"
                name={`${prefix}-${weekday}-working`}
                aria-label={t('patterns.workdayOf', { day: name })}
                checked={day.working}
                onChange={(event) => setDay(weekday, { working: event.target.checked, custom: false })}
                className="size-4 accent-primary"
              />
              <span aria-hidden="true">{day.working ? t('patterns.workday') : t('patterns.weekRest')}</span>
            </label>
            <div className="flex min-w-0 flex-col gap-2 md:col-span-8">
              {!day.working ? (
                <span className="text-sm text-muted-foreground">{t('patterns.rest')}</span>
              ) : follows ? (
                <div className="flex flex-wrap items-center gap-2 text-sm">
                  <span className="text-muted-foreground">{t('patterns.sameAs', { day: firstName })}</span>
                  <Button type="button" size="sm" variant="outline" aria-label={t('patterns.customizeOf', { day: name })} onClick={() => setDay(weekday, { custom: true, periods: effectivePeriods(days, weekday).map((p) => ({ ...p })) })}>
                    {t('patterns.customize')}
                  </Button>
                </div>
              ) : null}
              {editable
                ? day.periods.map((period, index) => {
                    const n = index + 1;
                    const at = `${prefix}.${weekday}.${index}`;
                    const startError = errors[`${at}.start`];
                    const endError = errors[`${at}.end`];
                    const breakError = errors[`${at}.break`];
                    return (
                      <div key={index} className="flex flex-col gap-1">
                        <div className="flex flex-wrap items-center gap-2">
                          <span className="w-full text-xs text-muted-foreground sm:w-auto">{t('patterns.period.label', { n })}</span>
                          <Input
                            type="time"
                            step={300}
                            dir="ltr"
                            className="w-32"
                            aria-label={t('patterns.period.startOf', { n, day: name })}
                            aria-invalid={startError ? true : undefined}
                            value={period.start}
                            onChange={(event) => setPeriod(weekday, index, { start: event.target.value })}
                          />
                          <span aria-hidden="true">→</span>
                          <Input
                            type="time"
                            step={300}
                            dir="ltr"
                            className="w-32"
                            aria-label={t('patterns.period.endOf', { n, day: name })}
                            aria-invalid={endError ? true : undefined}
                            value={period.end}
                            onChange={(event) => setPeriod(weekday, index, { end: event.target.value })}
                          />
                          {endsNextDay(period.start, period.end) ? (
                            <span className="inline-flex items-center gap-1 rounded-badge border border-info-border bg-info-bg px-2 py-0.5 text-xs text-info-fg">
                              <MoonIcon className="size-3.5" aria-hidden="true" />
                              {t('patterns.next_day')}
                            </span>
                          ) : null}
                          <label className="inline-flex items-center gap-2 text-xs">
                            <span>{t('patterns.break')}</span>
                            <Input
                              type="number"
                              min={0}
                              max={180}
                              step={5}
                              inputMode="numeric"
                              dir="ltr"
                              className="w-20"
                              aria-label={t('patterns.period.breakOf', { n, day: name })}
                              aria-invalid={breakError ? true : undefined}
                              value={period.breakMinutes}
                              onChange={(event) => setPeriod(weekday, index, { breakMinutes: event.target.value })}
                            />
                          </label>
                          {day.periods.length > 1 ? (
                            <Button type="button" size="icon" variant="ghost" aria-label={t('patterns.period.removeOf', { n, day: name })} onClick={() => setDay(weekday, { periods: day.periods.filter((_, i) => i !== index) })}>
                              <Trash2Icon aria-hidden="true" />
                            </Button>
                          ) : null}
                        </div>
                        {[startError, endError, breakError].filter(Boolean).map((item, i) => (
                          <p key={i} className="text-xs font-medium text-danger-fg">
                            {message(item!)}
                          </p>
                        ))}
                      </div>
                    );
                  })
                : null}
              {editable ? (
                <div className="flex flex-wrap items-center gap-2">
                  {day.periods.length < MAX_PERIODS_PER_DAY ? (
                    <Button type="button" size="sm" variant="outline" aria-label={t('patterns.period.addTo', { day: name })} onClick={() => setDay(weekday, { periods: [...day.periods, { start: '17:00', end: '21:00', breakMinutes: '0' }] })}>
                      <PlusIcon aria-hidden="true" />
                      {t('patterns.period.add')}
                    </Button>
                  ) : (
                    <span className="text-xs text-muted-foreground">{t('patterns.period.max')}</span>
                  )}
                  {day.custom && first !== weekday ? (
                    <Button type="button" size="sm" variant="ghost" onClick={() => setDay(weekday, { custom: false })}>
                      {t('patterns.followFirst', { day: firstName })}
                    </Button>
                  ) : null}
                </div>
              ) : null}
              {overlap ? <p className="text-xs font-medium text-danger-fg">{message(overlap)}</p> : null}
              {day.working ? <span className="text-xs text-muted-foreground">{t('patterns.day_total', { hours: hours(total) })}</span> : null}
            </div>
          </fieldset>
        );
      })}
      <div className="flex flex-wrap items-center justify-between gap-2">
        {first ? (
          <Button type="button" size="sm" variant="outline" onClick={copyFirstToAll}>
            <CopyIcon aria-hidden="true" />
            {t('patterns.copy_first', { day: firstName })}
          </Button>
        ) : (
          <span />
        )}
        <span className="text-sm font-medium">{t('patterns.week_total', { hours: hours(week) })}</span>
      </div>
    </div>
  );
}

function OpenFields({
  form,
  update,
  error,
}: {
  form: PatternForm;
  update: (patch: Partial<PatternForm>) => void;
  error: (field: string) => string | undefined;
}) {
  const { t } = useScheduleTranslation();
  const daily = form.open_mode === 'DAILY';
  return (
    <>
      <RadioGroup
        legend={t('patterns.open.mode.label')}
        name="open_mode"
        value={form.open_mode}
        onChange={(open_mode) => update({ open_mode, open_required_hours: open_mode === 'DAILY' ? '8' : '40' })}
        options={[
          { value: 'DAILY', label: t('patterns.open.mode.daily') },
          { value: 'WEEKLY', label: t('patterns.open.mode.weekly') },
        ]}
      />
      <Field
        label={t('patterns.open.required')}
        required
        hint={daily ? t('patterns.open.requiredHintDaily') : t('patterns.open.requiredHintWeekly')}
        error={error('open_required_hours')}
      >
        {(control) => (
          <Input {...control} name="open_required_hours" type="number" inputMode="decimal" min={1} max={daily ? 12 : 60} step={0.5} dir="ltr" className="max-w-40" value={form.open_required_hours} onChange={(event) => update({ open_required_hours: event.target.value })} />
        )}
      </Field>
      <fieldset className="flex flex-col gap-2">
        <legend className="mb-1 text-sm font-medium">{t('patterns.open.days')}</legend>
        <div className="flex flex-wrap gap-x-4 gap-y-1">
          {SAUDI_WEEK.map((day) => (
            <CheckboxField
              key={day}
              name={`open_day_${day}`}
              label={t(`weekday.${day}`)}
              checked={form.open_work_days.includes(day)}
              onChange={(checked) =>
                update({ open_work_days: checked ? [...form.open_work_days, day] : form.open_work_days.filter((value) => value !== day) })
              }
            />
          ))}
        </div>
      </fieldset>
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
        <Field label={t('patterns.open.earliest')} hint={t('patterns.open.windowHint')} error={error('open_earliest')}>
          {(control) => <Input {...control} name="open_earliest" type="time" step={300} dir="ltr" value={form.open_earliest} onChange={(event) => update({ open_earliest: event.target.value })} />}
        </Field>
        <Field label={t('patterns.open.latest')} error={error('open_latest')}>
          {(control) => <Input {...control} name="open_latest" type="time" step={300} dir="ltr" value={form.open_latest} onChange={(event) => update({ open_latest: event.target.value })} />}
        </Field>
      </div>
    </>
  );
}

/** «تطبيق التعديل»: a pattern in use changes from a date ≥ tomorrow; past days never change (D4). */
function ApplyFromDialog({
  people,
  today,
  saving,
  failure,
  onClose,
  onConfirm,
}: {
  people: number;
  today: string;
  saving: boolean;
  failure: ApiFailure | null;
  onClose: () => void;
  onConfirm: (date: string) => void;
}) {
  const { t } = useScheduleTranslation();
  const dates = useDateFormatters();
  const tomorrow = addDays(today, 1);
  const [date, setDate] = useState(tomorrow);
  const invalid = !date || date < tomorrow;
  return (
    <Dialog open onOpenChange={(open) => (!open && !saving ? onClose() : undefined)}>
      <DialogContent closeLabel={t('common.close')}>
        <DialogTitle>{t('patterns.save.affectsTitle')}</DialogTitle>
        <DialogDescription>
          {t('patterns.save.affects', { people: t('common.employees', { count: people }), date: dates.civil(invalid ? tomorrow : date) })}
        </DialogDescription>
        <Field label={t('patterns.save.from')} required hint={t('patterns.save.fromHint')} error={invalid ? t('patterns.err.fromTomorrow') : undefined}>
          {(control) => <Input {...control} name="apply_from" type="date" dir="ltr" min={tomorrow} value={date} onChange={(event) => setDate(event.target.value)} />}
        </Field>
        {failure ? <RefusalMessage failure={failure} /> : null}
        <DialogFooter>
          <Button type="button" variant="outline" onClick={onClose} disabled={saving}>
            {t('common.cancel')}
          </Button>
          <Button type="button" disabled={saving || invalid} onClick={() => onConfirm(date)}>
            {saving ? t('common.saving') : t('patterns.save.confirm')}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
