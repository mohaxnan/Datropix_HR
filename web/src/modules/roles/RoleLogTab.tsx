import type { Schemas } from '@datropix/api-client';
import { HistoryIcon } from 'lucide-react';
import { type FormEvent, Fragment, useCallback, useEffect, useRef, useState } from 'react';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { appendUnique } from '@/lib/appendUnique';
import { useDateFormatters } from '@/lib/date';
import { addDays, startOfDayInstant } from '@/modules/audit/auditModel';
import { ChangeList } from './RoleDialogs';
import { rolesApi } from './rolesApi';
import { type PermissionView, ROLE_LOG_ACTIONS, type RoleView, eventChanges, eventReason, keyOf, shortRef } from './rolesModel';
import { TableRegion, tdClasses, thClasses, usePersonLabel } from './rolesUi';
import { useRolesTranslation } from './useRolesTranslation';

type AuditEvent = Schemas['AuditEventView'];

type ListState =
  | { status: 'loading' }
  | { status: 'failed'; failure: ApiFailure }
  | { status: 'ready'; items: AuditEvent[]; nextCursor: string | null };

interface Filters {
  action: string;
  from: string;
  to: string;
}

const NO_FILTERS: Filters = { action: '', from: '', to: '' };

/** Label of an access audit action (unknown actions show as their code). */
export function useActionLabel() {
  const { t } = useRolesTranslation();
  return (action: string) => t(`log.action.${keyOf(action)}`, { defaultValue: action });
}

/**
 * Tab «السجل» (spec 06 §2.3): audit events of this role, newest first, with before/after as the same
 * grant / remove / reach lists as the save review. Assignment events are keyed by assignment id in the
 * audit log (`membership_role`), so they show on each user's page instead (gap noted in the card).
 */
export function RoleLogTab({ role, catalog }: { role: RoleView; catalog: ReadonlyMap<string, PermissionView> | null }) {
  const { t } = useRolesTranslation();
  const client = useApiClient();
  const [draft, setDraft] = useState<Filters>(NO_FILTERS);
  const [applied, setApplied] = useState<Filters>(NO_FILTERS);
  const [rangeError, setRangeError] = useState(false);
  const [list, setList] = useState<ListState>({ status: 'loading' });
  const [attempt, setAttempt] = useState(0);
  const [loadingMore, setLoadingMore] = useState(false);
  const [moreFailure, setMoreFailure] = useState<ApiFailure | null>(null);
  const generation = useRef(0);

  const query = useCallback(
    (filters: Filters) => ({
      ...(filters.action ? { action: filters.action } : {}),
      ...(filters.from ? { from: startOfDayInstant(filters.from) } : {}),
      ...(filters.to ? { to: startOfDayInstant(addDays(filters.to, 1)) } : {}),
    }),
    [],
  );

  useEffect(() => {
    let active = true;
    generation.current += 1;
    setList({ status: 'loading' });
    setMoreFailure(null);
    void callApi(() => rolesApi.roleLog(client, role.id, query(applied))).then((outcome) => {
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
  }, [client, role.id, applied, attempt, query]);

  async function loadMore() {
    if (list.status !== 'ready' || !list.nextCursor) return;
    const cursor = list.nextCursor;
    const requested = generation.current;
    setLoadingMore(true);
    setMoreFailure(null);
    const outcome = await callApi(() => rolesApi.roleLog(client, role.id, { ...query(applied), cursor }));
    if (requested !== generation.current) return;
    setLoadingMore(false);
    if (!outcome.ok) {
      setMoreFailure(outcome.failure);
      return;
    }
    setList((prev) =>
      prev.status === 'ready'
        ? { status: 'ready', items: appendUnique(prev.items, outcome.data.items), nextCursor: outcome.data.page.next_cursor }
        : prev,
    );
  }

  function apply(event: FormEvent) {
    event.preventDefault();
    const bad = !!draft.from && !!draft.to && draft.to < draft.from;
    setRangeError(bad);
    if (!bad) setApplied({ ...draft });
  }

  return (
    <div className="flex flex-col gap-4">
      <form noValidate onSubmit={apply} aria-label={t('log.caption')} className="grid gap-4 rounded-card border border-border bg-card p-4 sm:grid-cols-2 lg:grid-cols-4">
        <Field label={t('log.kind')}>
          {(control) => (
            <Select {...control} value={draft.action} onChange={(event) => setDraft((d) => ({ ...d, action: event.target.value }))}>
              <option value="">{t('log.kindAll')}</option>
              {ROLE_LOG_ACTIONS.map((action) => (
                <option key={action} value={action}>
                  {t(`log.action.${keyOf(action)}`)}
                </option>
              ))}
            </Select>
          )}
        </Field>
        <Field label={t('log.from')}>
          {(control) => (
            <Input {...control} type="date" dir="ltr" value={draft.from} onChange={(event) => setDraft((d) => ({ ...d, from: event.target.value }))} />
          )}
        </Field>
        <Field label={t('log.to')} error={rangeError ? t('log.toBeforeFrom') : undefined}>
          {(control) => (
            <Input {...control} type="date" dir="ltr" value={draft.to} onChange={(event) => setDraft((d) => ({ ...d, to: event.target.value }))} />
          )}
        </Field>
        <div className="flex items-end">
          <Button type="submit">{t('log.apply')}</Button>
        </div>
      </form>
      <InlineMessage>{t('log.assignmentsNote')}</InlineMessage>

      {list.status === 'loading' ? <LoadingState lines={5} /> : null}
      {list.status === 'failed' ? <ApiFailureState failure={list.failure} onRetry={() => setAttempt((n) => n + 1)} /> : null}
      {list.status === 'ready' && list.items.length === 0 ? <EmptyState icon={HistoryIcon} title={t('log.empty')} /> : null}
      {list.status === 'ready' && list.items.length > 0 ? (
        <>
          <EventTable events={list.items} catalog={catalog} caption={t('log.caption')} />
          {moreFailure ? <SaveFailureMessage failure={moreFailure} /> : null}
          {list.nextCursor ? (
            <div>
              <Button type="button" variant="outline" disabled={loadingMore} onClick={() => void loadMore()}>
                {loadingMore ? t('common.loadingMore') : t('common.loadMore')}
              </Button>
            </div>
          ) : null}
        </>
      ) : null}
    </div>
  );
}

/** Events as a table: when · who · what · reason · [details] (before/after). Shared with the user page. */
export function EventTable({
  events,
  catalog,
  caption,
}: {
  events: readonly AuditEvent[];
  catalog: ReadonlyMap<string, PermissionView> | null;
  caption: string;
}) {
  const { t } = useRolesTranslation();
  const formatters = useDateFormatters();
  const actionLabel = useActionLabel();
  const person = usePersonLabel();
  const [open, setOpen] = useState<string | null>(null);

  return (
    <TableRegion label={caption}>
      <table className="w-full text-sm">
        <caption className="sr-only">{caption}</caption>
        <thead className="bg-muted text-muted-foreground">
          <tr>
            <th scope="col" className={thClasses}>
              {t('log.colWhen')}
            </th>
            <th scope="col" className={thClasses}>
              {t('log.colWho')}
            </th>
            <th scope="col" className={thClasses}>
              {t('log.colWhat')}
            </th>
            <th scope="col" className={thClasses}>
              {t('log.colReason')}
            </th>
            <th scope="col" className={thClasses}>
              <span className="sr-only">{t('log.details')}</span>
            </th>
          </tr>
        </thead>
        <tbody>
          {events.map((event) => {
            const action = actionLabel(event.action);
            const changes = eventChanges(event.before, event.after);
            const reason = eventReason(event.after);
            const expanded = open === event.id;
            return (
              <Fragment key={event.id}>
                <tr className="border-t border-border">
                  <td className={`${tdClasses} whitespace-nowrap`}>
                    <time dateTime={event.occurred_at}>{formatters.instant(event.occurred_at)}</time>
                  </td>
                  <td className={tdClasses}>
                    {/* T-0140: the actor's employee record (name + number); a short reference only without one. */}
                    {event.actor_kind !== 'USER' || !event.actor_user_id
                      ? t('log.system')
                      : event.actor_employee
                        ? person(event.actor_employee)
                        : t('common.member', { ref: shortRef(event.actor_user_id) })}
                    {event.subject_employee ? (
                      <span className="block text-xs text-muted-foreground">{t('log.subject', { user: person(event.subject_employee) })}</span>
                    ) : null}
                  </td>
                  <td className={tdClasses}>{action}</td>
                  <td className={tdClasses}>{reason ?? <span className="text-muted-foreground">—</span>}</td>
                  <td className={tdClasses}>
                    <Button
                      type="button"
                      size="sm"
                      variant="ghost"
                      aria-expanded={expanded}
                      aria-controls={`event-${event.id}`}
                      aria-label={t('log.detailsOf', { action })}
                      onClick={() => setOpen(expanded ? null : event.id)}
                    >
                      {t('log.details')}
                    </Button>
                  </td>
                </tr>
                {expanded ? (
                  <tr id={`event-${event.id}`} className="bg-muted">
                    <td colSpan={5} className="px-4 py-3">
                      {changes ? <ChangeList changes={changes} catalog={catalog} /> : <p>{t('log.noDetails')}</p>}
                    </td>
                  </tr>
                ) : null}
              </Fragment>
            );
          })}
        </tbody>
      </table>
    </TableRegion>
  );
}
