import { FileCogIcon } from 'lucide-react';
import { useRef, useState } from 'react';
import { Trans } from 'react-i18next';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, Input, controlClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { cn } from '@/lib/utils';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { CheckboxField, FormDialog, Ltr, Notice, TableRegion } from '@/modules/approvals/approvalsUi';
import { lettersApi } from './lettersApi';
import {
  BODY_MAX,
  TITLE_MAX,
  type TemplateFormErrors,
  type TemplateFormValues,
  insertPlaceholder,
  templateKey,
  unknownPlaceholders,
  validateTemplate,
} from './lettersModel';
import { tdClasses, thClasses } from './lettersUi';
import { LETTER_LANGUAGES, LETTER_TYPES, type LetterTemplate, type LetterTemplateList, type Placeholder } from './lettersTypes';
import { useLettersTranslation } from './useLettersTranslation';

const UNKNOWN_WARNING_ID = 'template-unknown-placeholders';

/** `/admin/letter-templates` — the wording of each letter type in Arabic and English (HR). */
export function LetterTemplatesPage() {
  const { t } = useLettersTranslation();
  const client = useApiClient();
  const permissions = usePermissions();
  const dates = useDateFormatters();
  const templates = useApiLoad(() => lettersApi.templates(client), [client]);
  const [editing, setEditing] = useState<LetterTemplate | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const mayManage = permissions.can(PERMISSION.lettersTemplateManage);

  if (templates.state.status === 'loading') {
    return (
      <>
        <PageHeader title={t('templates.title')} subtitle={t('templates.subtitle')} />
        <LoadingState lines={8} />
      </>
    );
  }
  if (templates.state.status === 'failed') {
    return (
      <>
        <PageHeader title={t('templates.title')} subtitle={t('templates.subtitle')} />
        <ApiFailureState failure={templates.state.failure} onRetry={templates.reload} />
      </>
    );
  }
  const data: LetterTemplateList = templates.state.data;
  const byKey = new Map(data.items.map((item) => [templateKey(item), item]));
  const rows = LETTER_TYPES.flatMap((type) => LETTER_LANGUAGES.map((language) => byKey.get(`${type}/${language}`))).filter(
    (item): item is LetterTemplate => !!item,
  );

  function saved(template: LetterTemplate) {
    setEditing(null);
    templates.setData({ ...data, items: data.items.map((item) => (item.id === template.id ? template : item)) });
    setNotice(t('templates.saved', { name: `${t(`type.${template.letter_type}`)} — ${t(`language.${template.language}`)}` }));
  }

  return (
    <>
      <PageHeader title={t('templates.title')} subtitle={t('templates.subtitle')} />
      <Notice text={notice} />
      {rows.length === 0 ? (
        <EmptyState icon={FileCogIcon} title={t('templates.emptyTitle')} description={t('templates.empty')} />
      ) : (
        <TableRegion label={t('templates.caption')}>
          <table className="w-full text-sm">
            <caption className="sr-only">{t('templates.caption')}</caption>
            <thead className="bg-muted text-muted-foreground">
              <tr>
                <th scope="col" className={thClasses}>{t('col.letter')}</th>
                <th scope="col" className={thClasses}>{t('col.language')}</th>
                <th scope="col" className={thClasses}>{t('templates.col.title')}</th>
                <th scope="col" className={thClasses}>{t('templates.col.state')}</th>
                <th scope="col" className={thClasses}>{t('templates.col.updated')}</th>
                {mayManage ? <th scope="col" className={thClasses}>{t('col.actions')}</th> : null}
              </tr>
            </thead>
            <tbody>
              {rows.map((template) => (
                <tr key={template.id} className="border-t border-border">
                  <th scope="row" className={thClasses}>{t(`type.${template.letter_type}`)}</th>
                  <td className={tdClasses}>{t(`language.${template.language}`)}</td>
                  <td className={tdClasses} dir={template.language === 'AR' ? 'rtl' : 'ltr'}>{template.title}</td>
                  <td className={tdClasses}>{template.active ? t('templates.active') : t('templates.inactive')}</td>
                  <td className={tdClasses}>{dates.instant(template.updated_at)}</td>
                  {mayManage ? (
                    <td className={tdClasses}>
                      <Button
                        type="button"
                        size="sm"
                        variant="outline"
                        aria-label={`${t('templates.edit')} ${t(`type.${template.letter_type}`)} — ${t(`language.${template.language}`)}`}
                        onClick={() => setEditing(template)}
                      >
                        {t('templates.edit')}
                      </Button>
                    </td>
                  ) : null}
                </tr>
              ))}
            </tbody>
          </table>
        </TableRegion>
      )}
      {editing ? (
        <TemplateDialog template={editing} placeholders={data.placeholders} onClose={() => setEditing(null)} onSaved={saved} />
      ) : null}
    </>
  );
}

const SERVER_CODE: Record<string, string> = {
  OUT_OF_RANGE: 'form.tooLong',
  UNKNOWN_PLACEHOLDER: 'templates.error.unknown',
};

/** Edit one template: title, body (plain text with `{{placeholders}}`), active; the placeholder list inserts at the caret. */
function TemplateDialog({
  template,
  placeholders,
  onClose,
  onSaved,
}: {
  template: LetterTemplate;
  placeholders: readonly Placeholder[];
  onClose: () => void;
  onSaved: (template: LetterTemplate) => void;
}) {
  const { t } = useLettersTranslation();
  const client = useApiClient();
  const bodyRef = useRef<HTMLTextAreaElement>(null);
  const [values, setValues] = useState<TemplateFormValues>({ title: template.title, body: template.body, active: template.active });
  const [errors, setErrors] = useState<TemplateFormErrors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const known = placeholders.map((item) => item.key);
  const dir = template.language === 'AR' ? 'rtl' : 'ltr';
  const unknown = unknownPlaceholders(`${values.title}\n${values.body}`, known);

  function insert(key: string) {
    const area = bodyRef.current;
    const start = area?.selectionStart ?? values.body.length;
    const end = area?.selectionEnd ?? start;
    const next = insertPlaceholder(values.body, key, start, end);
    setValues((current) => ({ ...current, body: next.text }));
    requestAnimationFrame(() => {
      area?.focus();
      area?.setSelectionRange(next.caret, next.caret);
    });
  }

  async function submit() {
    const next = validateTemplate(values, known);
    setErrors(next);
    if (Object.keys(next).length > 0) return true;
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() =>
      lettersApi.updateTemplate(client, template.letter_type, template.language, {
        title: values.title.trim(),
        body: values.body,
        active: values.active,
      }),
    );
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data);
      return false;
    }
    const fields: TemplateFormErrors = {};
    for (const detail of outcome.failure.details) {
      if (detail.field === 'title' || detail.field === 'body') fields[detail.field] = SERVER_CODE[detail.code] ?? 'form.invalid';
    }
    if (Object.keys(fields).length > 0) {
      setErrors(fields);
      return true;
    }
    setFailure(outcome.failure);
    return false;
  }

  const err = (key: 'title' | 'body') =>
    errors[key] ? t(errors[key]!, { max: key === 'title' ? TITLE_MAX : BODY_MAX, keys: unknown.join('، ') }) : undefined;

  return (
    <FormDialog
      wide
      title={t('templates.editTitle', { type: t(`type.${template.letter_type}`), language: t(`language.${template.language}`) })}
      description={
        // The `{{…}}` example is isolated left-to-right so its braces never mirror or split in RTL (ux312-3).
        <Trans t={t} i18nKey="templates.editHint" values={{ example: '{{employee.name}}' }} components={{ ltr: <Ltr>{null}</Ltr> }} />
      }
      saving={saving}
      failure={failure}
      hasErrors={Object.keys(errors).length > 0}
      onClose={onClose}
      onSubmit={submit}
    >
      <Field label={t('templates.field.title')} required error={err('title')}>
        {(control) => (
          <Input {...control} name="title" dir={dir} maxLength={TITLE_MAX} value={values.title} onChange={(event) => setValues((current) => ({ ...current, title: event.target.value }))} />
        )}
      </Field>
      <Field label={t('templates.field.body')} hint={t('templates.field.bodyHint', { max: BODY_MAX })} required error={err('body')}>
        {(control) => (
          <textarea
            {...control}
            // The unknown-field warning belongs to this field (ux312-5).
            aria-describedby={
              [control['aria-describedby'], unknown.length > 0 ? UNKNOWN_WARNING_ID : null].filter(Boolean).join(' ') || undefined
            }
            ref={bodyRef}
            name="body"
            dir={dir}
            rows={12}
            maxLength={BODY_MAX}
            className={cn(controlClasses, 'h-auto min-h-48 py-2 leading-relaxed')}
            value={values.body}
            onChange={(event) => setValues((current) => ({ ...current, body: event.target.value }))}
          />
        )}
      </Field>
      {unknown.length > 0 ? (
        <p id={UNKNOWN_WARNING_ID} className="text-xs font-medium text-danger-fg" role="status">
          {t('templates.unknownNow')} <Ltr>{unknown.join(' ')}</Ltr>
        </p>
      ) : null}
      <CheckboxField
        name="active"
        label={t('templates.field.active')}
        checked={values.active}
        onChange={(checked) => setValues((current) => ({ ...current, active: checked }))}
      />
      <section aria-labelledby="placeholders-heading" className="rounded-card border border-border p-3">
        <h3 id="placeholders-heading" className="text-sm font-semibold">
          {t('templates.placeholders')}
        </h3>
        <p className="mb-2 text-xs text-muted-foreground">{t('templates.placeholdersHint')}</p>
        <ul className="grid gap-1 sm:grid-cols-2">
          {placeholders.map((item) => (
            <li key={item.key}>
              <button
                type="button"
                onClick={() => insert(item.key)}
                className="flex w-full flex-col items-start rounded-input px-2 py-1.5 text-start text-xs outline-none hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring"
              >
                <Ltr>{`{{${item.key}}}`}</Ltr>
                <span className="text-muted-foreground">{t(`placeholder.${item.key}`, { defaultValue: item.description })}</span>
              </button>
            </li>
          ))}
        </ul>
      </section>
    </FormDialog>
  );
}
