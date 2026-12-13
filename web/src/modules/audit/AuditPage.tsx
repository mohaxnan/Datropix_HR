import { ScrollTextIcon } from 'lucide-react';
import { type FormEvent, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, Input, Select, focusRingClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { appendUnique } from '@/lib/appendUnique';
import { useDateFormatters } from '@/lib/date';
import { cn } from '@/lib/utils';
import { AuditEventDialog, actionLabel, actorLabel, recordLabel } from './AuditEventDialog';
import {
  type AuditEvent,
  type AuditFilters,
  KNOWN_ACTIONS,
  KNOWN_ENTITY_TYPES,
  defaultFilters,
  i18nKeyOf,
  isFiltered,
  toQuery,
  validateFilters,
} from './auditModel';
import { useAdminTranslation } from '@/lib/useAdminTranslation';
import { usePick } from '@/modules/approvals/approvalsUi';

const PAGE_SIZE = 50;

type ListState =
  | { status: 'loading' }
  | { status: 'failed'; failure: ApiFailure }
  | { status: 'ready'; items: AuditEvent[]; nextCursor: string | null };

/**
 * `/admin/audit` — the append-only audit log (ux/02-company-admin.md §5): filters actor / record type /
 * action / dates, newest first, cursor "load more", a detail dialog per event. No edit or delete anywhere.
 */
export function AuditPage() {
  const { t } = useAdminTranslation();
  const pick = usePick();
  const client = useApiClient();
  const formatters = useDateFormatters();
  const defaults = useMemo(() => defaultFilters(), []);
  const [draft, setDraft] = useState<AuditFilters>(defaults);
  const [applied, setApplied] = useState<AuditFilters>(defaults);
  const [filterErrors, setFilterErrors] = useState<Partial<Record<keyof AuditFilters, string>>>({});
  const [list, setList] = useState<ListState>({ status: 'loading' });
  const [attempt, setAttempt] = useState(0);
  const [loadingMore, setLoadingMore] = useState(false);
  const [moreFailure, setMoreFailure] = useState<ApiFailure | null>(null);
  const [open, setOpen] = useState<AuditEvent | null>(null);
  const firstNewRow = useRef<number | null>(null);
  const bodyRef = useRef<HTMLTableSectionElement>(null);
  // Bumped on every first-page load (filter change, clear, retry, unmount). A "load more" response that
  // comes back under an older generation belongs to a list that is gone and is dropped (QA #187 F1).
  const generation = useRef(0);

  useEffect(() => {
    let active = true;
    generation.current += 1;
    setList({ status: 'loading' });
    setLoadingMore(false);
    setMoreFailure(null);
    void callApi(() =>
      client.GET('/v1/audit/events', { params: { query: { ...toQuery(applied), limit: PAGE_SIZE } } }),
    ).then((outcome) => {
      if (!active) return;
      setList(
        outcome.ok
          ? { status: 'ready', items: outcome.data.items, nextCursor: outcome.data.page.next_cursor }
          : { status: 'failed', failure: outcome.failure },
      );
    });
    return () => {
      active = false;
      generation.current += 1;
    };
  }, [client, applied, attempt]);

  // After "load more", focus the first new row's button (ux/02 §5).
  useEffect(() => {
    if (firstNewRow.current === null || !bodyRef.current) return;
    bodyRef.current.querySelectorAll<HTMLElement>('tr button')[firstNewRow.current]?.focus();
    firstNewRow.current = null;
  });

  const loadMore = useCallback(async () => {
    if (list.status !== 'ready' || !list.nextCursor) return;
    const cursor = list.nextCursor;
    const requestGeneration = generation.current;
    setLoadingMore(true);
    setMoreFailure(null);
    const outcome = await callApi(() =>
      client.GET('/v1/audit/events', { params: { query: { ...toQuery(applied), limit: PAGE_SIZE, cursor } } }),
    );
    if (requestGeneration !== generation.current) return; // stale: the list was reloaded meanwhile
    setLoadingMore(false);
    if (!outcome.ok) {
      setMoreFailure(outcome.failure);
      return;
    }
    setList((prev) => {
      if (prev.status !== 'ready') return prev;
      firstNewRow.current = prev.items.length;
      return { status: 'ready', items: appendUnique(prev.items, outcome.data.items), nextCursor: outcome.data.page.next_cursor };
    });
  }, [client, applied, list]);

  function apply(event: FormEvent) {
    event.preventDefault();
    const errors = validateFilters(draft);
    setFilterErrors(errors);
    if (Object.keys(errors).length > 0) return;
    setApplied({ ...draft });
  }

  function clear() {
    setDraft(defaults);
    setFilterErrors({});
    setApplied(defaults);
  }

  // A 403 on the log hides the whole page (filters included): no data, no counts.
  if (list.status === 'failed' && list.failure.kind === 'denied') {
    return (
      <>
        <PageHeader title={t('audit.title')} />
        <ApiFailureState failure={list.failure} />
      </>
    );
  }

  const filtered = isFiltered(applied, defaults);

  return (
    <>
      <PageHeader title={t('audit.title')} subtitle={t('audit.subtitle')} />

      <form
        noValidate
        onSubmit={apply}
        aria-label={t('audit.filters')}
        className="mb-6 grid gap-4 rounded-card border border-border bg-card p-4 sm:grid-cols-2 lg:grid-cols-3"
      >
        <Field
          label={t('audit.filter.actor')}
          hint={t('audit.filter.actor_hint')}
          error={filterErrors.actor ? t(`audit.${filterErrors.actor}`) : undefined}
        >
          {(control) => (
            <Input
              {...control}
              dir="ltr"
              className="font-mono"
              spellCheck={false}
              autoComplete="off"
              value={draft.actor}
              onChange={(event) => setDraft((d) => ({ ...d, actor: event.target.value }))}
            />
          )}
        </Field>
        <Field label={t('audit.filter.entity')}>
          {(control) => (
            <Select
              {...control}
              value={draft.entityType}
              onChange={(event) => setDraft((d) => ({ ...d, entityType: event.target.value }))}
            >
              <option value="">{t('audit.filter.any')}</option>
              {KNOWN_ENTITY_TYPES.map((type) => (
                <option key={type} value={type}>
                  {t(`audit.entity.${type}`)}
                </option>
              ))}
            </Select>
          )}
        </Field>
        <Field label={t('audit.filter.action')}>
          {(control) => (
            <Select
              {...control}
              value={draft.action}
              onChange={(event) => setDraft((d) => ({ ...d, action: event.target.value }))}
            >
              <option value="">{t('audit.filter.any')}</option>
              {KNOWN_ACTIONS.map((action) => (
                <option key={action} value={action}>
                  {t(`audit.action.${i18nKeyOf(action)}`)}
                </option>
              ))}
            </Select>
          )}
        </Field>
        <Field label={t('audit.filter.from')}>
          {(control) => (
            <Input
              {...control}
              type="date"
              dir="ltr"
              value={draft.from}
              onChange={(event) => setDraft((d) => ({ ...d, from: event.target.value }))}
            />
          )}
        </Field>
        <Field label={t('audit.filter.to')} error={filterErrors.to ? t(`audit.${filterErrors.to}`) : undefined}>
          {(control) => (
            <Input
              {...control}
              type="date"
              dir="ltr"
              value={draft.to}
              onChange={(event) => setDraft((d) => ({ ...d, to: event.target.value }))}
            />
          )}
        </Field>
        <div className="flex flex-wrap items-end gap-2">
          <Button type="submit">{t('audit.apply')}</Button>
          <Button type="button" variant="outline" onClick={clear}>
            {t('audit.clear')}
          </Button>
        </div>
      </form>

      {list.status === 'loading' ? <LoadingState lines={10} /> : null}
      {list.status === 'failed' ? (
        <ApiFailureState failure={list.failure} onRetry={() => setAttempt((n) => n + 1)} />
      ) : null}
      {list.status === 'ready' && list.items.length === 0 ? (
        <EmptyState
          icon={ScrollTextIcon}
          title={t('audit.empty_title')}
          description={filtered ? t('audit.empty_filtered') : t('audit.empty')}
          action={
            filtered ? (
              <Button variant="outline" onClick={clear}>
                {t('audit.clear')}
              </Button>
            ) : null
          }
        />
      ) : null}
      {list.status === 'ready' && list.items.length > 0 ? (
        <div className="flex flex-col gap-4">
          <div
            className={cn('relative overflow-x-auto rounded-card border border-border', focusRingClasses)}
            role="region"
            aria-label={t('audit.caption')}
            tabIndex={0}
          >
            <table className="w-full text-sm">
              <caption className="sr-only">{t('audit.caption')}</caption>
              <thead className="bg-muted text-muted-foreground">
                <tr>
                  <th scope="col" className="px-4 py-3 text-start font-medium">
                    {t('audit.col.time')}
                  </th>
                  <th scope="col" className="px-4 py-3 text-start font-medium">
                    {t('audit.col.actor')}
                  </th>
                  <th scope="col" className="px-4 py-3 text-start font-medium">
                    {t('audit.col.action')}
                  </th>
                  <th scope="col" className="px-4 py-3 text-start font-medium">
                    {t('audit.col.record')}
                  </th>
                </tr>
              </thead>
              <tbody ref={bodyRef}>
                {list.items.map((event) => {
                  const time = formatters.instant(event.occurred_at);
                  const action = actionLabel(t, event.action);
                  return (
                    <tr key={event.id} className="border-t border-border hover:bg-accent">
                      <td className="px-4 py-3 whitespace-nowrap">
                        <button
                          type="button"
                          onClick={() => setOpen(event)}
                          className="rounded-input text-start font-medium text-primary underline-offset-4 outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background"
                        >
                          {/* Visible text starts the accessible name (WCAG 2.5.3); the action is added for SR users. */}
                          <time dateTime={event.occurred_at}>{time}</time>{' '}
                          <span className="sr-only">{t('audit.open', { action })}</span>
                        </button>
                      </td>
                      <td className="px-4 py-3">{actorLabel(t, event, pick)}</td>
                      <td className="px-4 py-3">{action}</td>
                      <td className="px-4 py-3">{recordLabel(t, event)}</td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
          {moreFailure ? <SaveFailureMessage failure={moreFailure} /> : null}
          {list.nextCursor ? (
            <div>
              <Button variant="outline" onClick={() => void loadMore()} disabled={loadingMore}>
                {loadingMore ? t('common.loadingMore') : t('audit.load_more')}
              </Button>
            </div>
          ) : (
            <p className="text-sm text-muted-foreground">{t('common.endOfList')}</p>
          )}
        </div>
      ) : null}

      <AuditEventDialog event={open} onClose={() => setOpen(null)} />
    </>
  );
}
