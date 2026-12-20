import { Trash2Icon } from 'lucide-react';
import { useState } from 'react';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { CheckboxField } from '@/modules/approvals/approvalsUi';
import { useBilingual } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import {
  CONDITIONS_MAX,
  type ConditionDraft,
  type CustomField,
  type CustomFieldCondition,
  conditionDraft,
  conditionsFromText,
  conditionsText,
  newCondition,
  readCondition,
  testsOf,
} from './fieldsModel';

/**
 * Conditions of the employee list on the company's own fields (T-0238). They are written here and sent
 * together with "Apply": a half-written condition never reaches the server.
 */
export function FieldConditions({
  fields,
  applied,
  onApply,
}: {
  /** The fields this reader may filter by. */
  fields: readonly CustomField[];
  /** The `custom_filters` text in use. */
  applied: string;
  onApply: (text: string) => void;
}) {
  const { t } = usePeopleTranslation();
  const { pick } = useBilingual();
  const [drafts, setDrafts] = useState<ConditionDraft[]>(() => conditionsFromText(applied).map(conditionDraft));
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [said, setSaid] = useState('');
  const fieldOf = (id: string) => fields.find((field) => field.id === id);
  const nameOf = (id: string) => {
    const field = fieldOf(id);
    return field ? pick(field.label_ar, field.label_en) : t('fields.list.unknownField');
  };

  function change(key: string, part: Partial<ConditionDraft>) {
    setDrafts((previous) => previous.map((draft) => (draft.key === key ? { ...draft, ...part } : draft)));
    setErrors((previous) => ({ ...previous, [key]: '' }));
    setSaid('');
  }

  function apply() {
    const found: Record<string, string> = {};
    const conditions: CustomFieldCondition[] = [];
    for (const draft of drafts) {
      const read = readCondition(draft, fieldOf(draft.field_id));
      if (read.ok) conditions.push(read.condition);
      else found[draft.key] = read.error;
    }
    setErrors(found);
    if (Object.keys(found).length > 0) {
      setSaid('');
      return;
    }
    onApply(conditionsText(conditions));
    setSaid(t('fields.list.applied'));
  }

  return (
    <fieldset className="flex flex-col gap-3 sm:col-span-2 lg:col-span-3">
      <legend className="mb-1.5 text-sm font-medium">{t('fields.list.conditions')}</legend>
      {drafts.length > 0 ? (
        <ol className="flex flex-col gap-3">
          {drafts.map((draft) => {
            const field = fieldOf(draft.field_id);
            const name = nameOf(draft.field_id);
            const error = errors[draft.key] ? t(errors[draft.key]!) : undefined;
            return (
              <li key={draft.key} className="flex flex-col gap-2 rounded-input border border-border p-3">
                <div className="flex flex-wrap items-end gap-3">
                  <span className="min-h-(--control-height) min-w-32 self-end py-2 text-sm font-medium">
                    <bdi>{name}</bdi>
                  </span>
                  {field ? (
                    <Field label={t('fields.list.testOf', { name })} className="min-w-40">
                      {(control) => (
                        <Select {...control} value={draft.test} onChange={({ target }) => change(draft.key, { test: target.value as ConditionDraft['test'] })}>
                          {testsOf(field.field_type).map((test) => (
                            <option key={test} value={test}>
                              {t(`fields.list.test.${test}`)}
                            </option>
                          ))}
                        </Select>
                      )}
                    </Field>
                  ) : null}
                  {field ? <ConditionValue field={field} draft={draft} name={name} onChange={(part) => change(draft.key, part)} /> : null}
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon"
                    aria-label={t('fields.list.removeCondition', { name })}
                    onClick={() => {
                      setDrafts((previous) => previous.filter((one) => one.key !== draft.key));
                      setSaid('');
                    }}
                  >
                    <Trash2Icon aria-hidden="true" />
                  </Button>
                </div>
                {error ? (
                  <p className="text-xs font-medium text-danger-fg" role="alert">
                    {error}
                  </p>
                ) : null}
              </li>
            );
          })}
        </ol>
      ) : null}
      <div className="flex flex-wrap items-end gap-3">
        {drafts.length < CONDITIONS_MAX ? (
          <Field label={t('fields.list.addCondition')} className="min-w-48">
            {(control) => (
              <Select
                {...control}
                value=""
                onChange={({ target }) => {
                  const field = fieldOf(target.value);
                  if (field) setDrafts((previous) => [...previous, newCondition(field)]);
                  setSaid('');
                }}
              >
                <option value="">{t('fields.list.chooseField')}</option>
                {fields.map((field) => (
                  <option key={field.id} value={field.id}>
                    {pick(field.label_ar, field.label_en)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
        ) : (
          <p className="text-xs text-muted-foreground">{t('fields.list.tooMany')}</p>
        )}
        {drafts.length > 0 || applied ? (
          <Button type="button" variant="outline" onClick={apply}>
            {t('fields.list.apply')}
          </Button>
        ) : null}
      </div>
      <p className="text-xs text-muted-foreground">{t('fields.list.conditionsHint')}</p>
      <div role="status" className="empty:hidden">
        {said ? <InlineMessage tone="success">{said}</InlineMessage> : null}
      </div>
    </fieldset>
  );
}

function ConditionValue({
  field,
  draft,
  name,
  onChange,
}: {
  field: CustomField;
  draft: ConditionDraft;
  name: string;
  onChange: (part: Partial<ConditionDraft>) => void;
}) {
  const { t } = usePeopleTranslation();
  const { pick } = useBilingual();
  switch (draft.test) {
    case 'CONTAINS':
      return (
        <Field label={t('fields.list.valueOf', { name })} className="min-w-48 flex-1">
          {(control) => <Input {...control} maxLength={100} autoComplete="off" value={draft.text} onChange={({ target }) => onChange({ text: target.value })} />}
        </Field>
      );
    case 'BETWEEN': {
      const date = field.field_type === 'DATE';
      const input = { type: date ? 'date' : 'text', inputMode: date ? undefined : ('decimal' as const), dir: 'ltr', autoComplete: 'off' };
      return (
        <>
          <Field label={t('fields.list.fromOf', { name })} className="min-w-36">
            {(control) => <Input {...control} {...input} value={draft.from} onChange={({ target }) => onChange({ from: target.value })} />}
          </Field>
          <Field label={t('fields.list.toOf', { name })} className="min-w-36">
            {(control) => <Input {...control} {...input} value={draft.to} onChange={({ target }) => onChange({ to: target.value })} />}
          </Field>
        </>
      );
    }
    case 'ANY_OF':
      return (
        <div role="group" aria-label={t('fields.list.valueOf', { name })} className="flex flex-wrap gap-x-5">
          {field.options.map((option) => (
            <CheckboxField
              key={option.id}
              name={`${draft.key}-${option.id}`}
              label={pick(option.label_ar, option.label_en)}
              checked={draft.option_ids.includes(option.id)}
              onChange={(on) =>
                onChange({ option_ids: on ? [...draft.option_ids, option.id] : draft.option_ids.filter((id) => id !== option.id) })
              }
            />
          ))}
        </div>
      );
    case 'IS':
      return (
        <Field label={t('fields.list.valueOf', { name })} className="min-w-32">
          {(control) => (
            <Select {...control} value={draft.yes} onChange={({ target }) => onChange({ yes: target.value as ConditionDraft['yes'] })}>
              <option value="">{t('form.choose')}</option>
              <option value="yes">{t('fields.file.yes')}</option>
              <option value="no">{t('fields.file.no')}</option>
            </Select>
          )}
        </Field>
      );
    default:
      return null;
  }
}
