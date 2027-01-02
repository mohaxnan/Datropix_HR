import { useState } from 'react';
import { Field, Input, Select } from '@/components/ui/field';
import { CONDITION_OPS, type ConditionOp } from '../approvalsForms';
import type { FormField } from '../approvalsTypes';
import { usePick } from '../approvalsUi';
import { useApprovalsTranslation } from '../useApprovalsTranslation';
import { formatUnits, numberProblem, parseDecimal } from './formModel';

/** The operators that make sense for a form field (spec 10 §3.4); every operator for a typed field name. */
export function allowedOps(field: FormField | null): readonly ConditionOp[] {
  if (!field) return CONDITION_OPS;
  switch (field.field_type) {
    case 'SINGLE_CHOICE':
      return ['eq', 'ne', 'in', 'not_in'];
    case 'YES_NO':
      return ['eq'];
    default:
      return ['gt', 'gte', 'lt', 'lte', 'eq'];
  }
}

/**
 * The value of a condition on a form field, in the field's own terms: options by name, yes / no, an amount
 * in riyals (stored in halalas), a number with its decimals, a day count for dates.
 */
export function ConditionValueInput({
  n,
  field,
  op,
  value,
  error,
  dateHint,
  onChange,
}: {
  n: number;
  field: FormField;
  op: ConditionOp;
  value: string;
  error?: string;
  /** What the number of days of a date is counted from, when it is not the day the request was sent. */
  dateHint?: string;
  onChange: (value: string) => void;
}) {
  const { t } = useApprovalsTranslation();
  const pick = usePick();
  const name = `condition-value-${n}`;
  const options = field.options ?? [];

  if (field.field_type === 'SINGLE_CHOICE' && (op === 'in' || op === 'not_in')) {
    const picked = value.split(/[,،]\s*/).filter(Boolean);
    return (
      <fieldset className="flex flex-col gap-1" aria-invalid={error ? true : undefined}>
        <legend className="mb-1 text-sm font-medium">{t('chains.conditionValue')}</legend>
        {options.map((option) => (
          <label key={option.code!} className="flex min-h-(--control-height) items-center gap-2 text-sm">
            <input
              type="checkbox"
              className="size-4 accent-primary"
              checked={picked.includes(option.code!)}
              onChange={(e) => onChange((e.target.checked ? [...picked, option.code!] : picked.filter((c) => c !== option.code)).join(', '))}
            />
            {pick(option.label_ar, option.label_en)}
          </label>
        ))}
        {error ? <p className="text-xs font-medium text-danger-fg">{error}</p> : null}
      </fieldset>
    );
  }
  if (field.field_type === 'SINGLE_CHOICE' || field.field_type === 'YES_NO') {
    const choices =
      field.field_type === 'YES_NO'
        ? [
            { value: 'true', label: t('rd.answer.yes') },
            { value: 'false', label: t('rd.answer.no') },
          ]
        : options.map((option) => ({ value: option.code ?? '', label: pick(option.label_ar, option.label_en) }));
    return (
      <Field label={t('chains.conditionValue')} error={error}>
        {(control) => (
          <Select {...control} name={name} value={value} onChange={(e) => onChange(e.target.value)}>
            <option value="">{t('rd.answer.choose')}</option>
            {choices.map((choice) => (
              <option key={choice.value} value={choice.value}>
                {choice.label}
              </option>
            ))}
          </Select>
        )}
      </Field>
    );
  }
  if (field.field_type === 'AMOUNT' || field.field_type === 'NUMBER') {
    return <UnitsInput key={field.key} name={name} field={field} value={value} error={error} onChange={onChange} />;
  }
  // DATE (days from the submit day) and DATE_RANGE (days in the period): whole numbers.
  return (
    <Field
      label={t('chains.conditionValue')}
      hint={field.field_type === 'DATE' ? (dateHint ?? t('rd.paths.date_hint')) : t('rd.paths.range_hint')}
      error={error}
    >
      {(control) => <Input {...control} name={name} inputMode="numeric" dir="ltr" autoComplete="off" value={value} onChange={(e) => onChange(e.target.value)} />}
    </Field>
  );
}

/** An amount in riyals / a number with decimals, sent as whole units (halalas / 10^-decimals). */
function UnitsInput({
  name,
  field,
  value,
  error,
  onChange,
}: {
  name: string;
  field: FormField;
  value: string;
  error?: string;
  onChange: (value: string) => void;
}) {
  const { t } = useApprovalsTranslation();
  const decimals = field.field_type === 'AMOUNT' ? 2 : (field.decimals ?? 0);
  const [text, setText] = useState(() => (/^-?\d+$/.test(value) ? formatUnits(Number(value), decimals) : value));
  // The form knows only that nothing was understood; what stands in the field says how to write it.
  const unread = text.trim() !== '' && parseDecimal(text, decimals) === null;
  return (
    <Field
      label={field.field_type === 'AMOUNT' ? `${t('chains.conditionValue')} (${t('rd.answer.sar')})` : t('chains.conditionValue')}
      error={error && unread ? t(numberProblem(field.field_type, decimals)) : error}
    >
      {(control) => (
        <Input
          {...control}
          name={name}
          inputMode="decimal"
          dir="ltr"
          autoComplete="off"
          value={text}
          onChange={(e) => {
            setText(e.target.value);
            const units = parseDecimal(e.target.value, decimals);
            // Not a number yet → empty, so the row says "required" instead of sending text.
            onChange(units === null ? '' : String(units));
          }}
        />
      )}
    </Field>
  );
}
