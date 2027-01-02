import { intlLocaleTag } from '@datropix/i18n';
import { CircleAlertIcon, CircleCheckIcon, CircleDashedIcon, LockIcon, RefreshCwIcon, ScrollTextIcon, SendIcon } from 'lucide-react';
import { type FormEvent, type ReactNode, useState } from 'react';
import { currentLocale } from '@/app/i18n';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { LeaveUnsaved } from '@/components/common/LeaveUnsaved';
import { ApiFailureState, DeniedState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { EMAIL_MANAGE, type EmailSettings, type SmtpServer, type TransportState, emailApi } from './emailApi';
import {
  DIGEST_HOURS,
  EMAIL_PORTS,
  type EmailDraft,
  type EmailErrors,
  type ServerDraft,
  SMTP_SECURITIES,
  WEEK_DAYS,
  draftFromSettings,
  emailDraftDirty,
  emailServerErrors,
  hourLabel,
  parseEmailDraft,
  passwordState,
  weekDayLabel,
} from './emailModel';
import { NOTIFICATIONS_PATHS } from './paths';
import { useNotificationsTranslation } from './useNotificationsTranslation';

/**
 * `/admin/email` — the company's notice e-mail settings (T-0173 S4, spec 17 §2): on / off, its own SMTP server
 * (the password is write-only: «محفوظة» only), the kinds sent by e-mail, the digest hour and day, and a test mail
 * to the caller's own address. Needs `alerts.email.manage` for reading and saving (the server checks both).
 * The platform sender does not exist (`platform_sender_available` is false), so no choice is offered.
 */
export function EmailSettingsPage() {
  const { t } = useNotificationsTranslation();
  const { can } = usePermissions();
  return (
    <>
      <PageHeader
        title={t('email.settings.title')}
        subtitle={t('email.settings.subtitle')}
        actions={
          can(EMAIL_MANAGE) ? (
            <Button asChild variant="outline">
              <Link href={NOTIFICATIONS_PATHS.emailLog}>
                <ScrollTextIcon aria-hidden="true" />
                {t('email.settings.log_link')}
              </Link>
            </Button>
          ) : null
        }
      />
      {can(EMAIL_MANAGE) ? <LoadedEmailSettings /> : <DeniedState />}
    </>
  );
}

function LoadedEmailSettings() {
  const client = useApiClient();
  const { state, reload, setData } = useApiLoad(() => emailApi.getSettings(client), [client]);
  if (state.status === 'loading') return <LoadingState lines={8} />;
  if (state.status === 'failed') return <ApiFailureState failure={state.failure} onRetry={reload} />;
  return <EmailSettingsForm settings={state.data} onSettings={setData} />;
}

type TestNote =
  | { kind: 'queued' }
  | { kind: 'result'; state: TransportState }
  | { kind: 'refused'; key: 'test_rate' | 'test_no_server' }
  | { kind: 'failed'; failure: ApiFailure };

function EmailSettingsForm({ settings, onSettings }: { settings: EmailSettings; onSettings: (settings: EmailSettings) => void }) {
  const { t, i18n } = useNotificationsTranslation();
  const client = useApiClient();
  const localeTag = intlLocaleTag(currentLocale(i18n));
  const [draft, setDraft] = useState<EmailDraft>(() => draftFromSettings(settings));
  const [errors, setErrors] = useState<EmailErrors>({});
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [saving, setSaving] = useState(false);
  const [saved, setSaved] = useState<'saved' | 'saved_untested' | null>(null);
  const [test, setTest] = useState<TestNote | null>(null);
  const [busy, setBusy] = useState<'test' | 'refresh' | null>(null);
  const savedServer = settings.smtp;
  const dirty = emailDraftDirty(draft, settings);
  const error = (key: keyof EmailErrors) => (errors[key] ? t(`email.error.${errors[key]}`) : undefined);

  function changeServer(next: Partial<ServerDraft>) {
    setDraft((prev) => ({ ...prev, server: { ...prev.server, ...next } }));
    setSaved(null);
  }
  function change(next: Partial<EmailDraft>) {
    setDraft((prev) => ({ ...prev, ...next }));
    setSaved(null);
  }

  async function submit(event: FormEvent) {
    event.preventDefault();
    setFailure(null);
    setSaved(null);
    setTest(null);
    const parsed = parseEmailDraft(draft, settings);
    if (!parsed.ok) {
      setErrors(parsed.errors);
      return;
    }
    setErrors({});
    setSaving(true);
    const outcome = await callApi(() => emailApi.updateSettings(client, parsed.body));
    setSaving(false);
    if (!outcome.ok) {
      const fields = emailServerErrors(outcome.failure.details);
      if (fields) {
        setErrors(fields);
        // The server wants the password again: open its box.
        if (fields.password) setDraft((prev) => ({ ...prev, replacePassword: true }));
      }
      setFailure(outcome.failure);
      return;
    }
    const serverTouched = JSON.stringify({ ...draft.server, password: '' }) !== JSON.stringify(draftFromSettings(settings).server) || draft.server.password !== '';
    setDraft(draftFromSettings(outcome.data));
    onSettings(outcome.data);
    setSaved(outcome.data.smtp && serverTouched ? 'saved_untested' : 'saved');
  }

  async function sendTest() {
    setBusy('test');
    setTest(null);
    setSaved(null);
    const outcome = await callApi(() => emailApi.sendTest(client));
    setBusy(null);
    if (outcome.ok) setTest({ kind: 'queued' });
    else if (outcome.failure.code === 'RATE_LIMITED') setTest({ kind: 'refused', key: 'test_rate' });
    else if (outcome.failure.details.some(({ field, code }) => field === 'smtp' && code === 'NOT_CONFIGURED')) {
      setTest({ kind: 'refused', key: 'test_no_server' });
    } else setTest({ kind: 'failed', failure: outcome.failure });
  }

  /** The worker writes the result into `transport_state`: read the settings again to show it. */
  async function refresh() {
    setBusy('refresh');
    const outcome = await callApi(() => emailApi.getSettings(client));
    setBusy(null);
    if (!outcome.ok) {
      setTest({ kind: 'failed', failure: outcome.failure });
      return;
    }
    onSettings(outcome.data);
    // What is typed and not saved stays.
    if (!dirty) setDraft(draftFromSettings(outcome.data));
    setTest({ kind: 'result', state: outcome.data.smtp?.transport_state ?? 'UNTESTED' });
  }

  const disabled = saving;
  return (
    <form noValidate onSubmit={(event) => void submit(event)} className="flex max-w-3xl flex-col gap-8">
      <section aria-labelledby="email-enabled" className="flex flex-col gap-2">
        <div className="flex items-start gap-3">
          <input
            id="email-enabled-switch"
            type="checkbox"
            role="switch"
            checked={draft.enabled}
            disabled={disabled}
            aria-describedby="email-enabled-hint"
            onChange={(event) => change({ enabled: event.target.checked })}
            className="mt-0.5 size-5 shrink-0 accent-primary"
          />
          <div className="flex flex-col gap-0.5">
            <label id="email-enabled" htmlFor="email-enabled-switch" className="text-sm font-medium">
              {t('email.settings.enabled')}
            </label>
            <p id="email-enabled-hint" className="text-xs text-muted-foreground">
              {t('email.settings.enabled_hint')}
            </p>
          </div>
        </div>
        {draft.enabled && savedServer?.transport_state !== 'OK' ? (
          <InlineMessage tone="warning">
            <p>{t('email.settings.enable_untested')}</p>
          </InlineMessage>
        ) : null}
      </section>

      <fieldset className="flex flex-col gap-4">
        <legend className="mb-1 text-base font-semibold">{t('email.settings.server_title')}</legend>
        {savedServer ? <StateLine server={savedServer} /> : (
          <InlineMessage tone="info">
            <p>{t('email.settings.empty')}</p>
          </InlineMessage>
        )}
        <p className="text-xs text-muted-foreground">{t('email.settings.server_hint')}</p>
        {errors.server ? (
          <p role="alert" className="text-sm font-medium text-danger-fg">
            {error('server')}
          </p>
        ) : null}
        <div className="grid gap-4 sm:grid-cols-2">
          <Field label={t('email.settings.host')} hint={t('email.settings.host_hint')} error={error('host')} required className="sm:col-span-2">
            {(control) => (
              <Input
                {...control}
                dir="ltr"
                autoComplete="off"
                spellCheck={false}
                value={draft.server.host}
                disabled={disabled}
                onChange={(event) => changeServer({ host: event.target.value })}
              />
            )}
          </Field>
          <Field label={t('email.settings.port')} error={error('port')} required>
            {(control) => (
              <Select {...control} value={draft.server.port} disabled={disabled} onChange={(event) => changeServer({ port: event.target.value })}>
                {EMAIL_PORTS.map((port) => (
                  <option key={port} value={String(port)}>
                    {port === 587 ? t('email.settings.port_recommended', { port }) : t('email.settings.port_plain', { port })}
                  </option>
                ))}
              </Select>
            )}
          </Field>
          <Field label={t('email.settings.security')} hint={t('email.settings.security_hint')} error={error('security')} required>
            {(control) => (
              <Select
                {...control}
                value={draft.server.security}
                disabled={disabled}
                onChange={(event) => changeServer({ security: event.target.value as ServerDraft['security'] })}
              >
                {SMTP_SECURITIES.map((security) => (
                  <option key={security} value={security}>
                    {t(`email.settings.security_${security}`)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
          <Field label={t('email.settings.username')} hint={t('email.settings.username_hint')} error={error('username')}>
            {(control) => (
              <Input
                {...control}
                dir="ltr"
                autoComplete="off"
                spellCheck={false}
                value={draft.server.username}
                disabled={disabled}
                onChange={(event) => changeServer({ username: event.target.value })}
              />
            )}
          </Field>
          <PasswordField draft={draft} saved={savedServer} error={error('password')} disabled={disabled} onDraft={change} onServer={changeServer} />
          <Field label={t('email.settings.from_address')} hint={t('email.settings.from_address_hint')} error={error('from_address')} required className="sm:col-span-2">
            {(control) => (
              <Input
                {...control}
                dir="ltr"
                inputMode="email"
                autoComplete="off"
                spellCheck={false}
                value={draft.server.from_address}
                disabled={disabled}
                onChange={(event) => changeServer({ from_address: event.target.value })}
              />
            )}
          </Field>
          <Field label={t('email.settings.from_name_ar')} error={error('from_name_ar')}>
            {(control) => (
              <Input {...control} dir="rtl" lang="ar" value={draft.server.from_name_ar} disabled={disabled} onChange={(event) => changeServer({ from_name_ar: event.target.value })} />
            )}
          </Field>
          <Field label={t('email.settings.from_name_en')} error={error('from_name_en')}>
            {(control) => (
              <Input {...control} dir="ltr" lang="en" value={draft.server.from_name_en} disabled={disabled} onChange={(event) => changeServer({ from_name_en: event.target.value })} />
            )}
          </Field>
          <Field label={t('email.settings.reply_to')} hint={t('email.settings.reply_to_hint')} error={error('reply_to')} className="sm:col-span-2">
            {(control) => (
              <Input
                {...control}
                dir="ltr"
                inputMode="email"
                autoComplete="off"
                spellCheck={false}
                value={draft.server.reply_to}
                disabled={disabled}
                onChange={(event) => changeServer({ reply_to: event.target.value })}
              />
            )}
          </Field>
        </div>
      </fieldset>

      <fieldset className="flex flex-col gap-3">
        <legend className="mb-1 text-base font-semibold">{t('email.settings.kinds_title')}</legend>
        <p className="text-xs text-muted-foreground">{t('email.settings.kinds_hint')}</p>
        {errors.kinds ? (
          <p role="alert" className="text-sm font-medium text-danger-fg">
            {error('kinds')}
          </p>
        ) : null}
        <ul className="flex flex-col gap-2">
          {settings.kinds.map(({ kind, mandatory }) => {
            const id = `email-kind-${kind}`;
            return (
              <li key={kind} className="flex flex-wrap items-center gap-x-3 gap-y-1">
                <input
                  id={id}
                  type="checkbox"
                  checked={draft.kinds[kind] ?? false}
                  disabled={disabled}
                  aria-describedby={mandatory ? 'email-kind-mandatory-hint' : undefined}
                  onChange={(event) => change({ kinds: { ...draft.kinds, [kind]: event.target.checked } })}
                  className="size-5 shrink-0 accent-primary"
                />
                <label htmlFor={id} className="text-sm">
                  {t(`email.kind.${kind}`)}
                </label>
                {mandatory ? (
                  <span className="inline-flex items-center gap-1 rounded-input border border-border px-2 py-0.5 text-xs text-muted-foreground">
                    <LockIcon aria-hidden="true" className="size-3" />
                    {t('email.kind.mandatory')}
                  </span>
                ) : null}
              </li>
            );
          })}
        </ul>
        <p id="email-kind-mandatory-hint" className="text-xs text-muted-foreground">
          {t('email.kind.mandatory_hint')}
        </p>
      </fieldset>

      <fieldset className="flex flex-col gap-3">
        <legend className="mb-1 text-base font-semibold">{t('email.settings.digest_title')}</legend>
        <p className="text-xs text-muted-foreground">{t('email.settings.digest_hint')}</p>
        <div className="grid gap-4 sm:grid-cols-2">
          <Field label={t('email.settings.digest_hour')} error={error('digest_hour')}>
            {(control) => (
              <Select {...control} value={draft.digestHour} disabled={disabled} onChange={(event) => change({ digestHour: event.target.value })}>
                {DIGEST_HOURS.map((hour) => (
                  <option key={hour} value={String(hour)}>
                    {hourLabel(hour, localeTag)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
          <Field label={t('email.settings.weekly_day')} error={error('weekly_day')}>
            {(control) => (
              <Select {...control} value={draft.weeklyDay} disabled={disabled} onChange={(event) => change({ weeklyDay: event.target.value })}>
                {WEEK_DAYS.map((day) => (
                  <option key={day} value={String(day)}>
                    {weekDayLabel(day, localeTag)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
        </div>
      </fieldset>

      {errors.transport ? (
        <p role="alert" className="text-sm font-medium text-danger-fg">
          {error('transport')}
        </p>
      ) : null}
      {failure ? <SaveFailureMessage failure={failure} /> : null}
      <div role="status">
        {saved ? (
          <InlineMessage tone="success">
            <p>{t(`email.settings.${saved}`)}</p>
          </InlineMessage>
        ) : null}
      </div>
      <LeaveUnsaved when={dirty} />
      <div className="flex flex-wrap gap-2">
        <Button type="submit" disabled={saving}>
          {saving ? t('email.settings.saving') : t('email.settings.save')}
        </Button>
        {dirty ? (
          <Button
            type="button"
            variant="outline"
            disabled={saving}
            onClick={() => {
              setDraft(draftFromSettings(settings));
              setErrors({});
              setFailure(null);
            }}
          >
            {t('email.settings.reset')}
          </Button>
        ) : null}
      </div>

      <section aria-label={t('email.settings.test')} className="flex flex-col gap-3 border-t border-border pt-6">
        {!savedServer ? (
          <p className="text-sm text-muted-foreground">{t('email.settings.test_need_server')}</p>
        ) : dirty ? (
          <p className="text-sm text-muted-foreground">{t('email.settings.test_save_first')}</p>
        ) : (
          <div>
            <Button type="button" variant="outline" disabled={busy !== null} onClick={() => void sendTest()}>
              <SendIcon aria-hidden="true" />
              {busy === 'test' ? t('email.settings.testing') : t('email.settings.test')}
            </Button>
          </div>
        )}
        <TestResult note={test} busy={busy === 'refresh'} onRefresh={() => void refresh()} />
      </section>
    </form>
  );
}

const STATE_ICONS: Record<TransportState, typeof CircleCheckIcon> = {
  UNTESTED: CircleDashedIcon,
  OK: CircleCheckIcon,
  AUTH_FAILED: CircleAlertIcon,
  UNREACHABLE: CircleAlertIcon,
};

/** «الحالة: ● يعمل · آخر تجربة ناجحة …» — text and icon, never colour alone. */
function StateLine({ server }: { server: SmtpServer }) {
  const { t } = useNotificationsTranslation();
  const dates = useDateFormatters();
  const state = server.transport_state;
  const Icon = STATE_ICONS[state];
  const tone = state === 'OK' ? 'text-success-fg' : state === 'UNTESTED' ? 'text-muted-foreground' : 'text-danger-fg';
  return (
    <div className="flex flex-col gap-1">
      <p className="flex flex-wrap items-center gap-x-2 gap-y-1 text-sm">
        <span className="font-medium">{t('email.settings.state')}:</span>
        <span className={cn('inline-flex items-center gap-1 font-medium', tone)}>
          <Icon aria-hidden="true" className="size-4" />
          {t(`email.settings.state_${state}`)}
        </span>
        {server.verified_at ? (
          <span className="text-muted-foreground">· {t('email.settings.verified_at', { date: dates.instant(server.verified_at) })}</span>
        ) : null}
      </p>
      {state === 'AUTH_FAILED' || state === 'UNREACHABLE' ? (
        <p className="text-xs text-muted-foreground">{t(`email.settings.state_${state}_help`)}</p>
      ) : null}
    </div>
  );
}

/**
 * The password never shows a value (E8). A saved one reads «محفوظة» with a button to replace it; when host, port,
 * security or user name changed, the box is open and required BEFORE saving (the server answers `smtp.password`
 * REQUIRED otherwise: a stored password never follows the server elsewhere).
 */
function PasswordField({
  draft,
  saved,
  error,
  disabled,
  onDraft,
  onServer,
}: {
  draft: EmailDraft;
  saved: SmtpServer | null;
  error: string | undefined;
  disabled: boolean;
  onDraft: (next: Partial<EmailDraft>) => void;
  onServer: (next: Partial<ServerDraft>) => void;
}) {
  const { t } = useNotificationsTranslation();
  const state = passwordState(draft.server, saved);
  if (state === 'dropped') {
    return (
      <PasswordNote>
        <p className="text-sm text-muted-foreground">{t('email.settings.password_dropped')}</p>
      </PasswordNote>
    );
  }
  if (state === 'keep' && !draft.replacePassword) {
    return (
      <PasswordNote>
        <p className="flex items-center gap-1 text-sm">
          <LockIcon aria-hidden="true" className="size-4" />
          {t('email.settings.password_saved')}
        </p>
        <div>
          <Button type="button" variant="outline" size="sm" disabled={disabled} onClick={() => onDraft({ replacePassword: true })}>
            {t('email.settings.password_change')}
          </Button>
        </div>
      </PasswordNote>
    );
  }
  const hint = state === 'keep' ? t('email.settings.password_keep_hint') : state === 'none' && draft.server.username.trim() !== '' ? t('email.settings.password_none') : undefined;
  return (
    <div className="flex flex-col gap-2">
      {state === 'again' ? (
        <InlineMessage tone="warning">
          <p>{t('email.settings.password_again')}</p>
        </InlineMessage>
      ) : null}
      <Field label={t('email.settings.password')} hint={hint} error={error} required={state === 'again'}>
        {(control) => (
          <Input
            {...control}
            type="password"
            dir="ltr"
            autoComplete="new-password"
            value={draft.server.password}
            disabled={disabled}
            onChange={(event) => onServer({ password: event.target.value })}
          />
        )}
      </Field>
      {state === 'keep' ? (
        <div>
          <Button
            type="button"
            variant="ghost"
            size="sm"
            disabled={disabled}
            onClick={() => {
              onServer({ password: '' });
              onDraft({ replacePassword: false });
            }}
          >
            {t('email.settings.password_keep')}
          </Button>
        </div>
      ) : null}
    </div>
  );
}

function PasswordNote({ children }: { children: ReactNode }) {
  const { t } = useNotificationsTranslation();
  return (
    <div className="flex flex-col gap-1.5">
      <p className="text-sm font-medium">{t('email.settings.password')}</p>
      {children}
    </div>
  );
}

function TestResult({ note, busy, onRefresh }: { note: TestNote | null; busy: boolean; onRefresh: () => void }) {
  const { t } = useNotificationsTranslation();
  if (!note) return <div role="status" />;
  if (note.kind === 'failed') return <SaveFailureMessage failure={note.failure} />;
  if (note.kind === 'refused') {
    return (
      <InlineMessage tone="danger" role="alert">
        <p>{t(`email.error.${note.key}`)}</p>
      </InlineMessage>
    );
  }
  const refresh = (
    <div>
      <Button type="button" variant="outline" size="sm" disabled={busy} onClick={onRefresh}>
        <RefreshCwIcon aria-hidden="true" />
        {busy ? t('email.settings.refreshing') : t('email.settings.refresh')}
      </Button>
    </div>
  );
  if (note.kind === 'queued') {
    return (
      <div className="flex flex-col gap-2">
        <InlineMessage tone="info" role="status">
          <p>{t('email.settings.test_queued')}</p>
        </InlineMessage>
        {refresh}
      </div>
    );
  }
  if (note.state === 'OK') {
    return (
      <InlineMessage tone="success" role="status">
        <p>{t('email.settings.test_ok')}</p>
      </InlineMessage>
    );
  }
  if (note.state === 'UNTESTED') {
    return (
      <div className="flex flex-col gap-2">
        <InlineMessage tone="info" role="status">
          <p>{t('email.settings.test_waiting')}</p>
        </InlineMessage>
        {refresh}
      </div>
    );
  }
  return (
    <InlineMessage tone="danger" role="alert">
      <p>{t('email.settings.test_failed', { reason: t(`email.settings.state_${note.state}`) })}</p>
    </InlineMessage>
  );
}
