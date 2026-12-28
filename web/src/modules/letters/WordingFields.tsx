import { FileSearchIcon, LockIcon } from 'lucide-react';
import { useId, useRef, useState } from 'react';
import { Trans } from 'react-i18next';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, Input, controlClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { Badge, Ltr, usePick } from '@/modules/approvals/approvalsUi';
import {
  type FormErrors,
  PART_MAX,
  PROTECTED_CLASSES,
  type Wording,
  type WordingField,
  type WordingPart,
  fieldGroups,
  knownKeys,
  protectedIn,
  refusals,
  toTemplateText,
  validateWording,
} from './kindsModel';
import { lettersApi } from './lettersApi';
import { insertPlaceholder, saveBlob, unknownPlaceholders } from './lettersModel';
import type { AnswerField, DateStyle, LetterLanguage, PlaceholderClass } from './lettersTypes';
import { useLettersTranslation } from './useLettersTranslation';

const isPart = (field: string): field is WordingPart => field in PART_MAX;

/** Which protected data a letter prints: a lock and the class in words. */
export function ClassBadge({ cls }: { cls: PlaceholderClass }) {
  const { t } = useLettersTranslation();
  return (
    <Badge tone="warning" icon={LockIcon}>
      {t(`class.${cls}`)}
    </Badge>
  );
}

/** The text of an error at `path`, with the unknown fields of `text` named. */
export function useErrorText() {
  const { t } = useLettersTranslation();
  const pick = usePick();
  return (key: string | undefined, max: number, unknown: readonly string[] = []) =>
    key ? t(key, { max, keys: unknown.join(pick('، ', ', ')) }) : undefined;
}

/**
 * The wording of a letter in one language: title, text at the top and bottom, body, the field picker by class
 * and the preview. Everything typed here is plain text, and is shown as text only.
 */
export function WordingFields({
  language,
  value,
  onChange,
  fields,
  errors,
  onErrors,
  withEdges,
  preview,
}: {
  language: LetterLanguage;
  value: Wording;
  onChange: (next: Wording) => void;
  /** Every field this letter accepts. Those of a class the reader may not see are known, but not offered. */
  fields: readonly WordingField[];
  /** Keyed by part (`title`, `body` …). */
  errors: FormErrors;
  onErrors: (errors: FormErrors) => void;
  /** Text at the top and bottom: company letters only. */
  withEdges: boolean;
  preview: { kind_code: string | null; answer_fields: AnswerField[] | null; date_style: DateStyle };
}) {
  const { t, i18n } = useLettersTranslation();
  const pick = usePick();
  const client = useApiClient();
  const permissions = usePermissions();
  const errorText = useErrorText();
  const id = useId();
  const controls = useRef<Partial<Record<WordingPart, HTMLInputElement | HTMLTextAreaElement | null>>>({});
  const [part, setPart] = useState<WordingPart>('body');
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const dir = language === 'AR' ? 'rtl' : 'ltr';
  const known = knownKeys(fields);
  const all = Object.values(value).join('\n');
  const unknown = unknownPlaceholders(all, known);
  const prints = protectedIn(all, fields);
  // The rights the server asks for before it opens a letter that prints the class (`letters::classes`).
  const maySee = (cls: PlaceholderClass) =>
    cls === 'PAY' ? permissions.can(PERMISSION.payrollRunRead) : cls === 'ID' || cls === 'PERSONAL' ? permissions.can(PERMISSION.personalRead) : true;
  const hidden = PROTECTED_CLASSES.filter((cls) => !maySee(cls) && fields.some((field) => field.cls === cls));

  function insert(key: string) {
    const target = withEdges || part === 'title' ? part : 'body';
    const control = controls.current[target];
    const text = value[target];
    const start = control?.selectionStart ?? text.length;
    const next = insertPlaceholder(text, key, start, control?.selectionEnd ?? start);
    onChange({ ...value, [target]: next.text });
    requestAnimationFrame(() => {
      control?.focus();
      control?.setSelectionRange(next.caret, next.caret);
    });
  }

  async function openPreview() {
    setFailure(null);
    const problems = validateWording(value, known);
    onErrors(problems);
    if (Object.keys(problems).length > 0) return;
    setBusy(true);
    // Opened inside the click: a tab opened after the answer arrives is blocked as a pop-up.
    const tab = window.open('', '_blank');
    const outcome = await callApi(() => lettersApi.preview(client, { ...preview, ...toTemplateText(value), language }));
    setBusy(false);
    if (!outcome.ok) {
      tab?.close();
      const refused = refusals(outcome.failure.details, isPart);
      if (Object.keys(refused).length > 0) onErrors(refused);
      else setFailure(outcome.failure);
      return;
    }
    const blob = new Blob([outcome.data as unknown as BlobPart], { type: 'application/pdf' });
    if (!tab) {
      saveBlob('preview.pdf', blob);
      return;
    }
    const url = URL.createObjectURL(blob);
    tab.location.href = url;
    window.setTimeout(() => URL.revokeObjectURL(url), 60_000);
  }

  const field = (name: WordingPart, rows: number) => (
    <Field
      label={t(`wording.field.${name}`)}
      hint={name === 'body' ? t('wording.bodyHint', { max: PART_MAX.body }) : undefined}
      required={name === 'title' || name === 'body'}
      error={errorText(errors[name], PART_MAX[name], unknownPlaceholders(value[name], known))}
    >
      {(control) => {
        const shared = {
          ...control,
          name: `${name}_${language.toLowerCase()}`,
          dir,
          maxLength: PART_MAX[name],
          value: value[name],
          onFocus: () => setPart(name),
        };
        return rows === 1 ? (
          <Input {...shared} ref={(node) => void (controls.current[name] = node)} onChange={(event) => onChange({ ...value, [name]: event.target.value })} />
        ) : (
          <textarea
            {...shared}
            // The unknown-field warning belongs to this field (ux312-5).
            aria-describedby={[control['aria-describedby'], name === 'body' && unknown.length > 0 ? `${id}-unknown` : null].filter(Boolean).join(' ') || undefined}
            ref={(node) => void (controls.current[name] = node)}
            rows={rows}
            className={cn(controlClasses, 'h-auto py-2 leading-relaxed', name === 'body' && 'min-h-48')}
            onChange={(event) => onChange({ ...value, [name]: event.target.value })}
          />
        );
      }}
    </Field>
  );

  const insertClasses =
    'rounded-input px-2 py-1.5 text-start text-xs outline-none hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring min-h-(--control-height)';
  const genderToken = i18n.getFixedT(language === 'AR' ? 'ar' : 'en', 'letters')('wording.genderToken');

  return (
    <div className="flex min-w-0 flex-col gap-4">
      <p className="text-sm text-muted-foreground">
        {/* The `{{…}}` example is isolated left-to-right so its braces never mirror or split in RTL (ux312-3). */}
        <Trans t={t} i18nKey="wording.hint" values={{ example: '{{employee.name}}' }} components={{ ltr: <Ltr>{null}</Ltr> }} />
      </p>
      {field('title', 1)}
      {withEdges ? field('header', 2) : null}
      {field('body', 12)}
      {withEdges ? field('footer', 2) : null}
      <p id={`${id}-unknown`} role="status" className="text-xs font-medium text-danger-fg empty:hidden">
        {unknown.length > 0 ? (
          <>
            {t('wording.unknownNow')} <Ltr>{unknown.join(' ')}</Ltr>
          </>
        ) : null}
      </p>
      {prints.length > 0 ? (
        <div className="flex flex-col gap-1">
          <p className="flex flex-wrap items-center gap-2 text-sm">
            {t('wording.prints')}
            {prints.map((cls) => (
              <ClassBadge key={cls} cls={cls} />
            ))}
          </p>
          <p className="text-xs text-muted-foreground">{t('wording.printsHint')}</p>
        </div>
      ) : null}
      <div className="flex flex-col items-start gap-1">
        <Button type="button" variant="outline" disabled={busy} onClick={() => void openPreview()}>
          <FileSearchIcon aria-hidden="true" />
          {busy ? t('wording.previewing') : t('wording.preview')}
        </Button>
        <p className="text-xs text-muted-foreground">{t('wording.previewHint')}</p>
        {failure ? <SaveFailureMessage failure={failure} /> : null}
      </div>
      <section aria-labelledby={`${id}-fields`} className="flex min-w-0 flex-col gap-3 rounded-card border border-border p-3">
        <div>
          <h3 id={`${id}-fields`} className="text-sm font-semibold">
            {t('wording.fields')}
          </h3>
          <p className="text-xs text-muted-foreground">{t('wording.fieldsHint')}</p>
        </div>
        {fieldGroups(fields, maySee).map((group) => (
          <div key={group.cls} role="group" aria-label={t(`class.${group.cls}`)} className="flex min-w-0 flex-col gap-1">
            <p className="text-xs font-semibold">
              {PROTECTED_CLASSES.includes(group.cls) ? <ClassBadge cls={group.cls} /> : t(`class.${group.cls}`)}
            </p>
            <ul className="grid gap-1 sm:grid-cols-2">
              {group.fields.map((item) => {
                const name = pick(item.name_ar, item.name_en);
                return (
                  <li key={item.key} className="min-w-0">
                    <button type="button" onClick={() => insert(item.key)} className={cn(insertClasses, 'flex w-full flex-col items-start')}>
                      <Ltr>{`{{${item.key}}}`}</Ltr>
                      <span className="text-muted-foreground">{name}</span>
                    </button>
                    {item.date
                      ? (['gregorian', 'hijri'] as const).map((form) => (
                          <button
                            key={form}
                            type="button"
                            aria-label={`${name} (${t(`wording.form.${form}`)})`}
                            onClick={() => insert(`${item.key}.${form}`)}
                            className={cn(insertClasses, 'text-primary')}
                          >
                            {t(`wording.form.${form}`)}
                          </button>
                        ))
                      : null}
                  </li>
                );
              })}
            </ul>
          </div>
        ))}
        <button type="button" onClick={() => insert(genderToken)} className={cn(insertClasses, 'flex w-full flex-col items-start')}>
          <bdi dir={dir}>{`{{${genderToken}}}`}</bdi>
          <span className="text-muted-foreground">{t('wording.gender')}</span>
        </button>
        {hidden.includes('PAY') ? <p className="text-xs text-muted-foreground">{t('wording.hiddenPay')}</p> : null}
        {hidden.some((cls) => cls !== 'PAY') ? <p className="text-xs text-muted-foreground">{t('wording.hiddenPersonal')}</p> : null}
      </section>
    </div>
  );
}
