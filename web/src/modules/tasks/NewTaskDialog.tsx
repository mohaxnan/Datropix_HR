import { ArrowDownIcon, ArrowUpIcon, PlusIcon, Trash2Icon } from 'lucide-react';
import { type FormEvent, useRef, useState } from 'react';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { useMyMembershipId, usePick } from '@/modules/approvals/approvalsUi';
import { moveItem } from '@/modules/approvals/approvalsForms';
import { useVisibleEmployees } from '@/modules/people/employeeDirectory';
import { AssigneeChoice, TextArea, knownFailureKey } from './TaskDialogs';
import { tasksApi } from './tasksApi';
import {
  CHECKLIST_MAX_ITEMS,
  CHECKLIST_TEXT_MAX,
  DETAILS_MAX,
  EMPTY_REPEAT,
  type NewTaskErrors,
  type NewTaskValues,
  REPEAT_COUNT_MAX,
  REPEAT_INTERVAL_MAX,
  TITLE_MAX,
  TITLE_MIN,
  dayOfMonth,
  emptyTaskValues,
  isoWeekday,
  validateNewTask,
} from './tasksModel';
import { REPEAT_ENDS, REPEAT_FREQUENCIES, TASK_PRIORITIES, type Task, type TaskPriority, type TaskTemplate } from './tasksTypes';
import { useRecordName } from './tasksUi';
import { useTaskDirectory } from './useTaskDirectory';
import { useTasksTranslation } from './useTasksTranslation';

const WEEKDAYS = [7, 1, 2, 3, 4, 5, 6] as const;

/** Adds N days to a civil date. */
function addDays(date: string, days: number): string {
  const at = new Date(`${date}T00:00:00Z`);
  at.setUTCDate(at.getUTCDate() + days);
  return at.toISOString().slice(0, 10);
}

/**
 * «مهمة جديدة» (spec 11 §4). Person or role pool, the employee concerned, an optional record link (given
 * by the page that opened the dialog), due date + time, priority, checklist, repeat. «إنشاء وإضافة أخرى»
 * keeps the dialog open with a fresh form. The server checks reach (D6) and the record's target state.
 */
export function NewTaskDialog({
  prefill,
  onClose,
  onCreated,
}: {
  prefill?: Partial<NewTaskValues>;
  onClose: () => void;
  onCreated: (task: Task, keepOpen: boolean) => void;
}) {
  const { t } = useTasksTranslation();
  const client = useApiClient();
  const me = useMyMembershipId();
  const today = useTodayCivilDate();
  const dates = useDateFormatters();
  const pick = usePick();
  const recordName = useRecordName();
  const directory = useTaskDirectory();
  const employees = useVisibleEmployees({ activeOnly: true });
  const templates = useApiLoad(() => tasksApi.templates(client), [client]);
  const [values, setValues] = useState<NewTaskValues>(() => emptyTaskValues(me, prefill));
  const [errors, setErrors] = useState<NewTaskErrors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [created, setCreated] = useState<string | null>(null);
  const formRef = useRef<HTMLFormElement>(null);
  const keepOpen = useRef(false);

  const set = <K extends keyof NewTaskValues>(key: K, value: NewTaskValues[K]) => setValues((v) => ({ ...v, [key]: value }));
  const setRepeat = (patch: Partial<NewTaskValues['repeat']>) => setValues((v) => ({ ...v, repeat: { ...v.repeat, ...patch } }));
  const err = (key: keyof NewTaskErrors, params: Record<string, unknown> = {}) => {
    const code = errors[key];
    return typeof code === 'string' ? t(`form.err.${code}`, params) : undefined;
  };

  const templateList: readonly TaskTemplate[] =
    templates.state.status === 'ready' && Array.isArray(templates.state.data.items)
      ? templates.state.data.items.filter((tpl) => !tpl.archived_at)
      : [];

  function applyTemplate(id: string) {
    const tpl = templateList.find((x) => x.id === id);
    if (!tpl) {
      set('templateId', '');
      return;
    }
    setValues((v) => ({
      ...v,
      templateId: tpl.id,
      // Placeholders are filled by the server for automatic tasks; here the person writes the final title.
      title: tpl.title_pattern.replace(/\{(employee|record_number|date)\}/g, '').replace(/\s{2,}/g, ' ').trim(),
      details: tpl.details ?? '',
      priority: tpl.priority,
      dueOn: typeof tpl.due_offset_days === 'number' ? addDays(today, tpl.due_offset_days) : v.dueOn,
      checklist: [...tpl.checklist],
      assigneeKind: tpl.assignee?.kind === 'ROLE' ? 'role' : v.assigneeKind,
      poolRole: tpl.assignee?.kind === 'ROLE' && tpl.assignee.role_id ? tpl.assignee.role_id : v.poolRole,
      assignee: tpl.assignee?.kind === 'PERSON' && tpl.assignee.membership_id ? tpl.assignee.membership_id : v.assignee,
    }));
  }

  async function submit(event: FormEvent) {
    event.preventDefault();
    const { errors: found, input } = validateNewTask(values, today);
    setErrors(found);
    setCreated(null);
    if (!input) {
      requestAnimationFrame(() => formRef.current?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus());
      return;
    }
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() => tasksApi.create(client, input));
    setSaving(false);
    if (!outcome.ok) {
      setFailure(outcome.failure);
      return;
    }
    onCreated(outcome.data, keepOpen.current);
    if (keepOpen.current) {
      setValues(emptyTaskValues(me, prefill));
      setCreated(outcome.data.number);
      requestAnimationFrame(() => formRef.current?.querySelector<HTMLElement>('input[name="title"]')?.focus());
    }
  }

  const known = knownFailureKey(failure);
  const fieldError = failure?.details.find((d) => d.field === 'assignee_membership_id' || d.field === 'pool_role_id');
  const items = values.checklist;
  const repeat = values.repeat;

  return (
    <Dialog open onOpenChange={(open) => (!open && !saving ? onClose() : undefined)}>
      <DialogContent closeLabel={t('common.close')} className="max-w-2xl">
        <DialogTitle>{t('new.dialog_title')}</DialogTitle>
        <DialogDescription>{t('new.dialog_text')}</DialogDescription>
        <form ref={formRef} noValidate onSubmit={(event) => void submit(event)} className="flex flex-col gap-4">
          <div role="status" aria-live="polite">
            {created ? <InlineMessage tone="success">{t('notice.created_more', { number: created })}</InlineMessage> : null}
          </div>
          {Object.keys(errors).length > 0 ? (
            <InlineMessage tone="danger" role="alert">
              {t('form.summary')}
            </InlineMessage>
          ) : known ? (
            <InlineMessage tone="danger" role="alert">
              {t(known)}
            </InlineMessage>
          ) : fieldError ? (
            <InlineMessage tone="danger" role="alert">
              {t('err.OUT_OF_REACH')}
            </InlineMessage>
          ) : failure ? (
            <SaveFailureMessage failure={failure} />
          ) : null}

          {templateList.length > 0 ? (
            <Field label={t('new.template')} hint={t('new.template_hint')}>
              {(control) => (
                <Select {...control} name="template" value={values.templateId} onChange={(e) => applyTemplate(e.target.value)}>
                  <option value="">{t('new.no_template')}</option>
                  {templateList.map((tpl) => (
                    <option key={tpl.id} value={tpl.id}>
                      {pick(tpl.name_ar, tpl.name_en)}
                    </option>
                  ))}
                </Select>
              )}
            </Field>
          ) : null}

          <Field label={t('new.title')} error={err('title', { min: TITLE_MIN, max: TITLE_MAX })} required>
            {(control) => (
              <Input {...control} name="title" autoComplete="off" value={values.title} onChange={(e) => set('title', e.target.value)} />
            )}
          </Field>
          <Field label={t('new.details')} hint={t('new.details_hint', { max: DETAILS_MAX })} error={err('details', { max: DETAILS_MAX })}>
            {(control) => <TextArea {...control} name="details" value={values.details} onChange={(e) => set('details', e.target.value)} />}
          </Field>

          <AssigneeChoice
            kind={values.assigneeKind}
            onKind={(kind) => set('assigneeKind', kind)}
            person={values.assignee}
            onPerson={(value) => set('assignee', value)}
            role={values.poolRole}
            onRole={(value) => set('poolRole', value)}
            personError={err('assignee')}
            roleError={err('poolRole')}
            directory={directory}
          />

          <Field label={t('new.subject')} hint={t('new.subject_hint')}>
            {(control) => (
              <Select
                {...control}
                name="subject"
                value={values.subject}
                onChange={(e) => set('subject', e.target.value)}
                disabled={employees.state.status === 'loading'}
              >
                <option value="">{t('new.no_subject')}</option>
                {employees.state.status === 'ready'
                  ? employees.state.data.items.map((emp) => (
                      <option key={emp.id} value={emp.id}>
                        {`${pick(emp.full_name_ar, emp.full_name_en)} · ${emp.employee_code}`}
                      </option>
                    ))
                  : null}
              </Select>
            )}
          </Field>

          {values.record ? (
            <fieldset className="flex flex-col gap-2 rounded-card border border-border p-3">
              <legend className="px-1 text-sm font-medium">{t('new.record')}</legend>
              <p className="text-sm">{recordName(values.record.type)}</p>
              <label className="flex min-h-(--control-height) items-center gap-2 text-sm">
                <input
                  type="checkbox"
                  name="close-on-record"
                  className="size-4 accent-primary"
                  checked={values.closeOnRecord}
                  onChange={(e) => set('closeOnRecord', e.target.checked)}
                />
                {t('new.close_on_record')}
              </label>
              <p className="text-xs text-muted-foreground">{t('new.close_on_record_hint')}</p>
              <div>
                <Button type="button" variant="ghost" size="sm" onClick={() => setValues((v) => ({ ...v, record: null, closeOnRecord: false }))}>
                  {t('new.unlink_record')}
                </Button>
              </div>
            </fieldset>
          ) : null}

          <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
            <Field label={t('new.due')} hint={values.dueOn ? dates.civil(values.dueOn) : t('new.due_hint')} error={err('dueOn')}>
              {(control) => (
                <Input {...control} type="date" name="due_on" min={today} value={values.dueOn} onChange={(e) => set('dueOn', e.target.value)} />
              )}
            </Field>
            <Field label={t('new.due_time')} hint={t('new.due_time_hint')} error={err('dueTime')}>
              {(control) => (
                <Input {...control} type="time" name="due_time" value={values.dueTime} onChange={(e) => set('dueTime', e.target.value)} />
              )}
            </Field>
          </div>

          <Field label={t('new.priority')}>
            {(control) => (
              <Select {...control} name="priority" value={values.priority} onChange={(e) => set('priority', e.target.value as TaskPriority)}>
                {TASK_PRIORITIES.map((p) => (
                  <option key={p} value={p}>
                    {t(`priority.${p}`)}
                  </option>
                ))}
              </Select>
            )}
          </Field>

          <fieldset className="flex flex-col gap-2">
            <legend className="mb-1 text-sm font-medium">{t('new.checklist')}</legend>
            {items.length === 0 ? <p className="text-xs text-muted-foreground">{t('new.checklist_hint', { max: CHECKLIST_MAX_ITEMS })}</p> : null}
            <ol className="flex flex-col gap-2">
              {items.map((item, index) => (
                <li key={index} className="flex items-start gap-2">
                  <Field
                    className="flex-1"
                    label={<span className="sr-only">{t('new.checklist_item', { n: index + 1 })}</span>}
                    error={errors.checklistItems?.[index] ? t(`form.err.${errors.checklistItems[index]}`, { max: CHECKLIST_TEXT_MAX }) : undefined}
                  >
                    {(control) => (
                      <Input
                        {...control}
                        name={`checklist-${index}`}
                        value={item}
                        onChange={(e) => set('checklist', items.map((x, i) => (i === index ? e.target.value : x)))}
                      />
                    )}
                  </Field>
                  <Button type="button" variant="ghost" size="icon" aria-label={t('new.item_up', { n: index + 1 })} disabled={index === 0} onClick={() => set('checklist', moveItem(items, index, -1))}>
                    <ArrowUpIcon aria-hidden="true" />
                  </Button>
                  <Button type="button" variant="ghost" size="icon" aria-label={t('new.item_down', { n: index + 1 })} disabled={index === items.length - 1} onClick={() => set('checklist', moveItem(items, index, 1))}>
                    <ArrowDownIcon aria-hidden="true" />
                  </Button>
                  <Button type="button" variant="ghost" size="icon" aria-label={t('new.item_remove', { n: index + 1 })} onClick={() => set('checklist', items.filter((_, i) => i !== index))}>
                    <Trash2Icon aria-hidden="true" />
                  </Button>
                </li>
              ))}
            </ol>
            {errors.checklist ? <p className="text-xs font-medium text-danger-fg">{t(`form.err.${errors.checklist}`, { max: CHECKLIST_MAX_ITEMS })}</p> : null}
            <div>
              <Button type="button" variant="outline" size="sm" disabled={items.length >= CHECKLIST_MAX_ITEMS} onClick={() => set('checklist', [...items, ''])}>
                <PlusIcon aria-hidden="true" />
                {t('new.add_item')}
              </Button>
            </div>
            {items.length > 0 && !(values.record && values.closeOnRecord) ? (
              <label className="flex min-h-(--control-height) items-center gap-2 text-sm">
                <input
                  type="checkbox"
                  name="checklist-closes"
                  className="size-4 accent-primary"
                  checked={values.checklistCloses}
                  onChange={(e) => set('checklistCloses', e.target.checked)}
                />
                {t('new.checklist_closes')}
              </label>
            ) : null}
          </fieldset>

          <fieldset className="flex flex-col gap-3">
            <legend className="mb-1 text-sm font-medium">{t('repeat.title')}</legend>
            <Field label={t('repeat.frequency')} error={err('repeat')}>
              {(control) => (
                <Select
                  {...control}
                  name="repeat"
                  value={repeat.frequency}
                  onChange={(e) => {
                    const frequency = e.target.value as NewTaskValues['repeat']['frequency'];
                    if (frequency === 'NONE') {
                      set('repeat', EMPTY_REPEAT);
                      return;
                    }
                    const weekday = isoWeekday(values.dueOn || today);
                    setRepeat({
                      frequency,
                      weekdays: repeat.weekdays.length || !weekday ? repeat.weekdays : [weekday],
                      monthDay: repeat.monthDay || dayOfMonth(values.dueOn || today),
                      intervalDays: repeat.intervalDays || '2',
                    });
                  }}
                >
                  <option value="NONE">{t('repeat.NONE')}</option>
                  {REPEAT_FREQUENCIES.map((f) => (
                    <option key={f} value={f}>
                      {t(`repeat.${f}`)}
                    </option>
                  ))}
                </Select>
              )}
            </Field>
            {repeat.frequency === 'EVERY_N_DAYS' ? (
              <Field label={t('repeat.interval')} error={err('intervalDays', { max: REPEAT_INTERVAL_MAX })}>
                {(control) => (
                  <Input {...control} name="interval" inputMode="numeric" value={repeat.intervalDays} onChange={(e) => setRepeat({ intervalDays: e.target.value })} />
                )}
              </Field>
            ) : null}
            {repeat.frequency === 'WEEKLY' ? (
              <fieldset aria-invalid={errors.weekdays ? true : undefined} className="flex flex-col gap-1">
                <legend className="text-sm font-medium">{t('repeat.weekdays')}</legend>
                <div className="flex flex-wrap gap-3">
                  {WEEKDAYS.map((day) => (
                    <label key={day} className="flex min-h-(--control-height) items-center gap-1.5 text-sm">
                      <input
                        type="checkbox"
                        className="size-4 accent-primary"
                        checked={repeat.weekdays.includes(day)}
                        onChange={(e) =>
                          setRepeat({ weekdays: e.target.checked ? [...repeat.weekdays, day] : repeat.weekdays.filter((d) => d !== day) })
                        }
                      />
                      {t(`weekday.${day}`)}
                    </label>
                  ))}
                </div>
                {errors.weekdays ? <p className="text-xs font-medium text-danger-fg">{t('form.err.weekdays')}</p> : null}
              </fieldset>
            ) : null}
            {repeat.frequency === 'MONTHLY' ? (
              <Field label={t('repeat.month_day')} hint={t('repeat.month_day_hint')} error={err('monthDay')}>
                {(control) => (
                  <Input {...control} name="month-day" inputMode="numeric" value={repeat.monthDay} onChange={(e) => setRepeat({ monthDay: e.target.value })} />
                )}
              </Field>
            ) : null}
            {repeat.frequency !== 'NONE' ? (
              <>
                <Field label={t('repeat.ends')}>
                  {(control) => (
                    <Select {...control} name="repeat-ends" value={repeat.ends} onChange={(e) => setRepeat({ ends: e.target.value as NewTaskValues['repeat']['ends'] })}>
                      {REPEAT_ENDS.map((end) => (
                        <option key={end} value={end}>
                          {t(`repeat.end_${end}`)}
                        </option>
                      ))}
                    </Select>
                  )}
                </Field>
                {repeat.ends === 'AFTER_COUNT' ? (
                  <Field label={t('repeat.count')} error={err('endsAfter', { max: REPEAT_COUNT_MAX })}>
                    {(control) => (
                      <Input {...control} name="ends-after" inputMode="numeric" value={repeat.endsAfter} onChange={(e) => setRepeat({ endsAfter: e.target.value })} />
                    )}
                  </Field>
                ) : null}
                {repeat.ends === 'ON_DATE' ? (
                  <Field label={t('repeat.ends_on')} hint={repeat.endsOn ? dates.civil(repeat.endsOn) : undefined} error={err('endsOn')}>
                    {(control) => (
                      <Input {...control} type="date" name="ends-on" value={repeat.endsOn} onChange={(e) => setRepeat({ endsOn: e.target.value })} />
                    )}
                  </Field>
                ) : null}
                <p className="text-xs text-muted-foreground">{t('repeat.lead_hint')}</p>
              </>
            ) : null}
          </fieldset>

          <DialogFooter>
            <Button type="button" variant="outline" onClick={onClose} disabled={saving}>
              {t('common.cancel')}
            </Button>
            <Button type="submit" variant="outline" disabled={saving} onClick={() => (keepOpen.current = true)}>
              {t('new.create_more')}
            </Button>
            <Button type="submit" disabled={saving} onClick={() => (keepOpen.current = false)}>
              {saving ? t('common.saving') : t('new.create')}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
