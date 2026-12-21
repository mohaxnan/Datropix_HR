import { CircleAlertIcon, LockIcon, PencilIcon } from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { Link, useLocationSearch } from '@/app/router';
import { Button } from '@/components/ui/button';
import { Field, type FieldControlProps, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { CheckboxField } from '@/modules/approvals/approvalsUi';
import { FilePart, PartState } from '../file/fileUi';
import { FormDialog } from '../FormDialog';
import { PEOPLE_PATHS } from '../paths';
import { Badge, Ltr, NotSet, useBilingual } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { fieldsApi } from './fieldsApi';
import {
  type CustomFieldCategory,
  type EmployeeCustomField,
  type EmployeeCustomFields,
  FIELD_CATEGORIES,
  type ValueDraft,
  type ValueWords,
  draftOf,
  mayRead,
  mayWriteValues,
  valueRefusals,
  valueText,
  valuesPlan,
} from './fieldsModel';

/** The words a value is shown with, in the reader's language. */
export function useValueWords(): ValueWords {
  const { t } = usePeopleTranslation();
  const dates = useDateFormatters();
  const { pick, locale } = useBilingual();
  return {
    yes: t('fields.file.yes'),
    no: t('fields.file.no'),
    option: (option) => pick(option.label_ar, option.label_en),
    date: dates.civil,
    join: locale === 'ar' ? '، ' : ', ',
  };
}

/**
 * The company's own fields in one employee's file (T-0238). It loads when its tab opens: for a reader
 * of personal data, the opening is written to the audit log.
 */
export function EmployeeFieldsTab({ employeeId }: { employeeId: string }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const { state, reload, setData } = useApiLoad(() => fieldsApi.ofEmployee(client, employeeId), [client, employeeId]);
  const [editing, setEditing] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  // Sent here by the add-employee form when his values were not saved (T-0238 D3).
  const unsavedOnAdd = new URLSearchParams(useLocationSearch()).get('values') === 'unsaved';
  const [warning, setWarning] = useState<string | null>(() => (unsavedOnAdd ? t('fields.create.unsaved') : null));
  const readsPersonal = mayRead('PERSONAL', can);
  const items = state.status === 'ready' ? state.data.items : [];
  const writable = items.filter((field) => mayWriteValues(field.category, can));

  return (
    <FilePart
      title={t('fields.file.title')}
      description={t('fields.file.about')}
      notice={notice}
      action={
        writable.length > 0 ? (
          <Button
            variant="outline"
            size="sm"
            onClick={() => {
              setNotice(null);
              setWarning(null);
              setEditing(true);
            }}
          >
            <PencilIcon aria-hidden="true" />
            {t('fields.file.edit')}
          </Button>
        ) : null
      }
    >
      {warning ? (
        <InlineMessage tone="warning" role="alert">
          {warning}
        </InlineMessage>
      ) : null}
      <PartState state={state} reload={reload}>
        {(data) =>
          data.items.length === 0 ? (
            <div className="flex flex-wrap items-center justify-between gap-3 rounded-input border border-dashed border-border px-4 py-3 text-sm">
              <span>{t('fields.file.empty')}</span>
              {can(PERMISSION.employeeWrite) ? (
                <Link href={PEOPLE_PATHS.fields} className="rounded-input text-primary underline-offset-4 hover:underline focus-visible:ring-2 focus-visible:ring-ring outline-none">
                  {t('fields.file.define')}
                </Link>
              ) : null}
            </div>
          ) : (
            <FieldValues data={data} />
          )
        }
      </PartState>
      {readsPersonal ? (
        items.some((field) => field.category === 'PERSONAL') ? (
          <p className="text-xs text-muted-foreground">{t('fields.file.personalAudited')}</p>
        ) : null
      ) : (
        <p className="flex items-start gap-2 text-xs text-muted-foreground">
          <LockIcon className="mt-0.5 size-3.5 shrink-0" aria-hidden="true" />
          {t('fields.file.personalClosed')}
        </p>
      )}
      {editing && state.status === 'ready' ? (
        <ValuesDialog
          employeeId={employeeId}
          fields={writable}
          onClose={() => setEditing(false)}
          onSaved={(saved) => {
            setEditing(false);
            if (saved) setData(saved);
            setNotice(t(saved ? 'fields.file.saved' : 'fields.file.nothing'));
          }}
          onStale={() => {
            setEditing(false);
            setWarning(t('fields.file.stale'));
            reload();
          }}
        />
      ) : null}
    </FilePart>
  );
}

function FieldValues({ data }: { data: EmployeeCustomFields }) {
  const { t } = usePeopleTranslation();
  const { pick, locale } = useBilingual();
  const words = useValueWords();
  const missing = data.items.filter((field) => data.missing_required.includes(field.field_id));
  const groups = FIELD_CATEGORIES.map((category) => ({ category, fields: data.items.filter((field) => field.category === category) })).filter(
    ({ fields }) => fields.length > 0,
  );
  return (
    <div className="flex flex-col gap-4">
      {missing.length > 0 ? (
        <InlineMessage tone="warning">
          {t('fields.file.missing', { list: missing.map((field) => pick(field.label_ar, field.label_en)).join(locale === 'ar' ? '، ' : ', ') })}
        </InlineMessage>
      ) : null}
      {groups.map(({ category, fields }) => (
        <section key={category} aria-label={t(`fields.category.${category}`)} className="flex flex-col gap-2">
          {groups.length > 1 ? <h3 className="text-sm font-semibold text-muted-foreground">{t(`fields.category.${category}`)}</h3> : null}
          <dl className="grid grid-cols-1 gap-x-6 gap-y-3 sm:grid-cols-2">
            {fields.map((field) => {
              const text = valueText(field, field.value, words);
              const missed = data.missing_required.includes(field.field_id);
              return (
                <div key={field.field_id} className="flex min-w-0 flex-col gap-1">
                  <dt className="text-xs font-medium text-muted-foreground">{pick(field.label_ar, field.label_en)}</dt>
                  <dd className="flex flex-wrap items-center gap-2 text-sm">
                    {text === null ? <NotSet /> : field.field_type === 'NUMBER' ? <Ltr>{text}</Ltr> : <bdi className="break-words">{text}</bdi>}
                    {missed ? (
                      <Badge tone="warning" icon={CircleAlertIcon}>
                        {t('fields.file.missingBadge')}
                      </Badge>
                    ) : null}
                  </dd>
                </div>
              );
            })}
          </dl>
        </section>
      ))}
    </div>
  );
}

/** Every field this person may write, in one form; only what changed is sent, each with the version read. */
function ValuesDialog({
  employeeId,
  fields,
  onClose,
  onSaved,
  onStale,
}: {
  employeeId: string;
  fields: readonly EmployeeCustomField[];
  onClose: () => void;
  /** null = nothing changed, nothing was sent. */
  onSaved: (saved: EmployeeCustomFields | null) => void;
  onStale: () => void;
}) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const [drafts, setDrafts] = useState<Record<string, ValueDraft>>(() => Object.fromEntries(fields.map((field) => [field.field_id, draftOf(field)])));
  const [errors, setErrors] = useState<Record<string, string>>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  function set(id: string, draft: ValueDraft) {
    setDrafts((previous) => ({ ...previous, [id]: draft }));
    setErrors((previous) => ({ ...previous, [id]: '' }));
  }

  async function submit(): Promise<boolean> {
    setFailure(null);
    const plan = valuesPlan(fields, drafts);
    setErrors(plan.errors);
    if (Object.keys(plan.errors).length > 0) return true;
    if (plan.values.length === 0) {
      onSaved(null);
      return false;
    }
    setSaving(true);
    const outcome = await callApi(() => fieldsApi.saveValues(client, employeeId, { values: plan.values }));
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data);
      return false;
    }
    const refused = valueRefusals(outcome.failure.details, plan.values);
    if (refused.stale) {
      onStale();
      return false;
    }
    setErrors(refused.errors);
    setFailure(outcome.failure);
    return Object.keys(refused.errors).length > 0;
  }

  const byCategory = (category: CustomFieldCategory) => fields.filter((field) => field.category === category);
  return (
    <FormDialog
      title={t('fields.file.edit')}
      description={t('fields.file.editAbout')}
      saving={saving}
      failure={failure}
      hasErrors={Object.values(errors).some(Boolean)}
      onClose={onClose}
      onSubmit={submit}
    >
      {FIELD_CATEGORIES.map((category) =>
        byCategory(category).length > 0 ? (
          <fieldset key={category} className="flex flex-col gap-4">
            <legend className="mb-1 text-sm font-semibold text-muted-foreground">{t(`fields.category.${category}`)}</legend>
            {byCategory(category).map((field) => (
              <ValueInput
                key={field.field_id}
                field={field}
                draft={drafts[field.field_id] ?? ''}
                error={errors[field.field_id] ? t(errors[field.field_id]!) : undefined}
                onChange={(draft) => set(field.field_id, draft)}
              />
            ))}
          </fieldset>
        ) : null,
      )}
    </FormDialog>
  );
}

/** The input that fits the field's type. */
export function ValueInput({
  field,
  draft,
  error,
  onChange,
}: {
  field: EmployeeCustomField;
  draft: ValueDraft;
  error: string | undefined;
  onChange: (draft: ValueDraft) => void;
}) {
  const { t } = usePeopleTranslation();
  const { pick } = useBilingual();
  const label = pick(field.label_ar, field.label_en);
  const text = Array.isArray(draft) ? '' : draft;
  const chosen = Array.isArray(draft) ? draft : [];
  if (field.field_type === 'MULTI_CHOICE') {
    return (
      <fieldset aria-invalid={error ? true : undefined} className="flex flex-col gap-1">
        <legend className="mb-1 text-sm font-medium">
          {label}
          {field.required ? <span aria-hidden="true" className="text-danger-fg"> *</span> : null}
        </legend>
        <div className="flex flex-wrap gap-x-6">
          {field.options.map((option) => (
            <CheckboxField
              key={option.id}
              name={`${field.field_id}-${option.id}`}
              label={pick(option.label_ar, option.label_en)}
              checked={chosen.includes(option.id)}
              onChange={(on) => onChange(on ? [...chosen, option.id] : chosen.filter((id) => id !== option.id))}
            />
          ))}
        </div>
        {error ? <p className="text-xs font-medium text-danger-fg">{error}</p> : null}
      </fieldset>
    );
  }
  let control: (props: FieldControlProps) => ReactNode;
  let hint: string | undefined;
  switch (field.field_type) {
    case 'SINGLE_CHOICE':
      control = (props) => (
        <Select {...props} value={chosen[0] ?? ''} onChange={({ target }) => onChange(target.value ? [target.value] : [])}>
          <option value="">{t('fields.file.none')}</option>
          {field.options.map((option) => (
            <option key={option.id} value={option.id}>
              {pick(option.label_ar, option.label_en)}
            </option>
          ))}
        </Select>
      );
      break;
    case 'YES_NO':
      control = (props) => (
        <Select {...props} value={text} onChange={({ target }) => onChange(target.value)}>
          <option value="">{t('fields.file.none')}</option>
          <option value="yes">{t('fields.file.yes')}</option>
          <option value="no">{t('fields.file.no')}</option>
        </Select>
      );
      break;
    case 'DATE':
      control = (props) => <Input {...props} type="date" value={text} onChange={({ target }) => onChange(target.value)} />;
      break;
    case 'NUMBER':
      hint = t('fields.file.numberHint');
      control = (props) => <Input {...props} inputMode="decimal" dir="ltr" autoComplete="off" value={text} onChange={({ target }) => onChange(target.value)} />;
      break;
    default:
      control = (props) => <Input {...props} maxLength={500} autoComplete="off" value={text} onChange={({ target }) => onChange(target.value)} />;
  }
  return (
    <Field label={label} required={field.required} hint={hint} error={error}>
      {control}
    </Field>
  );
}
