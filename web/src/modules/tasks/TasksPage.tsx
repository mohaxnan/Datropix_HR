import { LayoutGridIcon, ListIcon, ListTodoIcon, PlusIcon, SearchIcon, SlidersHorizontalIcon, WorkflowIcon } from 'lucide-react';
import { type FormEvent, type MouseEvent, useEffect, useMemo, useState } from 'react';
import { Link, navigate, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, DeniedState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DrawerContent, DialogTitle } from '@/components/ui/dialog';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { useDateFormatters } from '@/lib/date';
import { LoadMore, TableRegion, tdClasses, thClasses } from '@/modules/approvals/approvalsUi';
import { MemberField } from '@/modules/approvals/pickers';
import { usePaged } from '@/modules/approvals/usePaged';
import { useVisibleEmployees } from '@/modules/people/employeeDirectory';
import { RULES_PATH } from './admin/ruleModel';
import { NewTaskDialog } from './NewTaskDialog';
import { type BoardMessage, TaskBoard } from './TaskBoard';
import { BulkBar, BulkDialog, BulkResultMessage } from './TaskBulk';
import { TaskDetail } from './TaskDetail';
import { TASKS_CHANGED_EVENT } from './TaskNavBadge';
import { tasksApi } from './tasksApi';
import {
  type BoardGrouping,
  DUE_FILTERS,
  type TaskFilters,
  activeFilterCount,
  clearFilters,
  filtersToSearch,
  isRecentlyDone,
  isRecordType,
  parseFilters,
  taskHref,
  toListQuery,
} from './tasksModel';
import {
  PROOF_MODES,
  TASK_PRIORITIES,
  TASK_SOURCES,
  TASK_STATES,
  TASK_VIEWS,
  type Task,
  type TaskBulkAction,
  type TaskBulkResult,
  type TaskListItem,
  type TaskPage,
  type TaskSummary,
  type TaskView,
} from './tasksTypes';
import {
  ClosureChip,
  Ltr,
  PriorityText,
  StateBadge,
  TaskFlags,
  readStored,
  useAssigneeText,
  useEmployeeText,
  useIsWide,
  useTaskTitle,
  writeStored,
} from './tasksUi';
import { useTaskDirectory } from './useTaskDirectory';
import { useTasksTranslation } from './useTasksTranslation';

const LAYOUT_KEY = 'datropix.tasks.layout';
const PERM_READ_ALL = 'tasks.task.read';
const PERM_CREATE = 'tasks.task.create';
const PERM_MANAGE = 'tasks.task.manage';
const EMPTY_PAGE: TaskPage = { items: [], page: { has_more: false, next_cursor: null } };

function tabCount(summary: TaskSummary | null, tab: TaskView): number | null {
  if (!summary) return null;
  if (tab === 'MINE') return summary.mine_open;
  if (tab === 'GIVEN') return summary.given_open;
  // The summary does not count these.
  if (tab === 'RECEIVED') return null;
  return summary.all_open ?? null;
}

/**
 * `/tasks` (spec 11 §1–§2): three tabs (mine / assigned by me / all in reach), attention chips, search and
 * filters kept in the URL, a list (table on wide screens, cards on phones) or a board, bulk actions, and
 * the task in a drawer on wide screens (a full page on phones and deep links).
 */
export function TasksPage() {
  const { t } = useTasksTranslation();
  const client = useApiClient();
  const search = useLocationSearch();
  const permissions = usePermissions();
  const wide = useIsWide();
  const dates = useDateFormatters();
  const title = useTaskTitle();
  const employeeText = useEmployeeText();
  const assigneeText = useAssigneeText();

  const urlFilters = useMemo(() => parseFilters(search), [search]);
  // No `view` in the URL → the remembered per-viewer layout.
  const filters: TaskFilters = useMemo(() => {
    const hasView = new URLSearchParams(search).has('view');
    // Done tasks of others: there is nothing to move on a board.
    if (urlFilters.tab === 'RECEIVED') return { ...clearFilters(urlFilters), q: urlFilters.q, layout: 'list' };
    return hasView ? urlFilters : { ...urlFilters, layout: readStored(LAYOUT_KEY) === 'board' ? 'board' : 'list' };
  }, [search, urlFilters]);
  const prefillRecord = useMemo(() => {
    const params = new URLSearchParams(search);
    const type = params.get('record_type');
    const id = params.get('record_id');
    return isRecordType(type) && id ? { type, id } : null;
  }, [search]);

  const canReadAll = permissions.can(PERM_READ_ALL);
  const canCreate = permissions.can(PERM_CREATE);
  const canManageRules = permissions.can(PERMISSION.taskRuleManage);
  /** The results sent to me: a reading list, without the facts a receiver is not shown on the task itself. */
  const told = filters.tab === 'RECEIVED';
  const canBulk = !told && (filters.tab !== 'MINE' || permissions.can(PERM_MANAGE));
  const tabs = TASK_VIEWS.filter((tab) => tab !== 'ALL' || canReadAll || filters.tab === 'ALL');

  const summary = useApiLoad(() => tasksApi.summary(client), [client]);
  const counts = summary.state.status === 'ready' ? summary.state.data : null;
  const query = toListQuery(filters);
  const queryKey = JSON.stringify(query);
  const list = usePaged((cursor) => tasksApi.list(client, { ...query, cursor }), [client, queryKey]);
  const boardDone = filters.layout === 'board' && !filters.state;
  const done = useApiLoad(
    () =>
      boardDone
        ? tasksApi.list(client, { ...query, state: 'DONE', limit: 100 })
        : Promise.resolve({ data: EMPTY_PAGE, response: new Response('{}', { status: 200 }) }),
    [client, queryKey, boardDone],
  );

  const [selected, setSelected] = useState<string[]>([]);
  const [bulk, setBulk] = useState<TaskBulkAction | null>(null);
  const [bulkResult, setBulkResult] = useState<TaskBulkResult | null>(null);
  const [creating, setCreating] = useState(() => !!prefillRecord && new URLSearchParams(search).get('new') === '1');
  const [drawer, setDrawer] = useState<string | null>(null);
  const [message, setMessage] = useState<BoardMessage | null>(null);
  const [showFilters, setShowFilters] = useState(false);
  const [moreFilters, setMoreFilters] = useState(() => !!(filters.subject || filters.assignee || filters.proof));
  const [grouping, setGrouping] = useState<BoardGrouping>('state');
  const [searchText, setSearchText] = useState(filters.q);

  // A new query clears the ticked rows (they may no longer be in the list).
  useEffect(() => setSelected([]), [queryKey]);
  useEffect(() => setSearchText(filters.q), [filters.q]);

  function go(next: TaskFilters) {
    navigate(`/tasks${filtersToSearch(next)}`);
  }
  function setFilter<K extends keyof TaskFilters>(key: K, value: TaskFilters[K]) {
    go({ ...filters, [key]: value });
  }
  function setLayout(layout: TaskFilters['layout']) {
    writeStored(LAYOUT_KEY, layout);
    go({ ...filters, layout });
  }
  function onSearch(event: FormEvent) {
    event.preventDefault();
    setFilter('q', searchText);
  }

  function updated(task: Task) {
    // A row says only whether the task asks for answers; the task itself carries the fields.
    const row = { ...task, asks_result: (task.result_fields?.length ?? 0) > 0 };
    list.update((items) => items.map((item) => (item.id === task.id ? row : item)));
    summary.reload();
    window.dispatchEvent(new Event(TASKS_CHANGED_EVENT));
  }

  function openTask(event: MouseEvent<HTMLAnchorElement>, id: string) {
    if (!wide || event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
    event.preventDefault();
    setDrawer(id);
  }

  const attention = [
    {
      key: 'overdue',
      count: filters.tab === 'ALL' ? counts?.all_overdue : counts?.mine_overdue,
      active: filters.due === 'OVERDUE',
      apply: () => setFilter('due', filters.due === 'OVERDUE' ? null : 'OVERDUE'),
    },
    {
      key: 'today',
      count: filters.tab === 'MINE' ? counts?.mine_due_today : null,
      active: filters.due === 'TODAY',
      apply: () => setFilter('due', filters.due === 'TODAY' ? null : 'TODAY'),
    },
    {
      key: 'pool',
      count: filters.tab === 'ALL' ? counts?.all_pool : filters.tab === 'MINE' ? counts?.mine_pool : null,
      active: filters.pool,
      apply: () => setFilter('pool', !filters.pool),
    },
  ].filter((chip) => !told && typeof chip.count === 'number' && (chip.count > 0 || chip.active));

  const nFilters = activeFilterCount(filters);
  const filtered = nFilters > 0 || !!filters.q;
  const items = list.items;
  const boardItems = items.filter((item) => item.state !== 'DONE' && item.state !== 'CANCELLED');
  const doneItems =
    done.state.status === 'ready' && done.state.data && Array.isArray(done.state.data.items)
      ? done.state.data.items.filter((item) => isRecentlyDone(item))
      : [];
  const allChecked = items.length > 0 && items.every((item) => selected.includes(item.id));

  const filterPanel = (
    <div className="flex flex-col gap-3">
      <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-4">
        <Field label={t('filter.state')}>
          {(control) => (
            <Select {...control} name="state" value={filters.state ?? ''} onChange={(e) => setFilter('state', (e.target.value || null) as TaskFilters['state'])}>
              <option value="">{t('filter.open_states')}</option>
              {TASK_STATES.map((state) => (
                <option key={state} value={state}>
                  {t(`state.${state}`)}
                </option>
              ))}
            </Select>
          )}
        </Field>
        <Field label={t('filter.source')}>
          {(control) => (
            <Select {...control} name="source" value={filters.source ?? ''} onChange={(e) => setFilter('source', (e.target.value || null) as TaskFilters['source'])}>
              <option value="">{t('filter.any')}</option>
              {TASK_SOURCES.map((source) => (
                <option key={source} value={source}>
                  {t(`source.${source}`)}
                </option>
              ))}
            </Select>
          )}
        </Field>
        <Field label={t('filter.priority')}>
          {(control) => (
            <Select {...control} name="priority" value={filters.priority ?? ''} onChange={(e) => setFilter('priority', (e.target.value || null) as TaskFilters['priority'])}>
              <option value="">{t('filter.any')}</option>
              {TASK_PRIORITIES.map((priority) => (
                <option key={priority} value={priority}>
                  {t(`priority.${priority}`)}
                </option>
              ))}
            </Select>
          )}
        </Field>
        <Field label={t('filter.due')}>
          {(control) => (
            <Select {...control} name="due" value={filters.due ?? ''} onChange={(e) => setFilter('due', (e.target.value || null) as TaskFilters['due'])}>
              <option value="">{t('filter.any')}</option>
              {DUE_FILTERS.map((due) => (
                <option key={due} value={due}>
                  {t(`due.${due}`)}
                </option>
              ))}
            </Select>
          )}
        </Field>
      </div>
      <div>
        <Button type="button" variant="ghost" size="sm" aria-expanded={moreFilters} onClick={() => setMoreFilters((v) => !v)}>
          {moreFilters ? t('filter.fewer') : t('filter.more')}
        </Button>
      </div>
      {moreFilters ? <MoreFilters filters={filters} onFilter={setFilter} /> : null}
      {nFilters > 0 ? (
        <div>
          <Button type="button" variant="outline" size="sm" onClick={() => go(clearFilters(filters))}>
            {t('filter.clear')}
          </Button>
        </div>
      ) : null}
    </div>
  );

  const denied = list.state.status === 'failed' && list.state.failure.kind === 'denied';

  return (
    <>
      <PageHeader
        title={t('page.title')}
        subtitle={t('page.subtitle')}
        actions={
          (canCreate && wide) || canManageRules ? (
            <div className="flex flex-wrap gap-2">
              {canManageRules ? (
                <Button asChild variant="outline">
                  <Link href={RULES_PATH}>
                    <WorkflowIcon aria-hidden="true" />
                    {t('rule.open_page')}
                  </Link>
                </Button>
              ) : null}
              {canCreate && wide ? (
                <Button type="button" onClick={() => setCreating(true)}>
                  <PlusIcon aria-hidden="true" />
                  {t('new.button')}
                </Button>
              ) : null}
            </div>
          ) : undefined
        }
      />

      <div className="flex flex-col gap-4">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div role="group" aria-label={t('tab.label')} className="flex flex-wrap gap-1 rounded-card border border-border bg-muted p-1">
            {tabs.map((tab) => {
              const count = tabCount(counts, tab);
              return (
                <Button
                  key={tab}
                  type="button"
                  size="sm"
                  variant={filters.tab === tab ? 'default' : 'ghost'}
                  aria-pressed={filters.tab === tab}
                  onClick={() => go({ ...clearFilters(filters), tab })}
                >
                  {t(`tab.${tab}`)}
                  {typeof count === 'number' ? <span className="tabular-nums">{t('tab.count', { n: count })}</span> : null}
                </Button>
              );
            })}
          </div>
          {told ? null : (
            <div role="group" aria-label={t('layout.label')} className="flex gap-1">
              <Button type="button" size="sm" variant={filters.layout === 'list' ? 'secondary' : 'ghost'} aria-pressed={filters.layout === 'list'} onClick={() => setLayout('list')}>
                <ListIcon aria-hidden="true" />
                {t('layout.list')}
              </Button>
              <Button type="button" size="sm" variant={filters.layout === 'board' ? 'secondary' : 'ghost'} aria-pressed={filters.layout === 'board'} onClick={() => setLayout('board')}>
                <LayoutGridIcon aria-hidden="true" />
                {t('layout.board')}
              </Button>
            </div>
          )}
        </div>

        {attention.length ? (
          <div role="group" aria-label={t('attention.label')} className="flex flex-wrap items-center gap-2">
            <span className="text-sm text-muted-foreground">{t('attention.label')}</span>
            {attention.map((chip) => (
              <Button key={chip.key} type="button" size="sm" variant={chip.active ? 'secondary' : 'outline'} aria-pressed={chip.active} onClick={chip.apply}>
                {t(`attention.${chip.key}`, { n: chip.count })}
              </Button>
            ))}
          </div>
        ) : null}

        <div className="flex flex-wrap items-end gap-2">
          <form role="search" onSubmit={onSearch} className="flex min-w-0 flex-1 items-end gap-2">
            <Field label={t('search.label')} className="min-w-0 flex-1">
              {(control) => (
                <Input {...control} type="search" name="q" maxLength={100} placeholder={t('search.placeholder')} value={searchText} onChange={(e) => setSearchText(e.target.value)} />
              )}
            </Field>
            <Button type="submit" variant="outline" size="icon" aria-label={t('search.submit')}>
              <SearchIcon aria-hidden="true" />
            </Button>
          </form>
          {!wide && !told ? (
            <Button type="button" variant="outline" aria-expanded={showFilters} onClick={() => setShowFilters((v) => !v)}>
              <SlidersHorizontalIcon aria-hidden="true" />
              {nFilters ? t('filter.button_count', { n: nFilters }) : t('filter.button')}
            </Button>
          ) : null}
        </div>
        {!told && (wide || showFilters) ? filterPanel : null}

        <div role="status" aria-live="polite">
          {message ? (
            <InlineMessage tone={message.tone === 'success' ? 'success' : 'danger'}>
              {message.text}
              {message.href ? (
                <>
                  {' '}
                  <Link href={message.href} className="font-medium underline">
                    {t('board.open_record')}
                  </Link>
                </>
              ) : null}
            </InlineMessage>
          ) : null}
          {bulkResult ? <BulkResultMessage result={bulkResult} items={items} onDismiss={() => setBulkResult(null)} /> : null}
        </div>

        {selected.length && canBulk && filters.layout === 'list' ? (
          <BulkBar count={selected.length} onAction={setBulk} onClear={() => setSelected([])} />
        ) : null}

        {denied ? (
          <DeniedState title={t('denied.all')} headingLevel={2} />
        ) : list.state.status === 'loading' ? (
          <LoadingState lines={5} label={t('page.loading')} />
        ) : list.state.status === 'failed' ? (
          <ApiFailureState failure={list.state.failure} onRetry={list.reload} headingLevel={2} />
        ) : filters.layout === 'board' ? (
          <TaskBoard
            items={boardItems}
            doneItems={doneItems}
            grouping={grouping}
            onGrouping={setGrouping}
            allowAssigneeGrouping={filters.tab !== 'MINE'}
            wide={wide}
            olderHref={`/tasks${filtersToSearch({ ...filters, layout: 'list', state: 'DONE' })}`}
            onUpdated={(task) => {
              updated(task);
              done.reload();
            }}
            onStale={() => {
              list.reload();
              done.reload();
            }}
            onMessage={setMessage}
          />
        ) : items.length === 0 ? (
          filtered ? (
            <EmptyState
              icon={ListTodoIcon}
              title={t('empty.filtered')}
              headingLevel={2}
              action={
                <Button type="button" variant="outline" onClick={() => go(clearFilters({ ...filters, q: '' }))}>
                  {t('filter.clear')}
                </Button>
              }
            />
          ) : (
            <EmptyState
              icon={ListTodoIcon}
              title={t(`empty.${filters.tab}`)}
              headingLevel={2}
              action={
                filters.tab === 'GIVEN' && canCreate ? (
                  <Button type="button" onClick={() => setCreating(true)}>
                    {t('new.button')}
                  </Button>
                ) : undefined
              }
            />
          )
        ) : wide ? (
          <TableRegion label={t('table.label')}>
            <table className="w-full text-sm">
              <caption className="sr-only">{t('table.label')}</caption>
              <thead className="border-b border-border bg-muted text-muted-foreground">
                <tr>
                  {canBulk ? (
                    <th className={thClasses} scope="col">
                      <input
                        type="checkbox"
                        className="size-4 accent-primary"
                        aria-label={t('table.select_all')}
                        checked={allChecked}
                        onChange={(e) => setSelected(e.target.checked ? items.map((item) => item.id) : [])}
                      />
                    </th>
                  ) : null}
                  <th className={thClasses} scope="col">{t('col.title')}</th>
                  {told ? null : <th className={thClasses} scope="col">{t('col.subject')}</th>}
                  {filters.tab !== 'MINE' && !told ? <th className={thClasses} scope="col">{t('col.assignee')}</th> : null}
                  {told ? null : <th className={thClasses} scope="col">{t('col.source')}</th>}
                  {told ? null : <th className={thClasses} scope="col">{t('col.due')}</th>}
                  <th className={thClasses} scope="col">{t('col.state')}</th>
                </tr>
              </thead>
              <tbody>
                {items.map((item) => (
                  <tr key={item.id} className="border-b border-border last:border-b-0">
                    {canBulk ? (
                      <td className={tdClasses}>
                        <input
                          type="checkbox"
                          className="size-4 accent-primary"
                          aria-label={t('table.select', { title: title(item) })}
                          checked={selected.includes(item.id)}
                          onChange={(e) =>
                            setSelected((ids) => (e.target.checked ? [...ids, item.id] : ids.filter((id) => id !== item.id)))
                          }
                        />
                      </td>
                    ) : null}
                    <td className={tdClasses}>
                      <TitleCell item={item} title={title(item)} told={told} onOpen={openTask} />
                    </td>
                    {told ? null : <td className={tdClasses}>{employeeText(item.subject) ?? <span className="text-muted-foreground">{t('people.none')}</span>}</td>}
                    {filters.tab !== 'MINE' && !told ? <td className={tdClasses}>{assigneeText(item)}</td> : null}
                    {told ? null : <td className={tdClasses}>{t(`source.${item.source}`)}</td>}
                    {told ? null : (
                      <td className={tdClasses}>
                        <div className="flex flex-col gap-1">
                          <span>{item.due_on ? dates.civil(item.due_on) : t('detail.no_due')}</span>
                          <TaskFlags task={item} />
                        </div>
                      </td>
                    )}
                    <td className={tdClasses}>
                      <div className="flex flex-col items-start gap-1">
                        <StateBadge state={item.state} />
                        {item.closed_as ? <ClosureChip closedAs={item.closed_as} /> : null}
                      </div>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </TableRegion>
        ) : (
          <ul aria-label={t('table.label')} className="flex flex-col gap-2">
            {items.map((item) => (
              <li key={item.id} className="flex gap-3 rounded-card border border-border bg-card p-3">
                {canBulk ? (
                  <input
                    type="checkbox"
                    className="mt-1 size-4 accent-primary"
                    aria-label={t('table.select', { title: title(item) })}
                    checked={selected.includes(item.id)}
                    onChange={(e) => setSelected((ids) => (e.target.checked ? [...ids, item.id] : ids.filter((id) => id !== item.id)))}
                  />
                ) : null}
                <div className="flex min-w-0 flex-1 flex-col gap-1.5">
                  <TitleCell item={item} title={title(item)} told={told} onOpen={openTask} />
                  {item.subject && !told ? <p className="text-xs text-muted-foreground">{employeeText(item.subject)}</p> : null}
                  {told ? null : <p className="text-xs">{item.due_on ? t('card.due', { date: dates.civil(item.due_on) }) : t('detail.no_due')}</p>}
                  <div className="flex flex-wrap items-center gap-1.5">
                    <StateBadge state={item.state} />
                    {item.closed_as ? <ClosureChip closedAs={item.closed_as} /> : null}
                    {told ? null : <TaskFlags task={item} />}
                  </div>
                </div>
              </li>
            ))}
          </ul>
        )}
        {filters.layout === 'list' ? (
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
        ) : null}
      </div>

      {canCreate && !wide ? (
        <div className="pointer-events-none fixed inset-x-0 bottom-4 z-20 flex justify-end px-4">
          <Button type="button" className="pointer-events-auto shadow-lg" onClick={() => setCreating(true)}>
            <PlusIcon aria-hidden="true" />
            {t('new.button')}
          </Button>
        </div>
      ) : null}

      {creating ? (
        <NewTaskDialog
          prefill={prefillRecord ? { record: prefillRecord } : undefined}
          onClose={() => setCreating(false)}
          onCreated={(task, keepOpen) => {
            if (!keepOpen) setCreating(false);
            setMessage({ tone: 'success', text: t('notice.created', { number: task.number }) });
            list.reload();
            summary.reload();
          }}
        />
      ) : null}
      {bulk ? (
        <BulkDialog
          action={bulk}
          ids={selected}
          onClose={() => setBulk(null)}
          onDone={(result) => {
            setBulk(null);
            setBulkResult(result);
            setSelected([]);
            list.reload();
            summary.reload();
          }}
        />
      ) : null}
      {drawer ? (
        <TaskDrawer
          taskId={drawer}
          onClose={() => setDrawer(null)}
          onChanged={(task) => updated(task)}
        />
      ) : null}
    </>
  );
}

function TitleCell({
  item,
  title,
  told,
  onOpen,
}: {
  item: TaskListItem;
  title: string;
  told: boolean;
  onOpen: (event: MouseEvent<HTMLAnchorElement>, id: string) => void;
}) {
  const { t } = useTasksTranslation();
  return (
    <div className="flex min-w-0 flex-col gap-1">
      <Link
        href={taskHref(item.id)}
        onClick={(event) => onOpen(event, item.id)}
        className="break-words font-medium text-primary underline-offset-4 hover:underline"
      >
        {title}
      </Link>
      <span className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
        <Ltr>{item.number}</Ltr>
        {item.checklist_total > 0 && !told ? <span>{t('checklist.progress', { done: item.checklist_done, total: item.checklist_total })}</span> : null}
        {told ? null : <PriorityText priority={item.priority} />}
      </span>
      {item.proof_mode === 'RECORD' && item.state !== 'DONE' && item.state !== 'CANCELLED' ? (
        <span className="text-xs text-muted-foreground">{t('proof.hint_record')}</span>
      ) : null}
      {item.state === 'WAITING' && item.waiting_reason ? (
        <span className="text-xs">{t('detail.waiting_for', { reason: item.waiting_reason })}</span>
      ) : null}
    </div>
  );
}

/** The optional filters that need a list to pick from (loaded only when shown). */
function MoreFilters({
  filters,
  onFilter,
}: {
  filters: TaskFilters;
  onFilter: <K extends keyof TaskFilters>(key: K, value: TaskFilters[K]) => void;
}) {
  const { t } = useTasksTranslation();
  const employees = useVisibleEmployees();
  const directory = useTaskDirectory();
  return (
    <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-4">
      <Field label={t('filter.subject')}>
        {(control) => (
          <Select {...control} name="subject" value={filters.subject ?? ''} onChange={(e) => onFilter('subject', e.target.value || null)} disabled={employees.state.status === 'loading'}>
            <option value="">{t('filter.any')}</option>
            {employees.state.status === 'ready'
              ? employees.state.data.items.map((emp) => (
                  <option key={emp.id} value={emp.id}>
                    {`${emp.full_name_ar || emp.full_name_en} · ${emp.employee_code}`}
                  </option>
                ))
              : null}
          </Select>
        )}
      </Field>
      {filters.tab !== 'MINE' ? (
        <MemberField
          label={t('filter.assignee')}
          name="assignee"
          value={filters.assignee ?? ''}
          onChange={(value) => onFilter('assignee', value || null)}
          members={directory.members}
          allowEmpty
        />
      ) : null}
      <Field label={t('filter.proof')}>
        {(control) => (
          <Select {...control} name="proof" value={filters.proof ?? ''} onChange={(e) => onFilter('proof', (e.target.value || null) as TaskFilters['proof'])}>
            <option value="">{t('filter.any')}</option>
            {PROOF_MODES.map((mode) => (
              <option key={mode} value={mode}>
                {t(`proof_mode.${mode}`)}
              </option>
            ))}
          </Select>
        )}
      </Field>
    </div>
  );
}

/** The task beside the list (wide screens): the same TaskDetail as `/tasks/:id`. */
function TaskDrawer({ taskId, onClose, onChanged }: { taskId: string; onClose: () => void; onChanged: (task: Task) => void }) {
  const { t } = useTasksTranslation();
  const client = useApiClient();
  const load = useApiLoad(() => tasksApi.get(client, taskId), [client, taskId]);
  // A reload (the task changed meanwhile) keeps showing the task with its message, as the task page does.
  const [last, setLast] = useState<Task | null>(null);
  if (load.state.status === 'ready' && load.state.data !== last) setLast(load.state.data);
  const task = load.state.status === 'ready' ? load.state.data : last?.id === taskId ? last : null;
  return (
    <Dialog open onOpenChange={(open) => (!open ? onClose() : undefined)}>
      <DrawerContent closeLabel={t('common.close')} className={cn('max-w-2xl overflow-y-auto p-6')} aria-describedby={undefined}>
        {task ? (
          <>
            <DialogTitle className="sr-only">{t('drawer.title')}</DialogTitle>
            <TaskDetail
              task={task}
              onChanged={(next) => {
                setLast(next);
                load.setData(next);
                onChanged(next);
              }}
              onReload={load.reload}
            />
          </>
        ) : load.state.status === 'failed' ? (
          <>
            <DialogTitle>{t('drawer.title')}</DialogTitle>
            {load.state.failure.code === 'NOT_FOUND' ? (
              <EmptyState title={t('notfound.title')} description={t('notfound.text')} headingLevel={3} />
            ) : (
              <ApiFailureState failure={load.state.failure} onRetry={load.reload} headingLevel={3} />
            )}
          </>
        ) : (
          <>
            <DialogTitle>{t('drawer.title')}</DialogTitle>
            <LoadingState lines={6} />
          </>
        )}
      </DrawerContent>
    </Dialog>
  );
}
