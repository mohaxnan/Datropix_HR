import { ArrowRightIcon, EllipsisVerticalIcon, InfoIcon, ListFilterIcon, MailIcon, SearchIcon, XIcon } from 'lucide-react';
import { type FormEvent, useEffect, useRef, useState } from 'react';
import { Link, navigate } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { InlineMessage, Input, focusRingClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { PEOPLE_PATHS } from '../paths';
import { Ltr, NotSet, tdClasses, thClasses } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { ActionDialog } from './ActionDialog';
import { FilterDrawer } from './FilterDrawer';
import { InviteDialog } from './InviteDialog';
import { type BulkOutcome, invitationsApi } from './invitationsApi';
import {
  type InvitationCounts,
  type InvitationFilters,
  type InvitationRow,
  NO_FILTERS,
  STATES,
  STATE_COUNT,
  canCancel,
  canChoose,
  canResend,
  filtersFromUrl,
  filtersToUrl,
  offersSend,
  panelCount,
  totalOf,
} from './invitationsModel';
import { Details, type Done, OutcomeMessage, StateBadge, useRowName } from './invitationUi';

type Asking = { kind: 'invite'; people: readonly InvitationRow[] | null } | { kind: 'resend' | 'cancel'; rows: readonly InvitationRow[] } | null;

const NOBODY: ReadonlyMap<string, InvitationRow> = new Map();
const linkClasses = 'rounded-input text-primary underline-offset-4 outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring';

/** `/people/invitations` — who was invited to sign in and where that stands: counts, search, filters, send, send again, cancel. */
export function InvitationsPage() {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const nameOf = useRowName();
  const rights = { members: can(PERMISSION.roleAssign), drafts: can(PERMISSION.employeeWrite) };
  const mayAct = rights.members || rights.drafts;

  const [filters, setFilters] = useState(() => filtersFromUrl(window.location.search));
  const [searchText, setSearchText] = useState(filters.q);
  const [filtering, setFiltering] = useState(false);
  const { state, reload, setData } = useApiLoad(() => invitationsApi.list(client, filters), [client, filters]);
  const counts = useApiLoad(() => invitationsApi.counts(client, filters), [client, filters.org_unit_id, filters.work_location_id]);
  /** The counts shown before stay while new ones load. */
  const [lastCounts, setLastCounts] = useState<InvitationCounts | null>(null);
  const shownCounts = counts.state.status === 'ready' ? counts.state.data : counts.state.status === 'failed' ? null : lastCounts;
  if (shownCounts !== lastCounts) setLastCounts(shownCounts);

  const [chosen, setChosen] = useState(NOBODY);
  const [asking, setAsking] = useState<Asking>(null);
  const [done, setDone] = useState<Done | null>(null);
  const doneRef = useRef<HTMLDivElement>(null);
  const [loadingMore, setLoadingMore] = useState(false);
  const [moreFailure, setMoreFailure] = useState<ApiFailure | null>(null);

  useEffect(() => {
    if (done) doneRef.current?.focus();
  }, [done]);

  function apply(next: InvitationFilters) {
    setFilters(next);
    setSearchText(next.q);
    setChosen(NOBODY);
    setMoreFailure(null);
    navigate(`${PEOPLE_PATHS.invitations}${filtersToUrl(next)}`, { replace: true });
  }
  function onSearch(event: FormEvent) {
    event.preventDefault();
    apply({ ...filters, q: searchText.trim() });
  }

  async function loadMore() {
    if (state.status !== 'ready' || !state.data.next) return;
    const { items, next } = state.data;
    setLoadingMore(true);
    setMoreFailure(null);
    const more = await callApi(() => invitationsApi.list(client, filters, next));
    setLoadingMore(false);
    if (!more.ok) setMoreFailure(more.failure);
    else setData({ ...more.data, items: [...items, ...more.data.items.filter((row) => !items.some((one) => one.id === row.id))] });
  }

  function finished(kind: Done['kind'], outcome: BulkOutcome, rows: readonly InvitationRow[]) {
    setAsking(null);
    setChosen(NOBODY);
    setDone({ kind, outcome, names: new Map(rows.map((row) => [row.id, nameOf(row)])) });
    reload();
    counts.reload();
  }

  const rows = state.status === 'ready' ? state.data.items : [];
  const choosable = rows.filter((row) => canChoose(row, rights));
  const picked = [...chosen.values()];
  const toSend = picked.filter((row) => offersSend(row, rights));
  const toResend = picked.filter((row) => canResend(row, rights));
  const toCancel = picked.filter((row) => canCancel(row, rights));
  const allChosen = choosable.length > 0 && choosable.every((row) => chosen.has(row.id));

  function choose(which: readonly InvitationRow[], on: boolean) {
    setChosen((now) => {
      const next = new Map(now);
      for (const row of which) {
        if (on) next.set(row.id, row);
        else next.delete(row.id);
      }
      return next;
    });
  }

  const filterCount = panelCount(filters);
  const filtered = filterCount > 0 || filters.q !== '';

  return (
    <>
      <Link href={PEOPLE_PATHS.employees} className={cn(linkClasses, 'mb-4 inline-flex items-center gap-1 text-sm')}>
        <ArrowRightIcon className="size-4 ltr:rotate-180" aria-hidden="true" />
        {t('draft.list.back')}
      </Link>
      <PageHeader title={t('invitations.title')} subtitle={t('invitations.subtitle')} />

      {state.status === 'failed' && state.failure.kind === 'denied' ? (
        <ApiFailureState failure={state.failure} />
      ) : (
        <>
          <section aria-labelledby="invitations-counts" className="mb-6 flex flex-col gap-4 rounded-card border border-border bg-card p-4 sm:p-6">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <h2 id="invitations-counts" className="text-lg font-semibold">
                {t('invitations.countsTitle')}
              </h2>
              {rights.members ? (
                <Button type="button" variant="outline" onClick={() => setAsking({ kind: 'invite', people: null })}>
                  {t('invitations.inviteAction')}
                </Button>
              ) : null}
            </div>
            <Counters state={filters.state} counts={shownCounts} failed={counts.state.status === 'failed'} onRetry={counts.reload} onPress={(next) => apply({ ...filters, state: next })} />
            {shownCounts?.limited || (state.status === 'ready' && state.data.limited) ? (
              <p className="flex items-center gap-1.5 text-sm text-muted-foreground">
                <InfoIcon className="size-4 shrink-0" aria-hidden="true" />
                {t('list.limited')}
              </p>
            ) : null}
          </section>

          {!mayAct ? <p className="mb-4 text-sm text-muted-foreground">{t('invitations.readOnly')}</p> : null}
          {done ? <OutcomeMessage ref={doneRef} done={done} onDismiss={() => setDone(null)} /> : null}

          {mayAct ? (
            <div role="group" aria-label={t('invitations.chosenGroup')} className="mb-3 flex flex-wrap items-center justify-end gap-2">
              {picked.length > 0 ? (
                <>
                  <span className="text-sm" aria-live="polite">
                    {t('invitations.chosen', { count: picked.length })}
                  </span>
                  <Button type="button" variant="ghost" size="sm" onClick={() => setChosen(NOBODY)}>
                    {t('invitations.clearChosen')}
                  </Button>
                </>
              ) : null}
              {toSend.length > 0 ? (
                <Button type="button" variant="outline" size="sm" onClick={() => setAsking({ kind: 'invite', people: toSend })}>
                  {t('invitations.sendChosen', { n: toSend.length })}
                </Button>
              ) : null}
              {toCancel.length > 0 ? (
                <Button type="button" variant="outline" size="sm" onClick={() => setAsking({ kind: 'cancel', rows: toCancel })}>
                  {t('invitations.cancelChosen', { n: toCancel.length })}
                </Button>
              ) : null}
              <Button type="button" variant="ghost" size="sm" disabled={toResend.length === 0} onClick={() => setAsking({ kind: 'resend', rows: toResend })}>
                {t('invitations.resendChosen', { n: toResend.length })}
              </Button>
            </div>
          ) : null}

          <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
            <form role="search" onSubmit={onSearch} className="flex w-full max-w-md items-center gap-2">
              <Input
                type="search"
                aria-label={t('list.search')}
                placeholder={t('invitations.searchPlaceholder')}
                value={searchText}
                onChange={(event) => setSearchText(event.target.value)}
              />
              <Button type="submit" variant="outline" size="icon" aria-label={t('list.search')}>
                <SearchIcon aria-hidden="true" />
              </Button>
            </form>
            <div className="flex items-center gap-2">
              {filtered ? (
                <Button type="button" variant="ghost" size="sm" onClick={() => apply(NO_FILTERS)}>
                  <XIcon aria-hidden="true" />
                  {t('list.clear')}
                </Button>
              ) : null}
              <Button type="button" variant="outline" aria-haspopup="dialog" onClick={() => setFiltering(true)}>
                <ListFilterIcon aria-hidden="true" />
                {filterCount > 0 ? t('invitations.filter.active', { n: filterCount }) : t('invitations.filter.open')}
              </Button>
            </div>
          </div>

          {state.status === 'loading' ? (
            <LoadingState lines={6} />
          ) : state.status === 'failed' ? (
            <ApiFailureState failure={state.failure} onRetry={reload} />
          ) : rows.length === 0 ? (
            <EmptyState
              icon={filtered ? SearchIcon : MailIcon}
              title={t(filtered ? 'list.noResultsTitle' : 'invitations.emptyTitle')}
              description={filters.state && !filters.q && filterCount === 1 ? t(`invitations.none.${filters.state}`) : t(filtered ? 'list.noResults' : 'invitations.empty')}
            />
          ) : (
            <>
              <div role="region" aria-label={t('invitations.title')} tabIndex={0} className={cn('overflow-x-auto rounded-card border border-border', focusRingClasses)}>
                <table className="w-full text-sm">
                  <caption className="sr-only">{t('invitations.title')}</caption>
                  <thead className="bg-muted text-muted-foreground">
                    <tr>
                      {mayAct ? (
                        <th scope="col" className={cn(thClasses, 'w-10')}>
                          <input
                            type="checkbox"
                            className="size-4 accent-primary"
                            aria-label={t('invitations.chooseAll')}
                            disabled={choosable.length === 0}
                            checked={allChosen}
                            ref={(box) => {
                              if (box) box.indeterminate = !allChosen && choosable.some((row) => chosen.has(row.id));
                            }}
                            onChange={(event) => choose(choosable, event.target.checked)}
                          />
                        </th>
                      ) : null}
                      <th scope="col" className={thClasses}>{t('invitations.col.name')}</th>
                      <th scope="col" className={thClasses}>{t('invitations.col.state')}</th>
                      <th scope="col" className={thClasses}>{t('invitations.col.details')}</th>
                      <th scope="col" className={thClasses}>{t('invitations.col.email')}</th>
                      {mayAct ? <th scope="col" className={thClasses}>{t('invitations.col.action')}</th> : null}
                    </tr>
                  </thead>
                  <tbody>
                    {rows.map((row) => {
                      const name = nameOf(row);
                      return (
                        <tr key={row.id} className={cn('border-t border-border', chosen.has(row.id) && 'bg-muted')}>
                          {mayAct ? (
                            <td className={tdClasses}>
                              <input
                                type="checkbox"
                                className="size-4 accent-primary"
                                aria-label={t('invitations.choose', { name })}
                                disabled={!canChoose(row, rights)}
                                checked={chosen.has(row.id)}
                                onChange={(event) => choose([row], event.target.checked)}
                              />
                            </td>
                          ) : null}
                          <th scope="row" className={cn(thClasses, 'min-w-48')}>
                            <span className="flex items-center gap-3">
                              <span aria-hidden="true" className="flex size-9 shrink-0 items-center justify-center rounded-full bg-muted text-muted-foreground">
                                {[...name][0]}
                              </span>
                              <span>
                                <Link href={row.subject === 'EMPLOYEE' ? PEOPLE_PATHS.employee(row.id) : PEOPLE_PATHS.draft(row.id)} className={linkClasses}>
                                  {name}
                                </Link>
                                {row.employee_code ? (
                                  <span className="block text-xs font-normal text-muted-foreground">
                                    <Ltr>{row.employee_code}</Ltr>
                                  </span>
                                ) : null}
                              </span>
                            </span>
                          </th>
                          <td className={tdClasses}>
                            <StateBadge state={row.state} />
                          </td>
                          <td className={cn(tdClasses, 'min-w-80 text-muted-foreground')}>
                            <Details row={row} />
                          </td>
                          <td className={tdClasses}>{row.work_email ? <bdi dir="ltr">{row.work_email}</bdi> : <NotSet />}</td>
                          {mayAct ? (
                            <td className={tdClasses}>
                              <RowActions row={row} name={name} rights={rights} onAsk={setAsking} />
                            </td>
                          ) : null}
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
              </div>
              <div className="mt-4 flex flex-wrap items-center gap-3">
                {state.data.next ? (
                  <Button type="button" variant="outline" disabled={loadingMore} onClick={() => void loadMore()}>
                    {loadingMore ? t('common.loadingMore') : t('common.loadMore')}
                  </Button>
                ) : null}
                <p role="status" className="text-sm text-muted-foreground">
                  {state.data.next && shownCounts ? t('invitations.shownOf', { n: rows.length, total: totalOf(shownCounts, filters.state) }) : t('invitations.shown', { count: rows.length })}
                </p>
              </div>
              {moreFailure ? <SaveFailureMessage failure={moreFailure} /> : null}
            </>
          )}
        </>
      )}

      {filtering ? (
        <FilterDrawer
          filters={filters}
          onClose={() => setFiltering(false)}
          onApply={(panel) => {
            setFiltering(false);
            apply({ ...filters, ...panel });
          }}
        />
      ) : null}
      {asking?.kind === 'invite' ? (
        <InviteDialog people={asking.people} rights={rights} onClose={() => setAsking(null)} onDone={(outcome, sent) => finished('send', outcome, sent)} />
      ) : asking ? (
        <ActionDialog kind={asking.kind} rows={asking.rows} onClose={() => setAsking(null)} onDone={(outcome) => finished(asking.kind, outcome, asking.rows)} />
      ) : null}
    </>
  );
}

/** One number per state; pressing it lists just those, pressing it again lists everybody. */
function Counters({
  state,
  counts,
  failed,
  onRetry,
  onPress,
}: {
  state: InvitationFilters['state'];
  counts: InvitationCounts | null;
  failed: boolean;
  onRetry: () => void;
  onPress: (state: InvitationFilters['state']) => void;
}) {
  const { t } = usePeopleTranslation();
  if (failed)
    return (
      <InlineMessage tone="warning" className="flex flex-wrap items-center gap-3">
        <p>{t('list.cards.failed')}</p>
        <Button type="button" variant="outline" size="sm" onClick={onRetry}>
          {t('state.error.retry', { ns: 'common' })}
        </Button>
      </InlineMessage>
    );
  return (
    <div role="group" aria-labelledby="invitations-counts" aria-busy={!counts || undefined} className="-mx-3 flex flex-wrap gap-x-6 gap-y-2 sm:gap-x-12">
      {STATES.map((one) => (
        <button
          key={one}
          type="button"
          aria-pressed={state === one}
          onClick={() => onPress(state === one ? '' : one)}
          className={cn('flex flex-col items-start gap-1 rounded-input px-3 py-1 text-start hover:bg-accent', focusRingClasses, state === one && 'bg-accent text-accent-foreground underline underline-offset-4')}
        >
          <span className="text-sm text-muted-foreground">{t(`invitations.state.${one}`)}</span>{' '}
          <span className="text-2xl font-semibold tabular-nums">{counts ? counts[STATE_COUNT[one]] : '…'}</span>
        </button>
      ))}
    </div>
  );
}

/** What can be done for one person: the usual step as a button, the rest in a menu. */
function RowActions({ row, name, rights, onAsk }: { row: InvitationRow; name: string; rights: { members: boolean; drafts: boolean }; onAsk: (asking: Asking) => void }) {
  const { t } = usePeopleTranslation();
  const resend = canResend(row, rights);
  const cancel = canCancel(row, rights);
  const named = (action: string) => t('invitations.actionFor', { action, name });
  // Who still has an open invitation is waited for: sending it again is in the menu.
  const inMenu = row.state === 'WAITING';
  return (
    <div className="flex items-center justify-end gap-1">
      {offersSend(row, rights) ? (
        <Button type="button" variant="outline" size="sm" aria-label={named(t('invitations.send'))} onClick={() => onAsk({ kind: 'invite', people: [row] })}>
          {t('invitations.send')}
        </Button>
      ) : null}
      {resend && !inMenu ? (
        <Button type="button" variant="outline" size="sm" aria-label={named(t('invitations.resend.action'))} onClick={() => onAsk({ kind: 'resend', rows: [row] })}>
          {t('invitations.resend.action')}
        </Button>
      ) : null}
      {row.subject === 'EMPLOYEE' && row.state === 'NEVER_INVITED' && !row.work_email && rights.drafts ? (
        <Button asChild variant="outline" size="sm">
          <Link href={PEOPLE_PATHS.employee(row.id)} aria-label={named(t('invitations.addEmail'))}>
            {t('invitations.addEmail')}
          </Link>
        </Button>
      ) : null}
      {row.subject === 'DRAFT' && row.state === 'NEVER_INVITED' && !resend && rights.drafts ? (
        <Button asChild variant="outline" size="sm">
          <Link href={PEOPLE_PATHS.draft(row.id)} aria-label={named(t('invitations.openDraft'))}>
            {t('invitations.openDraft')}
          </Link>
        </Button>
      ) : null}
      {cancel ? (
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button type="button" variant="ghost" size="icon" aria-label={t('invitations.rowActions', { name })}>
              <EllipsisVerticalIcon aria-hidden="true" />
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end">
            {resend && inMenu ? <DropdownMenuItem onSelect={() => onAsk({ kind: 'resend', rows: [row] })}>{t('invitations.resend.action')}</DropdownMenuItem> : null}
            <DropdownMenuItem className="text-danger-fg" onSelect={() => onAsk({ kind: 'cancel', rows: [row] })}>
              {t('invitations.cancel.action')}
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
      ) : null}
    </div>
  );
}
