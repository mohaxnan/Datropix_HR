import type { Schemas } from '@datropix/api-client';
import { LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import type { LoadState } from '@/lib/apiResult';
import { FormSection } from '../EmployeeSections';
import { useBilingual } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { ValueInput } from './EmployeeFieldsTab';
import type { NewEmployeeFields, ValueDraft } from './fieldsModel';

/**
 * The company's own fields in the add-employee form (T-0238 D3): the ones this person may fill, required ones
 * marked and checked before saving. The values are saved right after the employee is created.
 */
export function NewEmployeeFieldsSection({
  state,
  reload,
  fields,
  drafts,
  errors,
  onChange,
}: {
  state: LoadState<Schemas['CustomFieldList']>;
  reload: () => void;
  fields: NewEmployeeFields;
  drafts: Readonly<Record<string, ValueDraft>>;
  /** Field id → i18n key. */
  errors: Readonly<Record<string, string>>;
  onChange: (fieldId: string, draft: ValueDraft) => void;
}) {
  const { t } = usePeopleTranslation();
  const { pick } = useBilingual();
  // Without the right to read the fields there is nothing to ask: the form goes on as before.
  if (state.status === 'failed' && state.failure.kind === 'denied') return null;
  if (state.status === 'ready' && fields.asked.length === 0 && fields.leftToOthers.length === 0) return null;

  return (
    <FormSection title={t('fields.file.title')}>
      {state.status === 'loading' ? <LoadingState lines={2} label={t('fields.create.loading')} className="sm:col-span-2" /> : null}
      {state.status === 'failed' ? (
        <InlineMessage tone="warning" role="alert" className="sm:col-span-2">
          {t('fields.create.loadFailed')}{' '}
          <Button type="button" variant="link" size="sm" className="h-auto p-0" onClick={reload}>
            {t('fields.create.retry')}
          </Button>
        </InlineMessage>
      ) : null}
      {state.status === 'ready' ? (
        <>
          {fields.asked.length > 0 ? <p className="text-sm text-muted-foreground sm:col-span-2">{t('fields.create.about')}</p> : null}
          {fields.asked.map((field) => (
            <ValueInput
              key={field.field_id}
              field={field}
              draft={drafts[field.field_id] ?? (field.field_type === 'MULTI_CHOICE' || field.field_type === 'SINGLE_CHOICE' ? [] : '')}
              error={errors[field.field_id] ? t(errors[field.field_id]!) : undefined}
              onChange={(draft) => onChange(field.field_id, draft)}
            />
          ))}
          {fields.leftToOthers.length > 0 ? (
            <p className="text-sm text-muted-foreground sm:col-span-2">
              {t('fields.create.leftToOthers', {
                list: fields.leftToOthers.map((field) => pick(field.label_ar, field.label_en)).join(t('fields.create.join')),
              })}
            </p>
          ) : null}
        </>
      ) : null}
    </FormSection>
  );
}
