import { useState } from 'react';
import { ApiFailureState, LoadingState } from '@/components/states';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { CheckboxField, FormDialog, useMemberLabel, usePick } from '@/modules/approvals/approvalsUi';
import { WordingFields } from './WordingFields';
import {
  EMPTY_WORDING,
  type FormErrors,
  PART_MAX,
  type Wording,
  builtinFields,
  companyFields,
  knownKeys,
  refusals,
  toTemplateText,
  validateWording,
} from './kindsModel';
import { lettersApi } from './lettersApi';
import type { LetterKind, LetterLanguage, LetterTemplateList, LetterTemplateVersion } from './lettersTypes';
import { useLettersTranslation } from './useLettersTranslation';

/** Nothing to ask the server for: a ready `null`. */
const nothing = () => Promise.resolve({ data: null, response: new Response() });

/**
 * The wording of one kind in one language, with its versions. Saving always adds a version. Without the
 * manage right only the versions are shown.
 */
export function WordingDialog({
  kind,
  language,
  mayManage,
  onClose,
  onSaved,
}: {
  kind: LetterKind;
  language: LetterLanguage;
  mayManage: boolean;
  onClose: () => void;
  /** `version` is null for a built-in letter: its save does not answer with a number. */
  onSaved: (version: number | null) => void;
}) {
  const { t } = useLettersTranslation();
  const pick = usePick();
  const client = useApiClient();
  const builtin = kind.origin === 'BUILTIN';
  const catalog = useApiLoad(() => lettersApi.placeholders(client), [client]);
  const versions = useApiLoad(() => lettersApi.versions(client, kind.code, language), [client, kind.code, language]);
  const templates = useApiLoad<LetterTemplateList | null>(() => (builtin ? lettersApi.templates(client) : nothing()), [client, builtin]);
  const [draft, setDraft] = useState<Wording | null>(null);
  const [draftActive, setDraftActive] = useState<boolean | null>(null);
  const [errors, setErrors] = useState<FormErrors>({});
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  const loads = [catalog, versions, templates];
  const failed = loads.find((load) => load.state.status === 'failed');
  const ready = catalog.state.status === 'ready' && versions.state.status === 'ready' && templates.state.status === 'ready';

  const saved = versions.state.status === 'ready' ? versions.state.data.items : [];
  // A built-in letter prints its template row; a company letter its newest version.
  const template = templates.state.status === 'ready' ? templates.state.data?.items.find((item) => item.letter_type === kind.code && item.language === language) : undefined;
  const newest = saved[0];
  const current: Wording = template
    ? { ...EMPTY_WORDING, title: template.title, body: template.body }
    : newest
      ? { title: newest.title, header: newest.header, body: newest.body, footer: newest.footer }
      : EMPTY_WORDING;
  const wording = draft ?? current;
  const active = draftActive ?? template?.active ?? true;
  const changed = JSON.stringify(wording) !== JSON.stringify(current) || (template !== undefined && active !== template.active);
  const items = catalog.state.status === 'ready' ? catalog.state.data.items : [];
  const fields =
    builtin && templates.state.status === 'ready' ? builtinFields(templates.state.data?.placeholders ?? [], items) : companyFields(items, kind.answer_fields);

  async function submit() {
    const problems = validateWording(wording, knownKeys(fields));
    setErrors(problems);
    if (Object.keys(problems).length > 0) return true;
    setSaving(true);
    setFailure(null);
    const text = toTemplateText(wording);
    const outcome = template
      ? await callApi(() => lettersApi.updateTemplate(client, template.letter_type, language, { title: text.title, body: text.body, active }))
      : await callApi(() => lettersApi.saveWording(client, kind.code, language, text));
    setSaving(false);
    if (outcome.ok) {
      onSaved('version_no' in outcome.data ? outcome.data.version_no : null);
      return false;
    }
    const refused = refusals(outcome.failure.details, (field) => field in PART_MAX);
    if (Object.keys(refused).length > 0) {
      setErrors(refused);
      return true;
    }
    setFailure(outcome.failure);
    return false;
  }

  return (
    <FormDialog
      wide
      stickyActions
      title={t('wording.title', { language: t(`kinds.wordingFor.${language}`), name: pick(kind.name_ar, kind.name_en) })}
      saving={saving}
      failure={failure}
      hasErrors={Object.keys(errors).length > 0}
      submitLabel={t('wording.save')}
      hideSubmit={!ready || !mayManage}
      submitDisabled={!changed}
      onClose={onClose}
      onSubmit={submit}
    >
      {failed?.state.status === 'failed' ? (
        <ApiFailureState failure={failed.state.failure} onRetry={() => loads.forEach((load) => load.state.status === 'failed' && load.reload())} />
      ) : !ready ? (
        <LoadingState lines={8} />
      ) : (
        <>
          {mayManage ? (
            <>
              <WordingFields
                language={language}
                value={wording}
                onChange={(next) => {
                  setDraft(next);
                  setErrors({});
                }}
                fields={fields}
                errors={errors}
                onErrors={setErrors}
                withEdges={!builtin}
                preview={{ kind_code: kind.code, answer_fields: null, date_style: builtin ? 'GREGORIAN' : kind.date_style }}
              />
              {template ? <CheckboxField name="active" label={t('wording.active')} checked={active} onChange={setDraftActive} /> : null}
            </>
          ) : null}
          <Versions items={saved} language={language} />
        </>
      )}
    </FormDialog>
  );
}

/** Every saved wording, newest first, to read only. */
function Versions({ items, language }: { items: readonly LetterTemplateVersion[]; language: LetterLanguage }) {
  const { t } = useLettersTranslation();
  const dates = useDateFormatters();
  const member = useMemberLabel();
  return (
    <section aria-label={t('versions.title')} className="flex min-w-0 flex-col gap-2">
      <h3 className="text-sm font-semibold">{t('versions.title')}</h3>
      <p className="text-xs text-muted-foreground">{t('versions.hint')}</p>
      <ul className="flex flex-col gap-2">
        {items.map((version, index) => (
          <li key={version.id} className="min-w-0 rounded-card border border-border">
            <details>
              <summary className="min-h-(--control-height) cursor-pointer rounded-card px-3 py-2 text-sm outline-none focus-visible:ring-2 focus-visible:ring-ring">
                <span className="font-medium">{t('versions.one', { n: version.version_no })}</span>
                {index === 0 ? <> · {t('versions.current')}</> : null}
                <span className="text-xs text-muted-foreground">
                  {' '}
                  · {dates.instant(version.saved_at)} ·{' '}
                  {version.saved_by_membership_id ? member(version.saved_by_membership_id, null, t('versions.byOther')) : t('versions.bySystem')}
                </span>
              </summary>
              <div dir={language === 'AR' ? 'rtl' : 'ltr'} className="flex flex-col gap-2 border-t border-border p-3 text-sm break-words whitespace-pre-wrap">
                {version.header ? <p className="text-xs">{version.header}</p> : null}
                <p className="font-semibold">{version.title}</p>
                <p>{version.body}</p>
                {version.footer ? <p className="text-xs">{version.footer}</p> : null}
              </div>
            </details>
          </li>
        ))}
      </ul>
    </section>
  );
}
