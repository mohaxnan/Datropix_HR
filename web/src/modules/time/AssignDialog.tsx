import { PlusIcon, Trash2Icon } from 'lucide-react';
import { type FormEvent, useRef, useState } from 'react';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { CheckboxField, usePick } from '@/modules/approvals/approvalsUi';
import { scheduleApi } from './scheduleApi';
import {
  type AssignForm,
  type AssignKind,
  type FormErrors,
  MAX_PERIODS_PER_DAY,
  type Overlap,
  SAUDI_WEEK,
  newAssignForm,
  overlapsOf,
  toChangeInput,
  validateAssignForm,
} from './scheduleModel';
import type { WorkPattern } from './scheduleTypes';
import { RadioGroup, RefusalMessage, textareaClasses, useMessage } from './scheduleUi';
import { useScheduleTranslation } from './useScheduleTranslation';

export interface AssignTarget {
  employeeIds: string[];
  from: string;
  to?: string;
  kind?: AssignKind;
  /** Opens as "make these days rest days" (temporary). */
  restDay?: boolean;
}

/**
 * «تعيين دوام» (spec ux/07 §4): standing / dated temporary / open, for selected employees or an org unit.
 * Always creates DRAFT changes; «إضافة ونشر مباشرة» still opens the publish review.
 */
export function AssignDialog({
  target,
  patterns,
  units,
  employeeName,
  today,
  canPublish,
  canChangePast,
  canCustomTimes,
  onClose,
  onAdded,
}: {
  target: AssignTarget;
  patterns: readonly WorkPattern[];
  units: ReadonlyArray<{ id: string; name: string }>;
  employeeName: (id: string) => string;
  today: string;
  canPublish: boolean;
  canChangePast: boolean;
  canCustomTimes: boolean;
  onClose: () => void;
  /** `publish` = the user chose «إضافة ونشر مباشرة» (the caller opens the review). */
  onAdded: (result: { publish: boolean; from: string; to: string; employeeIds: string[] }) => void;
}) {
  const { t } = useScheduleTranslation();
  const client = useApiClient();
  const pick = usePick();
  const dates = useDateFormatters();
  const message = useMessage();
  const formRef = useRef<HTMLFormElement>(null);
  const [form, setForm] = useState<AssignForm>(() => newAssignForm(target));
  const [errors, setErrors] = useState<FormErrors>({});
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [overlaps, setOverlaps] = useState<Overlap[]>([]);
  const [saving, setSaving] = useState(false);
  const [publishAfter, setPublishAfter] = useState(false);
  const employeeCount = target.employeeIds.length;
  const unit = form.target === 'unit';
  const temporary = !unit && form.kind === 'temporary';
  const past = Boolean(form.from) && form.from < today;
  const listed = patterns.filter((pattern) => pattern.active && (form.kind === 'open' ? pattern.kind === 'OPEN' : pattern.kind === 'FIXED'));

  function update(patch: Partial<AssignForm>) {
    setForm((previous) => ({ ...previous, ...patch }));
    setOverlaps([]);
  }

  async function add(publish: boolean, replaceOverlaps = false) {
    const found = validateAssignForm(form, { today, canChangePast, employeeCount });
    setErrors(found);
    setFailure(null);
    if (Object.keys(found).length > 0) {
      requestAnimationFrame(() => formRef.current?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus());
      return;
    }
    setSaving(true);
    setPublishAfter(publish);
    const outcome = await callApi(() =>
      scheduleApi.createChanges(client, toChangeInput(form, { employeeIds: target.employeeIds, today, replaceOverlaps })),
    );
    setSaving(false);
    if (outcome.ok) {
      const ends = outcome.data.items.map((item) => item.effective_to ?? item.effective_from);
      onAdded({
        publish,
        from: form.from,
        to: [form.to || form.from, ...ends].sort().at(-1)!,
        employeeIds: target.employeeIds,
      });
      return;
    }
    const found409 = overlapsOf(outcome.failure);
    if (found409.length > 0) {
      setOverlaps(found409);
      return;
    }
    setFailure(outcome.failure);
  }

  function submit(event: FormEvent) {
    event.preventDefault();
    void add(false);
  }

  const error = (field: string) => (errors[field] ? message(errors[field]!) : undefined);
  const toHint = form.kind === 'temporary' ? t('assign.toHint.temporary') : form.kind === 'open' ? t('assign.toHint.open') : t('assign.toHint.standing');

  return (
    <Dialog open onOpenChange={(open) => (!open && !saving ? onClose() : undefined)}>
      <DialogContent closeLabel={t('common.close')} className="max-w-2xl">
        <DialogTitle>{t('assign.title')}</DialogTitle>
        <DialogDescription>{t('assign.draft_info')}</DialogDescription>
        <form ref={formRef} noValidate onSubmit={submit} className="flex flex-col gap-4">
          {Object.keys(errors).length > 0 ? (
            <InlineMessage tone="danger" role="alert">
              {t('assign.err.summary')}
            </InlineMessage>
          ) : failure ? (
            <RefusalMessage failure={failure} />
          ) : null}
          {overlaps.length > 0 ? (
            <InlineMessage tone="warning" role="alert">
              <p className="font-medium">{t('assign.overlapTitle')}</p>
              <ul className="mt-1 list-disc ps-5">
                {overlaps.map((overlap) => (
                  <li key={`${overlap.employeeId}-${overlap.from}`}>
                    {t('assign.overlap', {
                      name: employeeName(overlap.employeeId),
                      range: t('common.range', { from: dates.civil(overlap.from), to: dates.civil(overlap.to) }),
                    })}
                  </li>
                ))}
              </ul>
              <div className="mt-2 flex flex-wrap gap-2">
                <Button type="button" size="sm" onClick={() => void add(publishAfter, true)} disabled={saving}>
                  {t('assign.replace_overlap')}
                </Button>
                <Button type="button" size="sm" variant="outline" onClick={onClose} disabled={saving}>
                  {t('common.cancel')}
                </Button>
              </div>
            </InlineMessage>
          ) : null}

          <RadioGroup
            legend={t('assign.who.label')}
            name="target"
            value={form.target}
            onChange={(value) => update({ target: value, kind: value === 'unit' ? 'standing' : form.kind })}
            options={[
              { value: 'employees', label: t('assign.who.selected', { count: employeeCount }), disabled: employeeCount === 0 },
              { value: 'unit', label: t('assign.who.unit'), help: t('assign.who.unitStanding') },
            ]}
          />
          {unit ? (
            <Field label={t('assign.who.unit')} required error={error('org_unit_id')}>
              {(control) => (
                <Select {...control} name="org_unit_id" value={form.org_unit_id} onChange={(event) => update({ org_unit_id: event.target.value })}>
                  <option value="">{t('assign.who.chooseUnit')}</option>
                  {units.map((item) => (
                    <option key={item.id} value={item.id}>
                      {item.name}
                    </option>
                  ))}
                </Select>
              )}
            </Field>
          ) : null}
          {errors.employee_ids ? <p className="text-xs font-medium text-danger-fg">{error('employee_ids')}</p> : null}

          <RadioGroup
            legend={t('assign.kind.label')}
            name="kind"
            value={form.kind}
            onChange={(kind) => update({ kind, shift_id: '', custom: false, rest_day: false })}
            options={(['standing', 'temporary', 'open'] as const).map((kind) => ({
              value: kind,
              label: t(`assign.kind.${kind}`),
              help: t(`assign.kind.help.${kind}`),
              disabled: unit && kind !== 'standing',
            }))}
          />

          {temporary && form.custom ? (
            <fieldset className="flex flex-col gap-2">
              <legend className="mb-1 text-sm font-medium">{t('assign.custom')}</legend>
              <p className="text-xs text-muted-foreground">{t('assign.customHint')}</p>
              {form.customPeriods.map((period, index) => {
                const n = index + 1;
                const setPeriod = (patch: Partial<typeof period>) =>
                  update({ customPeriods: form.customPeriods.map((item, i) => (i === index ? { ...item, ...patch } : item)) });
                return (
                  <div key={index} className="flex flex-wrap items-center gap-2">
                    <span className="text-xs text-muted-foreground">{t('patterns.period.label', { n })}</span>
                    <Input type="time" step={300} dir="ltr" className="w-32" aria-label={`${t('patterns.period.label', { n })}: ${t('patterns.period.start')}`} aria-invalid={errors[`custom.${index}`] ? true : undefined} value={period.start} onChange={(event) => setPeriod({ start: event.target.value })} />
                    <span aria-hidden="true">→</span>
                    <Input type="time" step={300} dir="ltr" className="w-32" aria-label={`${t('patterns.period.label', { n })}: ${t('patterns.period.end')}`} value={period.end} onChange={(event) => setPeriod({ end: event.target.value })} />
                    <Input type="number" min={0} max={180} step={5} dir="ltr" className="w-20" aria-label={`${t('patterns.period.label', { n })}: ${t('patterns.break')}`} value={period.breakMinutes} onChange={(event) => setPeriod({ breakMinutes: event.target.value })} />
                    {form.customPeriods.length > 1 ? (
                      <Button type="button" size="icon" variant="ghost" aria-label={t('patterns.period.remove', { n })} onClick={() => update({ customPeriods: form.customPeriods.filter((_, i) => i !== index) })}>
                        <Trash2Icon aria-hidden="true" />
                      </Button>
                    ) : null}
                  </div>
                );
              })}
              {Object.entries(errors)
                .filter(([key]) => key.startsWith('custom.'))
                .map(([key, value]) => (
                  <p key={key} className="text-xs font-medium text-danger-fg">
                    {message(value)}
                  </p>
                ))}
              <div className="flex flex-wrap gap-2">
                {form.customPeriods.length < MAX_PERIODS_PER_DAY ? (
                  <Button type="button" size="sm" variant="outline" onClick={() => update({ customPeriods: [...form.customPeriods, { start: '17:00', end: '21:00', breakMinutes: '0' }] })}>
                    <PlusIcon aria-hidden="true" />
                    {t('patterns.period.add')}
                  </Button>
                ) : null}
                <Button type="button" size="sm" variant="ghost" onClick={() => update({ custom: false })}>
                  {t('assign.customOff')}
                </Button>
              </div>
            </fieldset>
          ) : temporary && form.rest_day ? null : (
            <div className="flex flex-col gap-2">
              <Field label={t('assign.pattern')} required error={error('shift_id')} hint={listed.length === 0 ? t('assign.noPatterns') : undefined}>
                {(control) => (
                  <Select {...control} name="shift_id" value={form.shift_id} onChange={(event) => update({ shift_id: event.target.value })}>
                    <option value="">{t('assign.choosePattern')}</option>
                    {listed.map((pattern) => (
                      <option key={pattern.id} value={pattern.id}>
                        {pick(pattern.name_ar, pattern.name_en)}
                      </option>
                    ))}
                  </Select>
                )}
              </Field>
              {temporary && canCustomTimes ? (
                <div>
                  <Button type="button" size="sm" variant="outline" onClick={() => update({ custom: true, shift_id: '' })}>
                    {t('assign.custom')}
                  </Button>
                </div>
              ) : null}
            </div>
          )}
          {temporary && !form.custom ? (
            <CheckboxField name="rest_day" label={t('assign.rest')} checked={form.rest_day} onChange={(rest_day) => update({ rest_day, shift_id: '' })} />
          ) : null}

          <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
            <Field label={t('assign.from')} required error={error('from')}>
              {(control) => (
                <Input {...control} name="from" type="date" dir="ltr" min={canChangePast ? undefined : today} value={form.from} onChange={(event) => update({ from: event.target.value })} />
              )}
            </Field>
            <Field label={t('assign.to')} required={form.kind === 'temporary'} hint={toHint} error={error('to')}>
              {(control) => (
                <Input {...control} name="to" type="date" dir="ltr" min={form.from || undefined} value={form.to} onChange={(event) => update({ to: event.target.value })} />
              )}
            </Field>
          </div>

          {temporary ? (
            <fieldset className="flex flex-col gap-2">
              <legend className="mb-1 text-sm font-medium">{t('assign.weekdays')}</legend>
              <CheckboxField name="all_weekdays" label={t('assign.weekdaysAll')} checked={form.allWeekdays} onChange={(allWeekdays) => update({ allWeekdays })} />
              {form.allWeekdays ? null : (
                <div className="flex flex-wrap gap-x-4 gap-y-1">
                  {SAUDI_WEEK.map((day) => (
                    <CheckboxField
                      key={day}
                      name={`weekday_${day}`}
                      label={t(`weekday.${day}`)}
                      checked={form.weekdays.includes(day)}
                      onChange={(checked) => update({ weekdays: checked ? [...form.weekdays, day] : form.weekdays.filter((value) => value !== day) })}
                    />
                  ))}
                </div>
              )}
              {errors.weekdays ? <p className="text-xs font-medium text-danger-fg">{error('weekdays')}</p> : null}
            </fieldset>
          ) : null}

          <Field label={t('assign.note')} hint={t('assign.noteHint')} error={error('note')}>
            {(control) => (
              <textarea {...control} name="note" rows={2} maxLength={200} className={textareaClasses} value={form.note} onChange={(event) => update({ note: event.target.value })} />
            )}
          </Field>
          {past ? (
            <Field label={t('assign.reason')} required hint={t('assign.reasonHint')} error={error('change_reason')}>
              {(control) => (
                <textarea {...control} name="change_reason" rows={2} maxLength={300} className={textareaClasses} value={form.change_reason} onChange={(event) => update({ change_reason: event.target.value })} />
              )}
            </Field>
          ) : null}

          <InlineMessage tone="info">{t('assign.draft_info')}</InlineMessage>
          <DialogFooter>
            <Button type="button" variant="outline" onClick={onClose} disabled={saving}>
              {t('common.cancel')}
            </Button>
            {canPublish ? (
              <Button type="button" variant="secondary" onClick={() => void add(true)} disabled={saving}>
                {t('assign.add_publish')}
              </Button>
            ) : null}
            <Button type="submit" disabled={saving}>
              {saving ? t('common.saving') : t('assign.add_draft')}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
