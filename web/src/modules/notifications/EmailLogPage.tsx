import { MailIcon } from 'lucide-react';
import { type FormEvent, useCallback, useEffect, useRef, useState } from 'react';
import { Link, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, DeniedState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { appendUnique } from '@/lib/appendUnique';
import { usePermissions } from '@/lib/permissions';
import { EMAIL_MANAGE, type EmailLogEntry, type EmailSummary, type EmailSuppression, emailApi } from './emailApi';
import { ClearDialog, LogRow, MarkDialog, ResendDialog, SuppressedList } from './EmailLogParts';
import {
  EMAIL_PURPOSES,
  EMAIL_STATUSES,
  type EmailLogFilters,
  NO_LOG_FILTERS,
  type SendingKey,
  type SuppressedMember,
  isLogFiltered,
  logFilterRefusal,
  logFiltersFromSearch,
  sendingKeyOf,
  toLogQuery,
  validateLogFilters,
  withMemberSuppressions,
} from './emailLogModel';
import { NOTIFICATIONS_PATHS } from './paths';
import { useNotificationsTranslation } from './useNotificationsTranslation';

const PAGE_SIZE = 50;

type ListState =
  | { status: 'loading' }
  | { status: 'failed'; failure: ApiFailure }
  | { status: 'ready'; items: EmailLogEntry[]; nextCursor: string | null };

type Open =
  | { kind: 'resend'; entry: EmailLogEntry }
  | { kind: 'mark'; entry: EmailLogEntry }
  | { kind: 'clear'; member: SuppressedMember }
  | null;

/**
 * `/admin/email/log` — the company's mail log (T-0173 S4 on the S2 contract, spec 17 §3): the delivery state of each
 * mail in plain words (codes only: the server keeps no address, subject or reply text), "send again" once for a
 * FAILED or OUTCOME_UNKNOWN mail, the summary of the last 24 hours, and the members who get no mail (mark / clear).
 * Needs `alerts.email.manage`; without it nothing is asked.
 */
export function EmailLogPage() {
  const { t } = useNotificationsTranslation();
  const { can } = usePermissions();
  // `?status=FAILED` (the E10 notice) opens the log on that status; a new link while the page is open starts it again.
  const search = useLocationSearch();
  const initial = logFiltersFromSearch(search);
  return (
    <>
      <PageHeader title={t('email.log.title')} subtitle={t('email.log.subtitle')} />
      {can(EMAIL_MANAGE) ? <LoadedEmailLog key={initial.status} initial={initial} /> : <DeniedState />}
    </>
  );
}

function LoadedEmailLog({ initial }: { initial: EmailLogFilters }) {
  const { t } = useNotificationsTranslation();
  const client = useApiClient();
  const settings = useApiLoad(() => emailApi.getSettings(client), [client]);
  const sendingKey = settings.state.status === 'ready' ? sendingKeyOf(settings.state.data) : null;
  const summary = useApiLoad(() => emailApi.summary(client), [client]);
  const suppressions = useApiLoad(() => emailApi.suppressions(client), [client]);
  const [draft, setDraft] = useState<EmailLogFilters>(initial);
  const [applied, setApplied] = useState<EmailLogFilters>(initial);
  const [filterError, setFilterError] = useState<'after_to' | null>(null);
  const [list, setList] = useState<ListState>({ status: 'loading' });
  const [attempt, setAttempt] = useState(0);
  const [loadingMore, setLoadingMore] = useState(false);
  const [moreFailure, setMoreFailure] = useState<ApiFailure | null>(null);
  const [open, setOpen] = useState<Open>(null);
  const [done, setDone] = useState<'resent' | 'marked' | 'cleared' | null>(null);
  // A "load more" answer that comes back after the list was read again belongs to a list that is gone.
  const generation = useRef(0);

  useEffect(() => {
    let active = true;
    generation.current += 1;
    setList({ status: 'loading' });
    setLoadingMore(false);
    setMoreFailure(null);
    void callApi(() => emailApi.log(client, toLogQuery(applied, PAGE_SIZE))).then((outcome) => {
      if (!active) return;
      if (outcome.ok) {
        setList({ status: 'ready', items: outcome.data.items, nextCursor: outcome.data.page.next_cursor });
        return;
      }
      const dates = logFilterRefusal(outcome.failure);
      if (dates?.to) setFilterError(dates.to);
      setList({ status: 'failed', failure: outcome.failure });
    });
    return () => {
      active = false;
      generation.current += 1;
    };
  }, [client, applied, attempt]);

  const loadMore = useCallback(async () => {
    if (list.status !== 'ready' || !list.nextCursor) return;
    const cursor = list.nextCursor;
    const requestGeneration = generation.current;
    setLoadingMore(true);
    setMoreFailure(null);
    const outcome = await callApi(() => emailApi.log(client, toLogQuery(applied, PAGE_SIZE, cursor)));
    if (requestGeneration !== generation.current) return;
    setLoadingMore(false);
    if (!outcome.ok) {
      setMoreFailure(outcome.failure);
      return;
    }
    setList((prev) =>
      prev.status === 'ready' ? { status: 'ready', items: appendUnique(prev.items, outcome.data.items), nextCursor: outcome.data.page.next_cursor } : prev,
    );
  }, [client, applied, list]);

  function apply(event: FormEvent) {
    event.preventDefault();
    const errors = validateLogFilters(draft);
    setFilterError(errors.to ?? null);
    if (errors.to) return;
    setDone(null);
    setApplied({ ...draft });
  }

  function clear() {
    setDraft(NO_LOG_FILTERS);
    setFilterError(null);
    setApplied(NO_LOG_FILTERS);
  }

  /** After "send again" (or a refusal that says the log is out of date): the log and the summary are read again. */
  function rereadAll() {
    setAttempt((n) => n + 1);
    summary.reload();
  }

  // A 403 on the log hides the whole page: no counts, no filters.
  if (list.status === 'failed' && list.failure.kind === 'denied') return <ApiFailureState failure={list.failure} />;

  const suppressionItems: readonly EmailSuppression[] = suppressions.state.status === 'ready' ? suppressions.state.data.items : [];

  /** The member's rows changed (mark: his open rows; clear: none): shown at once, the summary read again. */
  function memberChanged(membershipId: string, his: EmailSuppression[]) {
    if (suppressions.state.status === 'ready') {
      suppressions.setData({ items: withMemberSuppressions(suppressions.state.data.items, membershipId, his) });
    } else suppressions.reload();
    summary.reload();
  }

  const filtered = isLogFiltered(applied);
  return (
    <div className="flex flex-col gap-6">
      {sendingKey ? <SendingState sendingKey={sendingKey} /> : null}
      {summary.state.status === 'ready' ? <SummaryLine summary={summary.state.data} /> : null}
      {summary.state.status === 'failed' ? <SaveFailureMessage failure={summary.state.failure} /> : null}

      <form
        noValidate
        onSubmit={apply}
        aria-label={t('email.log.filters')}
        className="grid gap-4 rounded-card border border-border bg-card p-4 sm:grid-cols-2 lg:grid-cols-5"
      >
        <Field label={t('email.log.filter_status')}>
          {(control) => (
            <Select {...control} value={draft.status} onChange={(event) => setDraft((d) => ({ ...d, status: event.target.value as EmailLogFilters['status'] }))}>
              <option value="">{t('email.log.filter_any')}</option>
              {EMAIL_STATUSES.map((status) => (
                <option key={status} value={status}>
                  {t(`email.log.status_${status}`)}
                </option>
              ))}
            </Select>
          )}
        </Field>
        <Field label={t('email.log.filter_purpose')}>
          {(control) => (
            <Select {...control} value={draft.purpose} onChange={(event) => setDraft((d) => ({ ...d, purpose: event.target.value as EmailLogFilters['purpose'] }))}>
              <option value="">{t('email.log.filter_any')}</option>
              {EMAIL_PURPOSES.map((purpose) => (
                <option key={purpose} value={purpose}>
                  {t(`email.log.purpose_${purpose}`)}
                </option>
              ))}
            </Select>
          )}
        </Field>
        <Field label={t('email.log.filter_from')}>
          {(control) => <Input {...control} type="date" dir="ltr" value={draft.from} onChange={(event) => setDraft((d) => ({ ...d, from: event.target.value }))} />}
        </Field>
        <Field label={t('email.log.filter_to')} error={filterError ? t(`email.error.${filterError}`) : undefined}>
          {(control) => <Input {...control} type="date" dir="ltr" value={draft.to} onChange={(event) => setDraft((d) => ({ ...d, to: event.target.value }))} />}
        </Field>
        <div className="flex flex-wrap items-end gap-2">
          <Button type="submit">{t('email.log.apply')}</Button>
          <Button type="button" variant="outline" onClick={clear}>
            {t('email.log.clear')}
          </Button>
        </div>
        <p className="text-xs text-muted-foreground sm:col-span-2 lg:col-span-5">{t('email.log.filter_days_hint')}</p>
      </form>

      <div role="status">
        {done ? (
          <InlineMessage tone="success">
            <p>{t(`email.log.done_${done}`)}</p>
          </InlineMessage>
        ) : null}
      </div>

      <section aria-labelledby="email-log-list" className="flex flex-col gap-3">
        <h2 id="email-log-list" className="text-base font-semibold">
          {t('email.log.list_title')}
        </h2>
        {list.status === 'loading' ? <LoadingState lines={8} /> : null}
        {list.status === 'failed' ? <ApiFailureState failure={list.failure} onRetry={() => setAttempt((n) => n + 1)} /> : null}
        {list.status === 'ready' && list.items.length === 0 ? (
          <EmptyState
            icon={MailIcon}
            headingLevel={3}
            title={t('email.log.empty_title')}
            description={filtered ? t('email.log.empty_filtered') : t('email.log.empty')}
            action={
              filtered ? (
                <Button variant="outline" onClick={clear}>
                  {t('email.log.clear')}
                </Button>
              ) : null
            }
          />
        ) : null}
        {list.status === 'ready' && list.items.length > 0 ? (
          <>
            <ul className="flex flex-col gap-3">
              {list.items.map((entry) => (
                <LogRow
                  key={entry.id}
                  entry={entry}
                  suppressions={suppressionItems}
                  sendingKey={sendingKey}
                  onResend={() => setOpen({ kind: 'resend', entry })}
                  onMark={() => setOpen({ kind: 'mark', entry })}
                />
              ))}
            </ul>
            {moreFailure ? <SaveFailureMessage failure={moreFailure} /> : null}
            {list.nextCursor ? (
              <div>
                <Button variant="outline" onClick={() => void loadMore()} disabled={loadingMore}>
                  {loadingMore ? t('email.log.loading_more') : t('email.log.load_more')}
                </Button>
              </div>
            ) : (
              <p className="text-sm text-muted-foreground">{t('email.log.end')}</p>
            )}
          </>
        ) : null}
      </section>

      <SuppressedList state={suppressions.state} onRetry={suppressions.reload} onClear={(member) => setOpen({ kind: 'clear', member })} />

      {open?.kind === 'resend' ? (
        <ResendDialog
          entry={open.entry}
          onClose={() => setOpen(null)}
          onDone={() => {
            setOpen(null);
            setDone('resent');
            rereadAll();
          }}
          onStale={() => {
            setOpen(null);
            rereadAll();
          }}
        />
      ) : null}
      {open?.kind === 'mark' ? (
        <MarkDialog
          entry={open.entry}
          onClose={() => setOpen(null)}
          onDone={(membershipId, his) => {
            setOpen(null);
            setDone('marked');
            memberChanged(membershipId, his);
          }}
        />
      ) : null}
      {open?.kind === 'clear' ? (
        <ClearDialog
          member={open.member}
          onClose={() => setOpen(null)}
          onDone={(membershipId) => {
            setOpen(null);
            setDone('cleared');
            memberChanged(membershipId, []);
          }}
          onStale={() => {
            setOpen(null);
            suppressions.reload();
            summary.reload();
          }}
        />
      ) : null}
    </div>
  );
}

/**
 * The company's sending state: paused after the mail server refused the sign-in (`transport_state` AUTH_FAILED, no
 * mail leaves until HR saves the settings again), sending switched off, or no server saved. Each links to the settings.
 */
function SendingState({ sendingKey: key }: { sendingKey: SendingKey }) {
  const { t } = useNotificationsTranslation();
  const tone = key === 'paused' ? 'danger' : key === 'unreachable' ? 'warning' : 'info';
  return (
    <InlineMessage tone={tone} role={key === 'paused' ? 'alert' : undefined}>
      <p className="font-medium">{t(`email.log.sending_${key}_title`)}</p>
      <p>{t(`email.log.sending_${key}`)}</p>
      <p className="mt-2">
        <Link href={NOTIFICATIONS_PATHS.email} className="font-medium underline underline-offset-4">
          {t('email.log.settings_link')}
        </Link>
      </p>
    </InlineMessage>
  );
}

/** «آخر 24 ساعة: …» and who gets no mail: two separate facts (a suppressed member may also have mail off). */
function SummaryLine({ summary }: { summary: EmailSummary }) {
  const { t } = useNotificationsTranslation();
  const day = summary.last_24h;
  return (
    <section aria-label={t('email.log.summary_title')} className="flex flex-col gap-1 rounded-card border border-border bg-card p-4 text-sm">
      <p className="font-medium">
        {t('email.log.summary_24h', { sent: day.sent, failed: day.failed, unknown: day.unknown })}
      </p>
      <p className="text-muted-foreground">{t('email.log.summary_members', { count: summary.members })}</p>
      <p className="text-muted-foreground">
        {summary.members_off === 0 ? t('email.log.summary_off_none') : t('email.log.summary_off', { count: summary.members_off })}
      </p>
      <p className="text-muted-foreground">
        {summary.suppressed === 0 ? t('email.log.summary_suppressed_none') : t('email.log.summary_suppressed', { count: summary.suppressed })}
      </p>
    </section>
  );
}
