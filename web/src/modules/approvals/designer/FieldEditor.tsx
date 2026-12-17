import { ArrowDownIcon, ArrowUpIcon, PlusIcon, Trash2Icon } from 'lucide-react';
import { type FormEvent, useRef, useState } from 'react';
import { Button } from '@/components/ui/button';
import { Dialog, DialogDescription, DialogFooter, DialogTitle, DrawerContent } from '@/components/ui/dialog';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { moveItem } from '../approvalsForms';
import { EMPLOYEE_SCOPES, type FieldType, type FormField } from '../approvalsTypes';
import { CheckboxField, usePick } from '../approvalsUi';
import { useApprovalsTranslation } from '../useApprovalsTranslation';
import {
  CONDITION_TYPES,
  type FieldDraft,
  type FieldDraftErrors,
  HELP_MAX,
  LABEL_MAX,
  OPTIONS_MAX,
  fieldDraft,
  newFieldDraft,
  triggerCandidates,
  validateFieldDraft,
} from './formModel';

/**
 * The field editor drawer (spec 10 §3.2): labels in both languages, help, required, the settings of the
 * type, and «يظهر فقط إذا» on an earlier choice / yes-no field. Full screen on a phone (the drawer is
 * full width below its max width).
 */
export function FieldEditor({
  field,
  fieldType,
  earlier,
  filesElsewhere = 0,
  usedIn,
  builtIn = false,
  onClose,
  onSave,
}: {
  field: FormField | null;
  fieldType: FieldType;
  earlier: readonly FormField[];
  /** How many files the other file fields of the form may take (T-0208). */
  filesElsewhere?: number;
  /** Paths whose condition uses this field: its type can't change and its options keep their codes. */
  usedIn: readonly string[];
  /** A built-in request type: no task reads its answers. */
  builtIn?: boolean;
  onClose: () => void;
  onSave: (field: FormField) => void;
}) {
  const { t } = useApprovalsTranslation();
  const pick = usePick();
  const formRef = useRef<HTMLFormElement>(null);
  const [draft, setDraft] = useState<FieldDraft>(() => (field ? fieldDraft(field) : newFieldDraft(fieldType)));
  const [errors, setErrors] = useState<FieldDraftErrors>({});
  const type = draft.field_type;
  const triggers = triggerCandidates(earlier as FormField[], earlier.length);
  const trigger = triggers.find((candidate) => candidate.key === draft.show_if_key);

  const set = <K extends keyof FieldDraft>(key: K, value: FieldDraft[K]) => {
    setDraft((prev) => ({ ...prev, [key]: value }));
    if (errors[key as keyof FieldDraftErrors]) setErrors((prev) => ({ ...prev, [key]: undefined }));
  };
  const err = (key: keyof Omit<FieldDraftErrors, 'optionRows'>) => (errors[key] ? t(errors[key]!) : undefined);

  function submit(event: FormEvent) {
    event.preventDefault();
    const result = validateFieldDraft(draft, earlier, filesElsewhere);
    setErrors(result.errors);
    if (!result.field) {
      requestAnimationFrame(() => formRef.current?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus());
      return;
    }
    onSave(result.field);
  }

  const setOption = (index: number, patch: Partial<FieldDraft['options'][number]>) =>
    set(
      'options',
      draft.options.map((option, i) => (i === index ? { ...option, ...patch } : option)),
    );
  const hasErrors = Object.values(errors).some(Boolean);

  return (
    <Dialog open onOpenChange={(open) => (!open ? onClose() : undefined)}>
      <DrawerContent closeLabel={t('common.close')} className="overflow-y-auto p-6">
        <DialogTitle>{field ? t('rd.field.edit_title', { name: pick(field.label_ar, field.label_en) }) : t('rd.field.new_title')}</DialogTitle>
        <DialogDescription>
          {t('rd.field.type_line', { type: t(`rd.field.type.${type}`) })}
          {CONDITION_TYPES.has(type) ? ` · ${t('rd.field.in_conditions')}` : ''}
        </DialogDescription>
        <form ref={formRef} noValidate onSubmit={submit} className="mt-4 flex flex-col gap-4">
          {hasErrors ? (
            <InlineMessage tone="danger" role="alert">
              {t('form.summary')}
            </InlineMessage>
          ) : null}
          {usedIn.length > 0 ? <InlineMessage tone="info">{t('rd.field.used_note', { paths: usedIn.join('، ') })}</InlineMessage> : null}
          <Field label={t('rd.field.label_ar')} required error={err('label_ar')}>
            {(control) => <Input {...control} name="label_ar" lang="ar" dir="rtl" maxLength={LABEL_MAX} value={draft.label_ar} onChange={(e) => set('label_ar', e.target.value)} />}
          </Field>
          <Field label={t('rd.field.label_en')} required error={err('label_en')}>
            {(control) => <Input {...control} name="label_en" lang="en" dir="ltr" maxLength={LABEL_MAX} value={draft.label_en} onChange={(e) => set('label_en', e.target.value)} />}
          </Field>
          <Field label={`${t('rd.field.help')} — ${t('rd.lang.ar')}`} hint={t('rd.field.help_hint')} error={err('help_ar')}>
            {(control) => <Input {...control} name="help_ar" lang="ar" dir="rtl" maxLength={HELP_MAX} value={draft.help_ar} onChange={(e) => set('help_ar', e.target.value)} />}
          </Field>
          <Field label={`${t('rd.field.help')} — ${t('rd.lang.en')}`} error={err('help_en')}>
            {(control) => <Input {...control} name="help_en" lang="en" dir="ltr" maxLength={HELP_MAX} value={draft.help_en} onChange={(e) => set('help_en', e.target.value)} />}
          </Field>
          <CheckboxField name="required" label={t('rd.field.required')} checked={draft.required} onChange={(checked) => set('required', checked)} />

          {type === 'SHORT_TEXT' || type === 'LONG_TEXT' ? (
            <Field label={t('rd.field.max_length')} hint={t(type === 'SHORT_TEXT' ? 'rd.field.max_length_short' : 'rd.field.max_length_long')} error={err('max_length')}>
              {(control) => <Input {...control} name="max_length" inputMode="numeric" dir="ltr" value={draft.max_length} onChange={(e) => set('max_length', e.target.value)} />}
            </Field>
          ) : null}
          {(type === 'SHORT_TEXT' || type === 'LONG_TEXT') && !builtIn ? (
            <div>
              <CheckboxField name="show_in_tasks" label={t('rd.field.show_in_tasks')} checked={draft.show_in_tasks} onChange={(checked) => set('show_in_tasks', checked)} />
              <p className="ps-6 text-xs text-muted-foreground">{t('rd.field.show_in_tasks_hint')}</p>
            </div>
          ) : null}

          {type === 'NUMBER' || type === 'AMOUNT' ? (
            <div className="grid grid-cols-1 gap-4 sm:grid-cols-3">
              <Field label={type === 'AMOUNT' ? t('rd.field.min_amount') : t('rd.field.min')} error={err('min')}>
                {(control) => <Input {...control} name="min" inputMode="decimal" dir="ltr" value={draft.min} onChange={(e) => set('min', e.target.value)} />}
              </Field>
              <Field label={type === 'AMOUNT' ? t('rd.field.max_amount') : t('rd.field.max_value')} error={err('max')}>
                {(control) => <Input {...control} name="max" inputMode="decimal" dir="ltr" value={draft.max} onChange={(e) => set('max', e.target.value)} />}
              </Field>
              {type === 'NUMBER' ? (
                <Field label={t('rd.field.decimals')} error={err('decimals')}>
                  {(control) => (
                    <Select {...control} name="decimals" value={draft.decimals} onChange={(e) => set('decimals', e.target.value)}>
                      {['0', '1', '2'].map((value) => (
                        <option key={value} value={value}>
                          {value}
                        </option>
                      ))}
                    </Select>
                  )}
                </Field>
              ) : null}
            </div>
          ) : null}

          {type === 'DATE' ? (
            <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
              <Field label={t('rd.field.min_days')} hint={t('rd.field.min_days_hint')} error={err('min_days_from_today')}>
                {(control) => (
                  <Input {...control} name="min_days_from_today" inputMode="numeric" dir="ltr" value={draft.min_days_from_today} onChange={(e) => set('min_days_from_today', e.target.value)} />
                )}
              </Field>
              <Field label={t('rd.field.max_days_from_today')} error={err('max_days_from_today')}>
                {(control) => (
                  <Input {...control} name="max_days_from_today" inputMode="numeric" dir="ltr" value={draft.max_days_from_today} onChange={(e) => set('max_days_from_today', e.target.value)} />
                )}
              </Field>
            </div>
          ) : null}

          {type === 'DATE_RANGE' ? (
            <Field label={t('rd.field.max_period')} hint={t('rd.field.max_period_hint')} error={err('max_days')}>
              {(control) => <Input {...control} name="max_days" inputMode="numeric" dir="ltr" value={draft.max_days} onChange={(e) => set('max_days', e.target.value)} />}
            </Field>
          ) : null}

          {type === 'SINGLE_CHOICE' || type === 'MULTI_CHOICE' ? (
            <fieldset className="flex flex-col gap-3 rounded-card border border-border p-4">
              <legend className="px-1 text-sm font-semibold">{t('rd.field.options')}</legend>
              {errors.options ? (
                <p className="text-xs font-medium text-danger-fg" role="alert">
                  {t(errors.options)}
                </p>
              ) : null}
              <ol className="flex flex-col gap-3">
                {draft.options.map((option, index) => {
                  const rowErrors = errors.optionRows?.[index];
                  const n = index + 1;
                  return (
                    <li key={index} className="flex flex-col gap-2 rounded-input border border-border p-3">
                      <div className="flex items-center justify-between gap-1">
                        <span className="text-xs font-medium text-muted-foreground">{t('rd.field.option_n', { n })}</span>
                        <span className="flex gap-1">
                          <Button type="button" size="icon" variant="ghost" aria-label={t('rd.field.option_up', { n })} disabled={index === 0} onClick={() => set('options', moveItem(draft.options, index, -1))}>
                            <ArrowUpIcon aria-hidden="true" />
                          </Button>
                          <Button
                            type="button"
                            size="icon"
                            variant="ghost"
                            aria-label={t('rd.field.option_down', { n })}
                            disabled={index === draft.options.length - 1}
                            onClick={() => set('options', moveItem(draft.options, index, 1))}
                          >
                            <ArrowDownIcon aria-hidden="true" />
                          </Button>
                          <Button
                            type="button"
                            size="icon"
                            variant="ghost"
                            aria-label={t('rd.field.option_remove', { n })}
                            disabled={!!option.code && usedIn.length > 0}
                            onClick={() => set('options', draft.options.filter((_, i) => i !== index))}
                          >
                            <Trash2Icon aria-hidden="true" />
                          </Button>
                        </span>
                      </div>
                      <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                        <Field label={t('rd.field.option_ar', { n })} required error={rowErrors?.label_ar ? t(rowErrors.label_ar) : undefined}>
                          {(control) => <Input {...control} name={`option-ar-${n}`} lang="ar" dir="rtl" maxLength={LABEL_MAX} value={option.label_ar} onChange={(e) => setOption(index, { label_ar: e.target.value })} />}
                        </Field>
                        <Field label={t('rd.field.option_en', { n })} required error={rowErrors?.label_en ? t(rowErrors.label_en) : undefined}>
                          {(control) => <Input {...control} name={`option-en-${n}`} lang="en" dir="ltr" maxLength={LABEL_MAX} value={option.label_en} onChange={(e) => setOption(index, { label_en: e.target.value })} />}
                        </Field>
                      </div>
                    </li>
                  );
                })}
              </ol>
              {draft.options.length < OPTIONS_MAX ? (
                <Button type="button" size="sm" variant="outline" className="self-start" onClick={() => set('options', [...draft.options, { code: null, label_ar: '', label_en: '' }])}>
                  <PlusIcon aria-hidden="true" />
                  {t('rd.field.add_option')}
                </Button>
              ) : null}
              {type === 'SINGLE_CHOICE' ? (
                <Field label={t('rd.field.display')}>
                  {(control) => (
                    <Select {...control} name="display" value={draft.display} onChange={(e) => set('display', e.target.value as 'LIST' | 'RADIO')}>
                      <option value="LIST">{t('rd.field.display_list')}</option>
                      <option value="RADIO">{t('rd.field.display_radio')}</option>
                    </Select>
                  )}
                </Field>
              ) : (
                <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                  <Field label={t('rd.field.min_picks')} error={err('min_picks')}>
                    {(control) => <Input {...control} name="min_picks" inputMode="numeric" dir="ltr" value={draft.min_picks} onChange={(e) => set('min_picks', e.target.value)} />}
                  </Field>
                  <Field label={t('rd.field.max_picks')} error={err('max_picks')}>
                    {(control) => <Input {...control} name="max_picks" inputMode="numeric" dir="ltr" value={draft.max_picks} onChange={(e) => set('max_picks', e.target.value)} />}
                  </Field>
                </div>
              )}
            </fieldset>
          ) : null}

          {type === 'YES_NO' ? (
            <Field label={t('rd.field.default_yes')}>
              {(control) => (
                <Select {...control} name="default_yes" value={draft.default_yes} onChange={(e) => set('default_yes', e.target.value as FieldDraft['default_yes'])}>
                  <option value="">{t('rd.field.default_none')}</option>
                  <option value="yes">{t('rd.answer.yes')}</option>
                  <option value="no">{t('rd.answer.no')}</option>
                </Select>
              )}
            </Field>
          ) : null}

          {type === 'ATTACHMENT' ? (
            <>
              <Field label={t('rd.field.max_files')} hint={t('rd.field.max_files_hint')} error={err('max_files')}>
                {(control) => <Input {...control} name="max_files" inputMode="numeric" dir="ltr" value={draft.max_files} onChange={(e) => set('max_files', e.target.value)} />}
              </Field>
              <InlineMessage tone="info">{t('rd.field.files_seen_by')}</InlineMessage>
            </>
          ) : null}

          {type === 'EMPLOYEE' ? (
            <Field label={t('rd.field.employee_scope')}>
              {(control) => (
                <Select {...control} name="employee_scope" value={draft.employee_scope} onChange={(e) => set('employee_scope', e.target.value as FieldDraft['employee_scope'])}>
                  {EMPLOYEE_SCOPES.map((scope) => (
                    <option key={scope} value={scope}>
                      {t(`rd.field.scope.${scope}`)}
                    </option>
                  ))}
                </Select>
              )}
            </Field>
          ) : null}

          <fieldset className="flex flex-col gap-2 rounded-card border border-border p-4">
            <legend className="px-1 text-sm font-semibold">{t('rd.field.show_if')}</legend>
            {triggers.length === 0 ? (
              <p className="text-xs text-muted-foreground">{t('rd.field.show_if_none')}</p>
            ) : (
              <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                <Field label={t('rd.field.show_if_field')} error={err('show_if')}>
                  {(control) => (
                    <Select
                      {...control}
                      name="show_if_field"
                      value={draft.show_if_key}
                      onChange={(e) => {
                        set('show_if_key', e.target.value);
                        set('show_if_value', '');
                      }}
                    >
                      <option value="">{t('rd.field.show_always')}</option>
                      {triggers.map((candidate) => (
                        <option key={candidate.key!} value={candidate.key!}>
                          {pick(candidate.label_ar, candidate.label_en)}
                        </option>
                      ))}
                    </Select>
                  )}
                </Field>
                {trigger ? (
                  <Field label={t('rd.field.show_if_value')}>
                    {(control) => (
                      <Select {...control} name="show_if_value" value={draft.show_if_value} onChange={(e) => set('show_if_value', e.target.value)}>
                        <option value="">{t('rd.answer.choose')}</option>
                        {trigger.field_type === 'YES_NO' ? (
                          <>
                            <option value="yes">{t('rd.answer.yes')}</option>
                            <option value="no">{t('rd.answer.no')}</option>
                          </>
                        ) : (
                          (trigger.options ?? []).map((option) => (
                            <option key={option.code ?? option.label_en} value={option.code ?? ''}>
                              {pick(option.label_ar, option.label_en)}
                            </option>
                          ))
                        )}
                      </Select>
                    )}
                  </Field>
                ) : null}
              </div>
            )}
          </fieldset>

          <DialogFooter>
            <Button type="button" variant="outline" onClick={onClose}>
              {t('common.cancel')}
            </Button>
            <Button type="submit">{field ? t('rd.field.apply') : t('rd.field.add_this')}</Button>
          </DialogFooter>
        </form>
      </DrawerContent>
    </Dialog>
  );
}
