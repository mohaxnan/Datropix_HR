import type { Schemas } from '@datropix/api-client';
import { type FormEvent, useEffect, useRef, useState } from 'react';
import { Link } from '@/app/router';
import { LeaveUnsaved } from '@/components/common/LeaveUnsaved';
import { ApiFailureState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { useAdminTranslation } from '@/lib/useAdminTranslation';

type CompanyProfile = Schemas['CompanyProfile'];
type NameField = 'display_name_ar' | 'display_name_en';

const NAME_MAX = 200;

/** Client-side check matching the contract (1–200 characters after trimming); the server re-checks. */
export function nameError(value: string): boolean {
  const length = value.trim().length;
  return length < 1 || length > NAME_MAX;
}

export function CompanyProfilePanel() {
  const { t } = useAdminTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const { state, reload, setData } = useApiLoad(() => client.GET('/v1/tenancy/company-profile'), [client]);
  const [editing, setEditing] = useState(false);
  const [saved, setSaved] = useState(false);
  const [typed, setTyped] = useState(false);
  // Leaving the form (save or cancel) puts focus back on "Edit", so keyboard users are not dropped to <body>.
  const editButton = useRef<HTMLButtonElement>(null);
  const returnFocus = useRef(false);
  useEffect(() => {
    if (!editing && returnFocus.current) {
      editButton.current?.focus();
      returnFocus.current = false;
    }
  }, [editing]);

  function closeForm() {
    returnFocus.current = true;
    setEditing(false);
  }

  if (state.status === 'loading') return <LoadingState lines={4} />;
  if (state.status === 'failed') return <ApiFailureState failure={state.failure} onRetry={reload} />;

  const profile = state.data;
  const mayEdit = can(PERMISSION.companyUpdate);

  return (
    <section aria-labelledby="company-profile-heading" className="flex flex-col gap-6">
      <LeaveUnsaved when={typed} />
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h2 id="company-profile-heading" className="text-lg font-semibold">
          {t('company.tab.profile')}
        </h2>
        {mayEdit && !editing ? (
          <Button
            ref={editButton}
            variant="outline"
            onClick={() => {
              setSaved(false);
              setEditing(true);
            }}
          >
            {t('company.edit')}
          </Button>
        ) : null}
      </div>

      {/* Live region stays mounted so the "saved" message is announced when it appears. */}
      <div role="status" aria-live="polite">
        {saved ? <InlineMessage tone="success">{t('common.saved')}</InlineMessage> : null}
      </div>
      {!mayEdit ? <InlineMessage>{t('company.readonly')}</InlineMessage> : null}

      {editing ? (
        <ProfileForm
          profile={profile}
          onTyped={setTyped}
          onCancel={closeForm}
          onSaved={(next) => {
            setData(next);
            setSaved(true);
            closeForm();
          }}
        />
      ) : (
        <dl className="grid gap-4 sm:grid-cols-2">
          <ProfileValue label={t('company.field.name_ar')} value={profile.display_name_ar} lang="ar" />
          <ProfileValue label={t('company.field.name_en')} value={profile.display_name_en} lang="en" />
        </dl>
      )}

      <p className="text-sm text-muted-foreground">
        {t('company.ops_moved')}{' '}
        <Link href="/admin/settings" className="font-medium text-primary underline underline-offset-4">
          {t('company.ops_link')}
        </Link>
      </p>
    </section>
  );
}

function ProfileValue({ label, value, lang }: { label: string; value: string | null; lang: 'ar' | 'en' }) {
  const { t } = useAdminTranslation();
  return (
    <div className="flex flex-col gap-1 rounded-card border border-border bg-card p-4">
      <dt className="text-sm text-muted-foreground">{label}</dt>
      <dd className="font-medium">
        {value ? (
          <bdi lang={lang} dir={lang === 'ar' ? 'rtl' : 'ltr'}>
            {value}
          </bdi>
        ) : (
          <span className="text-muted-foreground">{t('common.notSet')}</span>
        )}
      </dd>
    </div>
  );
}

function ProfileForm({
  profile,
  onTyped,
  onCancel,
  onSaved,
}: {
  profile: CompanyProfile;
  /** Something is typed here that is not saved. */
  onTyped: (typed: boolean) => void;
  onCancel: () => void;
  onSaved: (profile: CompanyProfile) => void;
}) {
  const { t } = useAdminTranslation();
  const client = useApiClient();
  const [values, setValues] = useState<Record<NameField, string>>({
    display_name_ar: profile.display_name_ar ?? '',
    display_name_en: profile.display_name_en ?? '',
  });
  const [errors, setErrors] = useState<Partial<Record<NameField, string>>>({});
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);

  const typed = values.display_name_ar !== (profile.display_name_ar ?? '') || values.display_name_en !== (profile.display_name_en ?? '');
  useEffect(() => {
    onTyped(typed);
    return () => onTyped(false);
  }, [typed, onTyped]);

  async function submit(event: FormEvent) {
    event.preventDefault();
    const local: Partial<Record<NameField, string>> = {};
    for (const field of ['display_name_ar', 'display_name_en'] as const) {
      if (nameError(values[field])) local[field] = t('company.name_length');
    }
    setErrors(local);
    setFailure(null);
    if (Object.keys(local).length > 0) return;

    setSaving(true);
    const outcome = await callApi(() =>
      client.PUT('/v1/tenancy/company-profile', {
        body: { display_name_ar: values.display_name_ar.trim(), display_name_en: values.display_name_en.trim() },
      }),
    );
    setSaving(false);
    if (outcome.ok) {
      onSaved(outcome.data);
      return;
    }
    const fieldErrors: Partial<Record<NameField, string>> = {};
    for (const detail of outcome.failure.details) {
      if (detail.field === 'display_name_ar' || detail.field === 'display_name_en') {
        fieldErrors[detail.field] = t('company.name_length');
      }
    }
    setErrors(fieldErrors);
    setFailure(outcome.failure);
  }

  return (
    <form noValidate onSubmit={submit} className="flex flex-col gap-4" aria-busy={saving}>
      {failure ? <SaveFailureMessage failure={failure} /> : null}
      <div className="grid gap-4 sm:grid-cols-2">
        {(['display_name_ar', 'display_name_en'] as const).map((field, index) => (
          <Field
            key={field}
            label={t(field === 'display_name_ar' ? 'company.field.name_ar' : 'company.field.name_en')}
            error={errors[field]}
            required
          >
            {(control) => (
              <Input
                {...control}
                // Opening the form moves focus into it (it replaces the values the user was on);
                // focus follows the user's own "Edit" action, so it is not a surprise jump.
                autoFocus={index === 0}
                dir={field === 'display_name_ar' ? 'rtl' : 'ltr'}
                lang={field === 'display_name_ar' ? 'ar' : 'en'}
                maxLength={NAME_MAX + 50}
                value={values[field]}
                onChange={(event) => setValues((prev) => ({ ...prev, [field]: event.target.value }))}
                autoComplete="organization"
              />
            )}
          </Field>
        ))}
      </div>
      <div className="flex flex-wrap gap-2">
        <Button type="submit" disabled={saving}>
          {saving ? t('common.saving') : t('common.save')}
        </Button>
        <Button type="button" variant="outline" onClick={onCancel} disabled={saving}>
          {t('common.cancel')}
        </Button>
      </div>
    </form>
  );
}
