import { type ReactNode, useEffect, useId, useRef, useState } from 'react';
import { Field, Input, Select } from '@/components/ui/field';
import { useDateFormatters } from '@/lib/date';
import { useVisibleEmployees } from '@/modules/people/employeeDirectory';
import type { FormField } from '../approvalsTypes';
import { usePersonLabel, usePick } from '../approvalsUi';
import { useApprovalsTranslation } from '../useApprovalsTranslation';
import { FileAnswer, FileAnswerSample } from './FileAnswer';
import {
  type AnswerErrors,
  type AnswerValue,
  type DateRangeValue,
  type FilesValue,
  type FormValues,
  dateBounds,
  isVisible,
  rangeDays,
} from './formModel';

/**
 * The generated request form (spec 10 §6): the fields in order, required marked «*» + `aria-required`,
 * help under each field, conditional fields appear below their trigger with a polite notice. Used by the
 * employee's form, the designer's preview and the test tab (same look everywhere).
 */
export function RequestFormFields({
  fields,
  values,
  errors,
  today,
  onChange,
  idPrefix = 'answer',
  readOnly = false,
  sampleFiles = readOnly,
  requestId,
}: {
  fields: readonly FormField[];
  values: FormValues;
  errors: AnswerErrors;
  today: string;
  onChange: (key: string, value: AnswerValue) => void;
  idPrefix?: string;
  /** Preview only: inputs work but nothing is sent. */
  readOnly?: boolean;
  /** File fields only say what they are: nothing is uploaded from here. */
  sampleFiles?: boolean;
  /** A returned request being corrected: its files are listed too. */
  requestId?: string;
}) {
  const { t } = useApprovalsTranslation();
  const pick = usePick();
  const visible = fields.filter((field) => field.key && isVisible(field, fields, values));
  const visibleKeys = visible.map((field) => field.key).join(',');
  const previous = useRef(visibleKeys);
  const [announcement, setAnnouncement] = useState('');

  useEffect(() => {
    const before = new Set(previous.current.split(',').filter(Boolean));
    previous.current = visibleKeys;
    const added = visible.filter((field) => !before.has(field.key!));
    if (added.length > 0) setAnnouncement(t('rd.form.fieldShown', { fields: added.map((f) => pick(f.label_ar, f.label_en)).join('، ') }));
    // eslint-disable-next-line react-hooks/exhaustive-deps -- runs when the set of shown fields changes
  }, [visibleKeys]);

  return (
    <div className="flex flex-col gap-4">
      <div role="status" aria-live="polite" className="sr-only">
        {announcement}
      </div>
      {visible.map((field) => (
        <AnswerInput
          key={field.key}
          field={field}
          value={values[field.key!] ?? null}
          error={errors[field.key!] ? t(errors[field.key!]!) : undefined}
          today={today}
          name={`${idPrefix}-${field.key}`}
          onChange={(value) => onChange(field.key!, value)}
          readOnly={readOnly}
          sampleFiles={sampleFiles}
          requestId={requestId}
        />
      ))}
    </div>
  );
}

function AnswerInput({
  field,
  value,
  error,
  today,
  name,
  onChange,
  readOnly,
  sampleFiles,
  requestId,
}: {
  field: FormField;
  value: AnswerValue;
  error?: string;
  today: string;
  name: string;
  onChange: (value: AnswerValue) => void;
  readOnly: boolean;
  sampleFiles: boolean;
  requestId?: string;
}) {
  const { t } = useApprovalsTranslation();
  const pick = usePick();
  const dates = useDateFormatters();
  const label = pick(field.label_ar, field.label_en);
  const help = pick(field.help_ar ?? '', field.help_en ?? '') || undefined;
  const required = !!field.required;
  const textValue = typeof value === 'string' ? value : '';
  const options = field.options ?? [];

  switch (field.field_type) {
    case 'LONG_TEXT':
      return (
        <Field label={label} hint={help} error={error} required={required}>
          {(control) => (
            <textarea
              {...control}
              name={name}
              rows={4}
              maxLength={field.max_length ?? 1000}
              readOnly={readOnly}
              className="min-h-24 w-full rounded-input border border-input bg-card px-3 py-2 text-sm text-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background aria-invalid:border-danger-border"
              value={textValue}
              onChange={(event) => onChange(event.target.value)}
            />
          )}
        </Field>
      );
    case 'NUMBER':
    case 'AMOUNT': {
      const unit = field.field_type === 'AMOUNT' ? t('rd.answer.sar') : null;
      return (
        <Field label={unit ? `${label} (${unit})` : label} hint={help} error={error} required={required}>
          {(control) => (
            <Input
              {...control}
              name={name}
              inputMode="decimal"
              dir="ltr"
              autoComplete="off"
              readOnly={readOnly}
              value={textValue}
              onChange={(event) => onChange(event.target.value)}
            />
          )}
        </Field>
      );
    }
    case 'DATE': {
      const bounds = dateBounds(field, today);
      const shown = /^\d{4}-\d{2}-\d{2}$/.test(textValue) ? dates.civil(textValue) : null;
      return (
        <Field label={label} hint={[help, shown].filter(Boolean).join(' — ') || undefined} error={error} required={required}>
          {(control) => (
            <Input
              {...control}
              type="date"
              name={name}
              min={bounds.min}
              max={bounds.max}
              readOnly={readOnly}
              value={textValue}
              onChange={(event) => onChange(event.target.value)}
            />
          )}
        </Field>
      );
    }
    case 'DATE_RANGE':
      return (
        <DateRangeInput
          label={label}
          help={help}
          error={error}
          required={required}
          name={name}
          readOnly={readOnly}
          value={value && typeof value === 'object' && !Array.isArray(value) ? (value as DateRangeValue) : { from: '', to: '' }}
          onChange={onChange}
        />
      );
    case 'SINGLE_CHOICE':
      if (field.display === 'RADIO') {
        return (
          <ChoiceGroup label={label} help={help} error={error} required={required}>
            {options.map((option) => (
              <label key={option.code ?? option.label_en} className="flex min-h-(--control-height) items-center gap-2 text-sm">
                <input
                  type="radio"
                  name={name}
                  className="size-4 accent-primary"
                  checked={value === option.code}
                  onChange={() => onChange(option.code ?? '')}
                />
                {pick(option.label_ar, option.label_en)}
              </label>
            ))}
          </ChoiceGroup>
        );
      }
      return (
        <Field label={label} hint={help} error={error} required={required}>
          {(control) => (
            <Select {...control} name={name} value={textValue} onChange={(event) => onChange(event.target.value)}>
              <option value="">{t('rd.answer.choose')}</option>
              {options.map((option) => (
                <option key={option.code ?? option.label_en} value={option.code ?? ''}>
                  {pick(option.label_ar, option.label_en)}
                </option>
              ))}
            </Select>
          )}
        </Field>
      );
    case 'MULTI_CHOICE': {
      const picked = Array.isArray(value) ? value : [];
      return (
        <ChoiceGroup label={label} help={help} error={error} required={required}>
          {options.map((option) => {
            const code = option.code ?? '';
            return (
              <label key={code || option.label_en} className="flex min-h-(--control-height) items-center gap-2 text-sm">
                <input
                  type="checkbox"
                  name={name}
                  className="size-4 accent-primary"
                  checked={picked.includes(code)}
                  onChange={(event) => onChange(event.target.checked ? [...picked, code] : picked.filter((c) => c !== code))}
                />
                {pick(option.label_ar, option.label_en)}
              </label>
            );
          })}
        </ChoiceGroup>
      );
    }
    case 'YES_NO':
      return (
        <ChoiceGroup label={label} help={help} error={error} required={required}>
          {[true, false].map((answer) => (
            <label key={String(answer)} className="flex min-h-(--control-height) items-center gap-2 text-sm">
              <input type="radio" name={name} className="size-4 accent-primary" checked={value === answer} onChange={() => onChange(answer)} />
              {answer ? t('rd.answer.yes') : t('rd.answer.no')}
            </label>
          ))}
        </ChoiceGroup>
      );
    case 'ATTACHMENT':
      if (sampleFiles) return <FileAnswerSample field={field} />;
      return <FileAnswer field={field} value={value as FilesValue} error={error} requestId={requestId} onChange={onChange} />;
    case 'EMPLOYEE':
      return <EmployeeInput label={label} help={help} error={error} required={required} name={name} value={textValue} onChange={onChange} />;
    default:
      return (
        <Field label={label} hint={help} error={error} required={required}>
          {(control) => (
            <Input
              {...control}
              name={name}
              maxLength={field.max_length ?? 100}
              autoComplete="off"
              readOnly={readOnly}
              value={textValue}
              onChange={(event) => onChange(event.target.value)}
            />
          )}
        </Field>
      );
  }
}

/** Radio / checkbox group: a fieldset whose legend is the label; help and error linked to it. */
function ChoiceGroup({
  label,
  help,
  error,
  required,
  children,
}: {
  label: string;
  help?: string;
  error?: string;
  required: boolean;
  children: ReactNode;
}) {
  const id = useId();
  const describedBy = [help ? `${id}-hint` : null, error ? `${id}-error` : null].filter(Boolean).join(' ') || undefined;
  return (
    <fieldset
      className="flex flex-col gap-1"
      aria-describedby={describedBy}
      aria-required={required || undefined}
      aria-invalid={error ? true : undefined}
    >
      <legend className="mb-1 text-sm font-medium">
        {label}
        {required ? (
          <span aria-hidden="true" className="text-danger-fg">
            {' '}*
          </span>
        ) : null}
      </legend>
      {children}
      {help ? (
        <p id={`${id}-hint`} className="text-xs text-muted-foreground">
          {help}
        </p>
      ) : null}
      {error ? (
        <p id={`${id}-error`} className="text-xs font-medium text-danger-fg">
          {error}
        </p>
      ) : null}
    </fieldset>
  );
}

function DateRangeInput({
  label,
  help,
  error,
  required,
  name,
  readOnly,
  value,
  onChange,
}: {
  label: string;
  help?: string;
  error?: string;
  required: boolean;
  name: string;
  readOnly: boolean;
  value: DateRangeValue;
  onChange: (value: AnswerValue) => void;
}) {
  const { t } = useApprovalsTranslation();
  const dates = useDateFormatters();
  const days = rangeDays(value);
  const id = useId();
  return (
    <fieldset className="flex flex-col gap-2" aria-invalid={error ? true : undefined} aria-describedby={error ? `${id}-error` : undefined}>
      <legend className="mb-1 text-sm font-medium">
        {label}
        {required ? (
          <span aria-hidden="true" className="text-danger-fg">
            {' '}*
          </span>
        ) : null}
      </legend>
      <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
        <Field label={t('rd.answer.from')} hint={value.from ? dates.civil(value.from) : undefined} required={required}>
          {(control) => (
            <Input {...control} type="date" name={`${name}-from`} readOnly={readOnly} value={value.from} onChange={(e) => onChange({ ...value, from: e.target.value })} />
          )}
        </Field>
        <Field label={t('rd.answer.to')} hint={value.to ? dates.civil(value.to) : undefined} required={required}>
          {(control) => (
            <Input {...control} type="date" name={`${name}-to`} min={value.from || undefined} readOnly={readOnly} value={value.to} onChange={(e) => onChange({ ...value, to: e.target.value })} />
          )}
        </Field>
      </div>
      {days > 0 ? <p className="text-xs text-muted-foreground">{t('rd.answer.days', { n: days })}</p> : null}
      {help ? <p className="text-xs text-muted-foreground">{help}</p> : null}
      {error ? (
        <p id={`${id}-error`} className="text-xs font-medium text-danger-fg">
          {error}
        </p>
      ) : null}
    </fieldset>
  );
}

/** An EMPLOYEE field: the employees the user may see (company list, or his team). */
function EmployeeInput({
  label,
  help,
  error,
  required,
  name,
  value,
  onChange,
}: {
  label: string;
  help?: string;
  error?: string;
  required: boolean;
  name: string;
  value: string;
  onChange: (value: AnswerValue) => void;
}) {
  const { t } = useApprovalsTranslation();
  const person = usePersonLabel();
  const directory = useVisibleEmployees({ activeOnly: true });
  const items = directory.state.status === 'ready' ? directory.state.data.items : [];
  return (
    <Field label={label} hint={help} error={error} required={required}>
      {(control) => (
        <Select
          {...control}
          name={name}
          value={value}
          disabled={directory.state.status === 'loading'}
          onChange={(event) => onChange(event.target.value)}
        >
          <option value="">{directory.state.status === 'failed' ? t('rd.answer.employeesFailed') : t('rd.answer.chooseEmployee')}</option>
          {items.map((employee) => (
            <option key={employee.id} value={employee.id}>
              {person(employee)}
            </option>
          ))}
        </Select>
      )}
    </Field>
  );
}
