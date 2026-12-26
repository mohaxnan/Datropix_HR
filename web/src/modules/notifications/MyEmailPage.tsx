import { LockIcon, MailXIcon } from 'lucide-react';
import { type FormEvent, useState } from 'react';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { type MailLanguage, type MyEmailPreferences, emailApi } from './emailApi';
import {
  EMAIL_MODES,
  MAIL_LANGUAGES,
  type MyEmailDraft,
  companySendsNothing,
  myDraftFrom,
  myEmailRefusal,
  myKinds,
  toMyUpdate,
} from './emailModel';
import { useNotificationsTranslation } from './useNotificationsTranslation';

/**
 * `/me/email` — the signed-in person's own e-mail choices (T-0173 S5, spec 17 §4): language of mails, INSTANT /
 * DAILY / WEEKLY / OFF, and a switch per optional kind. The approval kinds are mandatory (the server refuses to mute
 * them, MANDATORY_KIND): shown on and locked, with the reason. The in-app bell is never affected. Own data: needs
 * `alerts.notification.read_own`, which every role holds.
 */
export function MyEmailPage() {
  const { t } = useNotificationsTranslation();
  const client = useApiClient();
  const { state, reload, setData } = useApiLoad(() => emailApi.getMine(client), [client]);
  return (
    <>
      <PageHeader title={t('email.me.title')} subtitle={t('email.me.subtitle')} />
      {state.status === 'loading' ? (
        <LoadingState lines={6} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} />
      ) : companySendsNothing(state.data) ? (
        <EmptyState icon={MailXIcon} title={t('email.me.company_off_title')} description={t('email.me.company_off')} />
      ) : (
        <MyEmailForm prefs={state.data} onSaved={setData} />
      )}
    </>
  );
}

function MyEmailForm({ prefs, onSaved }: { prefs: MyEmailPreferences; onSaved: (prefs: MyEmailPreferences) => void }) {
  const { t } = useNotificationsTranslation();
  const client = useApiClient();
  const [draft, setDraft] = useState<MyEmailDraft>(() => myDraftFrom(prefs));
  const [saving, setSaving] = useState(false);
  const [saved, setSaved] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [refusal, setRefusal] = useState<ReturnType<typeof myEmailRefusal>>(null);
  const { locked, optional, inAppOnly } = myKinds(prefs);

  function change(next: Partial<MyEmailDraft>) {
    setDraft((prev) => ({ ...prev, ...next }));
    setSaved(false);
  }

  async function submit(event: FormEvent) {
    event.preventDefault();
    setFailure(null);
    setRefusal(null);
    setSaved(false);
    const body = toMyUpdate(draft, prefs);
    setSaving(true);
    const outcome = await callApi(() => emailApi.updateMine(client, body));
    setSaving(false);
    if (!outcome.ok) {
      const known = myEmailRefusal(outcome.failure.details, body.muted_kinds);
      if (known) setRefusal(known);
      else setFailure(outcome.failure);
      return;
    }
    setDraft(myDraftFrom(outcome.data));
    onSaved(outcome.data);
    setSaved(true);
  }

  const languageLabel = (language: MailLanguage | null) =>
    language === null ? t('email.me.language_default') : t(`language.${language === 'AR' ? 'ar' : 'en'}`, { ns: 'common' });

  return (
    <form noValidate onSubmit={(event) => void submit(event)} className="flex max-w-2xl flex-col gap-8">
      <fieldset className="flex flex-col gap-2">
        <legend className="mb-1 text-base font-semibold">{t('email.me.language')}</legend>
        {[null, ...MAIL_LANGUAGES].map((language) => {
          const id = `my-email-language-${language ?? 'DEFAULT'}`;
          return (
            <div key={id} className="flex items-center gap-3">
              <input
                id={id}
                type="radio"
                name="my-email-language"
                checked={draft.language === language}
                disabled={saving}
                onChange={() => change({ language })}
                className="size-5 shrink-0 accent-primary"
              />
              <label htmlFor={id} className="text-sm" lang={language === 'EN' ? 'en' : language === 'AR' ? 'ar' : undefined}>
                {languageLabel(language)}
              </label>
            </div>
          );
        })}
      </fieldset>

      <fieldset className="flex flex-col gap-2">
        <legend className="mb-1 text-base font-semibold">{t('email.me.mode')}</legend>
        {EMAIL_MODES.map((mode) => {
          const id = `my-email-mode-${mode}`;
          // Digests (S3) are not sent yet: the two digest choices say so (orch decision, claude-ux #746 fix 10).
          const soonId = mode === 'DAILY' || mode === 'WEEKLY' ? `${id}-soon` : undefined;
          return (
            <div key={mode} className="flex items-start gap-3">
              <input
                id={id}
                type="radio"
                name="my-email-mode"
                checked={draft.mode === mode}
                disabled={saving}
                onChange={() => change({ mode })}
                aria-describedby={soonId}
                className="mt-0.5 size-5 shrink-0 accent-primary"
              />
              <div className="flex flex-col gap-0.5">
                <label htmlFor={id} className="text-sm">
                  {t(`email.me.mode_${mode}`)}
                </label>
                {soonId ? (
                  <p id={soonId} className="text-xs text-muted-foreground">
                    {t('email.me.digest_soon')}
                  </p>
                ) : null}
              </div>
            </div>
          );
        })}
      </fieldset>

      <fieldset className="flex flex-col gap-3">
        <legend className="mb-1 text-base font-semibold">{t('email.me.kinds')}</legend>
        <ul className="flex flex-col gap-3">
          {locked.map((kind) => (
            <li key={kind} className="flex items-start gap-3">
              <LockIcon aria-hidden="true" className="mt-0.5 size-5 shrink-0 text-muted-foreground" />
              <div className="flex flex-col gap-0.5">
                <span className="text-sm">{t(`email.kind.${kind}`)}</span>
                <span className="text-xs text-muted-foreground">{t('email.me.kind_locked')}</span>
              </div>
            </li>
          ))}
          {optional.map((kind) => {
            const id = `my-email-kind-${kind}`;
            const on = !draft.muted.includes(kind);
            return (
              <li key={kind} className="flex items-center gap-3">
                <input
                  id={id}
                  type="checkbox"
                  role="switch"
                  checked={on}
                  disabled={saving}
                  onChange={(event) =>
                    change({ muted: event.target.checked ? draft.muted.filter((one) => one !== kind) : [...draft.muted, kind] })
                  }
                  className="size-5 shrink-0 accent-primary"
                />
                <label htmlFor={id} className="text-sm">
                  {t(`email.kind.${kind}`)}
                </label>
              </li>
            );
          })}
        </ul>
        {inAppOnly > 0 ? <p className="text-xs text-muted-foreground">{t('email.me.in_app_only', { count: inAppOnly })}</p> : null}
      </fieldset>

      {refusal ? (
        <InlineMessage tone="danger" role="alert">
          <p>
            {refusal.key === 'mandatory_kind'
              ? t('email.error.mandatory_kind', { kind: refusal.kind ? t(`email.kind.${refusal.kind}`) : '' })
              : t('email.error.muted_unknown')}
          </p>
        </InlineMessage>
      ) : null}
      {failure ? <SaveFailureMessage failure={failure} /> : null}
      <div role="status">
        {saved ? (
          <InlineMessage tone="success">
            <p>{t('email.me.saved')}</p>
          </InlineMessage>
        ) : null}
      </div>
      <div>
        <Button type="submit" disabled={saving}>
          {saving ? t('email.me.saving') : t('email.me.save')}
        </Button>
      </div>
    </form>
  );
}
