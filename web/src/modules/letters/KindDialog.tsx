import { type ReactNode, useState } from 'react';
import { Trans } from 'react-i18next';
import { Link } from '@/app/router';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, Input, Select, controlClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { approvalsApi } from '@/modules/approvals/approvalsApi';
import { CheckboxField, FilterTabs, FormDialog, Ltr, usePick } from '@/modules/approvals/approvalsUi';
import { isAllEmployees, useAudienceSummary } from '@/modules/approvals/designer/designerUi';
import { APPROVALS_PATHS } from '@/modules/approvals/paths';
import { WordingFields, useErrorText } from './WordingFields';
import {
  ANSWER_TYPES,
  CODE_PREFIX,
  DATE_STYLES,
  type FormErrors,
  type KindForm,
  NAME_MAX,
  OPTIONS_MAX,
  QUESTIONS_MAX,
  type QuestionForm,
  codeFromName,
  companyFields,
  keyFromLabel,
  kindForm,
  kindInput,
  kindPatch,
  maxOf,
  newQuestion,
  refusals,
  toAnswerFields,
  validateKind,
  wordingPath,
} from './kindsModel';
import { lettersApi } from './lettersApi';
import { type AnswerType, type DateStyle, LETTER_LANGUAGES, type LetterKind, type LetterLanguage } from './lettersTypes';
import { useLettersTranslation } from './useLettersTranslation';

/** The refusals this form shows beside a field; anything else is told at the top of the dialog. */
const SHOWN = /^(code|name_ar|name_en|date_style|answer_fields(\[\d+\]\.(key|label_ar|label_en|options))?|templates\.(ar|en)\.(title|header|body|footer))$/;

function Group({ title, hint, children }: { title: string; hint?: string; children: ReactNode }) {
  return (
    <fieldset className="flex min-w-0 flex-col gap-3 rounded-card border border-border p-4">
      <legend className="px-1 text-sm font-semibold">{title}</legend>
      {hint ? <p className="text-xs text-muted-foreground">{hint}</p> : null}
      {children}
    </fieldset>
  );
}

/**
 * The settings of a letter kind; `kind = null` creates a company kind together with its first wording in both
 * languages. A built-in letter keeps its name, questions and date style, so they are not offered.
 */
export function KindDialog({ kind, onClose, onSaved }: { kind: LetterKind | null; onClose: () => void; onSaved: (kind: LetterKind) => void }) {
  const { t } = useLettersTranslation();
  const pick = usePick();
  const client = useApiClient();
  const errorText = useErrorText();
  const audienceSummary = useAudienceSummary();
  const catalog = useApiLoad(() => lettersApi.placeholders(client), [client]);
  const [form, setForm] = useState<KindForm>(() => kindForm(kind));
  const [language, setLanguage] = useState<LetterLanguage>('AR');
  const [errors, setErrors] = useState<FormErrors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const builtin = kind?.origin === 'BUILTIN';
  const items = catalog.state.status === 'ready' ? catalog.state.data.items : [];

  function set(patch: Partial<KindForm>) {
    setForm((prev) => ({ ...prev, ...patch }));
    setErrors({});
  }
  const problem = (path: string) => errorText(errors[path], maxOf(path));

  /** Shows the problems; a problem in the hidden language brings its tab to the front. */
  function show(problems: FormErrors) {
    setErrors(problems);
    const paths = Object.keys(problems);
    const first = LETTER_LANGUAGES.find((candidate) => paths.some((path) => path.startsWith(wordingPath(candidate))));
    if (first && !paths.some((path) => path.startsWith(wordingPath(language)))) setLanguage(first);
  }

  async function submit() {
    const problems = validateKind(form, kind, items);
    if (Object.keys(problems).length > 0) {
      show(problems);
      return true;
    }
    const patch = kind ? kindPatch(kind, form) : null;
    if (patch && Object.keys(patch).length === 0) {
      onClose();
      return false;
    }
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() => (kind && patch ? lettersApi.updateKind(client, kind.code, patch) : lettersApi.createKind(client, kindInput(form))));
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data);
      return false;
    }
    const refused = refusals(outcome.failure.details, (field) => SHOWN.test(field));
    if (Object.keys(refused).length > 0) {
      show(refused);
      return true;
    }
    setFailure(outcome.failure);
    return false;
  }

  const path = wordingPath(language);
  const wordingErrors = Object.fromEntries(Object.entries(errors).flatMap(([key, value]) => (key.startsWith(path) ? [[key.slice(path.length), value]] : [])));

  return (
    <FormDialog
      wide
      stickyActions
      title={kind ? t('kindForm.editTitle', { name: pick(kind.name_ar, kind.name_en) }) : t('kindForm.newTitle')}
      description={t(kind ? (builtin ? 'kindForm.builtinHint' : 'kindForm.editHint') : 'kindForm.newHint')}
      saving={saving}
      failure={failure}
      hasErrors={Object.keys(errors).length > 0}
      submitLabel={kind ? undefined : t('kindForm.create')}
      // A new letter needs the field list to be written and checked.
      hideSubmit={!kind && catalog.state.status !== 'ready'}
      onClose={onClose}
      onSubmit={submit}
    >
      {builtin ? null : (
        <div className="grid gap-4 sm:grid-cols-2">
          <Field label={t('kindForm.nameAr')} required error={problem('name_ar')}>
            {(control) => <Input {...control} name="name_ar" dir="rtl" maxLength={NAME_MAX} value={form.name_ar} onChange={(event) => set({ name_ar: event.target.value })} />}
          </Field>
          <Field label={t('kindForm.nameEn')} required error={problem('name_en')}>
            {(control) => (
              <Input
                {...control}
                name="name_en"
                dir="ltr"
                maxLength={NAME_MAX}
                value={form.name_en}
                onChange={(event) => set({ name_en: event.target.value, ...(kind || form.codeTyped ? {} : { code: codeFromName(event.target.value) }) })}
              />
            )}
          </Field>
          {kind ? null : (
            <Field
              label={t('kindForm.code')}
              hint={<Trans t={t} i18nKey="kindForm.codeHint" components={{ ltr: <Ltr>{null}</Ltr> }} />}
              required
              error={problem('code')}
            >
              {(control) => (
                <Input
                  {...control}
                  name="code"
                  dir="ltr"
                  autoComplete="off"
                  value={form.code}
                  onChange={(event) => {
                    const typed = event.target.value.toLowerCase();
                    set({ code: typed.startsWith(CODE_PREFIX) ? typed : form.code, codeTyped: true });
                  }}
                />
              )}
            </Field>
          )}
        </div>
      )}

      <Group title={t('kindForm.who')}>
        <CheckboxField name="self_service" label={t('kindForm.selfService')} checked={form.self_service} onChange={(self_service) => set({ self_service })} />
        <p className="text-sm">
          {t('kindForm.audience')} {audienceSummary(kind?.audience)}
        </p>
        {isAllEmployees(kind?.audience) ? null : <p className="text-xs text-muted-foreground">{t('kindForm.audienceLater')}</p>}
      </Group>

      <Group title={t('kindForm.asks')}>
        <CheckboxField name="needs_addressee" label={t('kindForm.needsAddressee')} checked={form.needs_addressee} onChange={(needs_addressee) => set({ needs_addressee })} />
        <CheckboxField name="needs_purpose" label={t('kindForm.needsPurpose')} checked={form.needs_purpose} onChange={(needs_purpose) => set({ needs_purpose })} />
      </Group>

      {builtin ? null : (
        <>
          <Questions questions={form.questions} onChange={(questions) => set({ questions })} problem={problem} />
          <Field className="max-w-80" label={t('kindForm.dateStyle')} error={problem('date_style')}>
            {(control) => (
              <Select {...control} name="date_style" value={form.date_style} onChange={(event) => set({ date_style: event.target.value as DateStyle })}>
                {DATE_STYLES.map((style) => (
                  <option key={style} value={style}>
                    {t(`kindForm.date.${style}`)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
        </>
      )}

      <Group title={t('kindForm.path')} hint={t('kindForm.pathHint')}>
        <ApprovalPath />
      </Group>

      {kind ? null : (
        <Group title={t('kindForm.wording')} hint={t('kindForm.wordingHint')}>
          {catalog.state.status === 'loading' ? <LoadingState lines={4} /> : null}
          {catalog.state.status === 'failed' ? <ApiFailureState failure={catalog.state.failure} onRetry={catalog.reload} /> : null}
          {catalog.state.status === 'ready' ? (
            <>
              <FilterTabs
                label={t('kindForm.wording')}
                tabs={LETTER_LANGUAGES.map((key) => ({ key, label: t(`kinds.wordingFor.${key}`) }))}
                value={language}
                onChange={setLanguage}
              />
              <WordingFields
                key={language}
                language={language}
                value={form.wording[language]}
                onChange={(next) => set({ wording: { ...form.wording, [language]: next } })}
                fields={companyFields(items, toAnswerFields(form.questions))}
                errors={wordingErrors}
                onErrors={(next) => setErrors(Object.fromEntries(Object.entries(next).map(([part, value]) => [path + part, value])))}
                withEdges
                preview={{ kind_code: null, answer_fields: toAnswerFields(form.questions), date_style: form.date_style }}
              />
            </>
          ) : null}
        </Group>
      )}
    </FormDialog>
  );
}

/** The approval path of letters is the one of the request type `letter`; it opens beside this form, which stays. */
function ApprovalPath() {
  const { t } = useLettersTranslation();
  const client = useApiClient();
  const may = usePermissions().can(PERMISSION.approvalsTypeManage);
  const types = useApiLoad<{ items: ReadonlyArray<{ id: string; module?: string | null }> }>(
    () => (may ? approvalsApi.listRequestTypes(client) : Promise.resolve({ data: { items: [] }, response: new Response() })),
    [client, may],
  );
  if (!may) return <p className="text-sm text-muted-foreground">{t('kindForm.pathDenied')}</p>;
  const type = types.state.status === 'ready' ? types.state.data.items.find((item) => item.module === 'letters') : undefined;
  return (
    <Link href={type ? APPROVALS_PATHS.type(type.id, 'paths') : APPROVALS_PATHS.types} target="_blank" rel="noopener" className="self-start text-sm text-primary underline-offset-4 hover:underline">
      {t('kindForm.pathOpen')}
    </Link>
  );
}

/** Up to five questions asked with the request. Each answer is a field `{{request.<key>}}` of the wording. */
function Questions({
  questions,
  onChange,
  problem,
}: {
  questions: readonly QuestionForm[];
  onChange: (questions: QuestionForm[]) => void;
  problem: (path: string) => string | undefined;
}) {
  const { t } = useLettersTranslation();
  const full = questions.length >= QUESTIONS_MAX;
  const refused = problem('answer_fields');
  return (
    <Group title={t('question.title')} hint={t('question.hint', { max: QUESTIONS_MAX })}>
      {refused ? (
        <p role="alert" className="text-xs font-medium text-danger-fg">
          {refused}
        </p>
      ) : null}
      {questions.length === 0 ? <p className="text-sm text-muted-foreground">{t('question.none')}</p> : null}
      {questions.map((question, i) => {
        const at = `answer_fields[${i}].`;
        const set = (patch: Partial<QuestionForm>) => onChange(questions.map((other) => (other.id === question.id ? { ...other, ...patch } : other)));
        return (
          <div key={question.id} role="group" aria-label={t('question.one', { n: i + 1 })} className="flex min-w-0 flex-col gap-3 border-t border-border pt-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <p className="text-sm font-medium">{t('question.one', { n: i + 1 })}</p>
              <Button type="button" size="sm" variant="ghost" onClick={() => onChange(questions.filter((other) => other.id !== question.id))}>
                {t('question.remove', { n: i + 1 })}
              </Button>
            </div>
            <div className="grid gap-3 sm:grid-cols-2">
              <Field label={t('question.labelAr')} required error={problem(`${at}label_ar`)}>
                {(control) => <Input {...control} dir="rtl" maxLength={NAME_MAX} value={question.label_ar} onChange={(event) => set({ label_ar: event.target.value })} />}
              </Field>
              <Field label={t('question.labelEn')} required error={problem(`${at}label_en`)}>
                {(control) => (
                  <Input
                    {...control}
                    dir="ltr"
                    maxLength={NAME_MAX}
                    value={question.label_en}
                    onChange={(event) => set({ label_en: event.target.value, ...(question.keyState === 'auto' ? { key: keyFromLabel(event.target.value) } : {}) })}
                  />
                )}
              </Field>
              <Field
                label={t('question.key')}
                hint={<Trans t={t} i18nKey="question.keyHint" values={{ token: `{{request.${question.key}}}` }} components={{ ltr: <Ltr>{null}</Ltr> }} />}
                required
                error={problem(`${at}key`)}
              >
                {(control) => (
                  <Input
                    {...control}
                    dir="ltr"
                    autoComplete="off"
                    disabled={question.keyState === 'saved'}
                    value={question.key}
                    onChange={(event) => set({ key: event.target.value.toLowerCase(), keyState: 'typed' })}
                  />
                )}
              </Field>
              <Field label={t('question.type')}>
                {(control) => (
                  <Select {...control} value={question.type} onChange={(event) => set({ type: event.target.value as AnswerType })}>
                    {ANSWER_TYPES.map((type) => (
                      <option key={type} value={type}>
                        {t(`question.types.${type}`)}
                      </option>
                    ))}
                  </Select>
                )}
              </Field>
            </div>
            {question.type === 'CHOICE' ? (
              <Field label={t('question.options')} hint={t('question.optionsHint', { max: OPTIONS_MAX })} required error={problem(`${at}options`)}>
                {(control) => (
                  <textarea
                    {...control}
                    dir="auto"
                    rows={4}
                    className={cn(controlClasses, 'h-auto py-2 leading-relaxed')}
                    value={question.options}
                    onChange={(event) => set({ options: event.target.value })}
                  />
                )}
              </Field>
            ) : null}
            <CheckboxField name={`required_${question.id}`} label={t('question.required')} checked={question.required} onChange={(required) => set({ required })} />
          </div>
        );
      })}
      <Button type="button" variant="outline" className="self-start" disabled={full} onClick={() => onChange([...questions, newQuestion()])}>
        {t('question.add')}
      </Button>
      {full ? <p className="text-xs text-muted-foreground">{t('question.full')}</p> : null}
    </Group>
  );
}
