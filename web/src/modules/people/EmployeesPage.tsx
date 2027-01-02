import { Columns3Icon, EllipsisVerticalIcon, FileSpreadsheetIcon, FileUpIcon, ListFilterIcon, PlusIcon, SearchIcon, UsersIcon } from 'lucide-react';
import { type FormEvent, useCallback, useEffect, useRef, useState } from 'react';
import { usePeopleTranslation } from './usePeopleTranslation';
import { Link, navigate } from '@/app/router';
import { ColumnPanel } from '@/components/common/ColumnPanel';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { Field, InlineMessage, Input, Select, focusRingClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { useOptionalSession } from '@/modules/auth/session';
import { DraftsLine } from './drafts/DraftsLine';
import { MoreEmployeeFilters } from './EmployeeFilterFields';
import { FieldConditions } from './fields/FieldConditions';
import { useFieldDefinitions } from './fields/fieldDefinitions';
import { COLUMNS_MAX, capFieldColumns, conditionsFromText, customColumnsParam, fieldColumn, fieldIdOf, isFieldColumn, listedFields, refusedListFields } from './fields/fieldsModel';
import { groupsApi } from './groups/groupsApi';
import { CountCards, LimitedNote, useListCounts } from './list/CountCards';
import { FilterChips } from './list/FilterChips';
import { useCell } from './list/listCells';
import { ListDownload } from './list/ListDownload';
import { SortHeader } from './list/SortHeader';
import { type EmployeeView, type ListScreen, loadViewId, saveViewId, screenOfView } from './list/viewModel';
import { ViewsMenu } from './list/ViewsMenu';
import {
  DEFAULT_COLUMNS,
  DEFAULT_ORDER,
  EMPLOYMENT_STATES,
  type EmployeeFilters,
  type ListLayout,
  type ListOrder,
  MORE_FILTERS,
  NO_FILTERS,
  PAGE_SIZES,
  type PageSize,
  type ShownColumn,
  type SortCode,
  activeCard,
  activeFilters,
  chipsOf,
  filtersFromUrl,
  isDefaultOrder,
  isIdentityColumn,
  isListColumn,
  isOnRequest,
  isPersonalColumn,
  listSearch,
  listTotal,
  loadLayout,
  nameSortCode,
  nextOrder,
  offeredListColumns,
  orderFromUrl,
  orderQuery,
  pressCard,
  requestColumns,
  saveLayout,
  sortCodeOf,
  withoutChip,
} from './listModel';
import { PEOPLE_PATHS } from './paths';
import { peopleApi } from './peopleApi';
import { NotSet, thClasses, tdClasses, useBilingual } from './peopleUi';
import { usePeopleLookups } from './usePeopleLookups';

/** The columns and page size of the signed-in person in this company; every change is remembered at once. */
function useListLayout(who: string | undefined) {
  const [layout, setLayout] = useState(() => loadLayout(who));
  const change = (part: Partial<ListLayout>) =>
    setLayout((now) => {
      const next = { ...now, ...part };
      saveLayout(who, next);
      return next;
    });
  return {
    ...layout,
    setColumns: (columns: readonly ShownColumn[]) => change({ columns }),
    setPageSize: (pageSize: PageSize) => change({ pageSize }),
  };
}

const UUID = /^[0-9a-f-]{36}$/i;

/** What the address asks for when the page opens; a remembered view (D7) only when the address is bare. */
function readAddress(who: string | undefined) {
  const params = new URLSearchParams(window.location.search);
  const view = params.get('view');
  return {
    filters: filtersFromUrl(window.location.search),
    order: orderFromUrl(window.location.search),
    viewId: view && UUID.test(view) ? view : null,
    remembered: [...params.keys()].length === 0 ? loadViewId(who) : null,
  };
}

/** `/people/employees` — the employee list: counts, whom to show, in which order, which columns, saved views, and the same as an Excel file. */
export function EmployeesPage() {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const { pick, other, otherLang, locale } = useBilingual();
  const session = useOptionalSession()?.state;
  const who = session?.status === 'signed-in' ? session.session.membership_id : undefined;

  const [address] = useState(() => readAddress(who));
  const [filters, setFilters] = useState<EmployeeFilters>(address.filters);
  const [order, setOrder] = useState<ListOrder>(address.order);
  const [viewId, setViewId] = useState<string | null>(address.viewId ?? address.remembered);
  /** A remembered view is applied once the views are known. */
  const [pendingView, setPendingView] = useState<string | null>(address.remembered);
  const [viewGone, setViewGone] = useState(false);
  const [searchText, setSearchText] = useState(filters.q);
  const conditionCount = conditionsFromText(filters.custom_filters).length;
  const moreCount = MORE_FILTERS.filter((key) => filters[key] !== '' && key !== 'contract_end_to' && key !== 'hire_date_to').length + conditionCount;
  const [moreOpen, setMoreOpen] = useState(moreCount > 0);
  /** Clearing (or a view) empties the typed fields of the panel too. */
  const [cleared, setCleared] = useState(0);
  const { columns, pageSize, setColumns, setPageSize } = useListLayout(who);
  const [choosing, setChoosing] = useState(false);
  /** How many remembered or saved columns were taken away for want of a right (D9). */
  const [dropped, setDropped] = useState(0);
  /** What the last action changed, for screen readers (sort, view applied / saved / deleted). */
  const [said, setSaid] = useState('');
  // Cursor paging: the cursors of the pages already visited, so "Previous" goes back without offsets.
  const [cursors, setCursors] = useState<Array<string | undefined>>([undefined]);
  const pageIndex = cursors.length - 1;
  const cursor = cursors[pageIndex];
  /** The last list or counts answer: does the reader see only part of the company? null = not known yet. */
  const [limited, setLimited] = useState<boolean | null>(null);
  const searchBox = useRef<HTMLInputElement>(null);
  const clearButton = useRef<HTMLButtonElement>(null);

  // The company's own fields (T-0238) this reader may see: offered as columns and conditions.
  // Read once per session with the other lookups (q577-3), not on every visit of the list.
  const { state: fieldsState } = useFieldDefinitions();
  const fields = fieldsState.status === 'ready' ? listedFields(fieldsState.data.items, can) : [];
  const personal = can(PERMISSION.personalRead);
  const standard = offeredListColumns({ personal, companyWide: limited === false });
  const offered: readonly ShownColumn[] = [...standard, ...fields.map((field) => fieldColumn(field.id))];
  // At most COLUMNS_MAX field columns travel to the server: the picker stops there and an older choice is cut (q577-1).
  const usable = capFieldColumns(columns, offered);
  const shown = usable.filter((column) => offered.includes(column));
  const customColumns = customColumnsParam(columns, offered);
  const askColumns = requestColumns(shown);
  /** Remembered columns this reader may no longer see: dropped once, with a notice (D9, W2). */
  const mayNotSee = useCallback(
    (column: ShownColumn) => (isPersonalColumn(column) && !personal) || (isIdentityColumn(column) && limited === true),
    [personal, limited],
  );
  const refusedColumns = columns.filter(mayNotSee);
  useEffect(() => {
    if (refusedColumns.length === 0) return;
    setDropped(refusedColumns.length);
    setColumns(columns.filter((column) => !mayNotSee(column)));
    // eslint-disable-next-line react-hooks/exhaustive-deps -- runs when the refused set changes
  }, [refusedColumns.join(',')]);

  const query = {
    ...activeFilters(filters),
    ...orderQuery(order),
    columns: askColumns || undefined,
    custom_columns: customColumns || undefined,
    limit: pageSize,
    cursor,
  };
  const { state, reload } = useApiLoad(() => peopleApi.listEmployees(client, query), [client, JSON.stringify(query)]);
  const counts = useListCounts(filters);
  const lookups = usePeopleLookups();
  const cell = useCell(lookups, fields);
  const { state: groupsState } = useApiLoad(() => groupsApi.list(client), [client]);
  // A reader who may not list the groups (not company-wide) gets no group filter.
  const groups = groupsState.status === 'ready' ? groupsState.data.items : groupsState.status === 'failed' && groupsState.failure.kind === 'denied' ? null : [];
  const { state: viewsState, reload: reloadViews } = useApiLoad(() => peopleApi.listEmployeeViews(client), [client]);

  const answerLimited = state.status === 'ready' ? state.data.limited : counts.last?.limited;
  useEffect(() => {
    if (answerLimited !== undefined) setLimited(answerLimited);
  }, [answerLimited]);

  function go(next: { filters?: EmployeeFilters; order?: ListOrder; viewId?: string | null }) {
    const nextFilters = next.filters ?? filters;
    const nextOrder = next.order ?? order;
    const nextView = next.viewId === undefined ? viewId : next.viewId;
    setFilters(nextFilters);
    setOrder(nextOrder);
    setViewId(nextView);
    setCursors([undefined]);
    navigate(`${PEOPLE_PATHS.employees}${listSearch(nextFilters, nextOrder, nextView)}`, { replace: true });
  }
  const applyFilters = (next: EmployeeFilters) => go({ filters: next });
  const change = (part: Partial<EmployeeFilters>) => applyFilters({ ...filters, ...part });

  function labelOf(column: ShownColumn) {
    if (!isFieldColumn(column)) return t(`list.col.${column}`);
    const field = fields.find((one) => one.id === fieldIdOf(column));
    return field ? pick(field.label_ar, field.label_en) : '';
  }
  const sortLabel = (code: SortCode) => (code === 'NAME_AR' || code === 'NAME_EN' ? t('list.col.NAME') : t(`list.col.${code}`));
  function sortBy(code: SortCode) {
    const next = nextOrder(order, code);
    go({ order: next });
    setSaid(t(next.descending ? 'list.sort.status_desc' : 'list.sort.status_asc', { column: sortLabel(next.sort) }));
  }

  /** D6: a view brings its columns, filters and order; the search is cleared and paging starts again. */
  function applyScreen(screen: ListScreen, id: string | null) {
    const allowed = screen.columns.filter((column) => !mayNotSee(column));
    if (allowed.length < screen.columns.length) setDropped(screen.columns.length - allowed.length);
    setColumns(allowed);
    setSearchText('');
    setCleared((n) => n + 1);
    setViewGone(false);
    saveViewId(who, id);
    go({ filters: { ...screen.filters, q: '' }, order: screen.order, viewId: id });
  }
  const applyView = (view: EmployeeView) => {
    applyScreen(screenOfView(view), view.id);
    setSaid(t('list.views.current', { name: view.name }));
  };
  const applyDefault = () => {
    applyScreen({ columns: DEFAULT_COLUMNS, filters: NO_FILTERS, order: DEFAULT_ORDER }, null);
    setSaid(t('list.views.default'));
  };

  // The view named by the address or remembered: applied (remembered) or checked (address) each time the views
  // arrive; a view applied from the menu is in the list already.
  useEffect(() => {
    if (viewsState.status !== 'ready' || !viewId) return;
    const view = viewsState.data.items.find((one) => one.id === viewId);
    if (pendingView) setPendingView(null);
    if (view && pendingView === view.id) applyView(view);
    if (!view) {
      setViewGone(true);
      saveViewId(who, null);
      go({ viewId: null });
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps -- runs when the views arrive
  }, [viewsState]);

  // Failures the list recovers from without a word (W1 §5), and columns refused meanwhile (W2).
  const failure = state.status === 'failed' ? state.failure : null;
  const failedOn = (field: string, code: string) => !!failure?.details.some((detail) => detail.field === field && detail.code === code);
  const staleCursor = failedOn('cursor', 'INVALID_VALUE') && cursor !== undefined;
  const oldSort = failedOn('sort', 'INVALID_VALUE') && !isDefaultOrder(order);
  const columnsRefused = failure?.kind === 'denied' && askColumns !== '';
  useEffect(() => {
    if (staleCursor) setCursors([undefined]);
    else if (oldSort) go({ order: DEFAULT_ORDER });
    else if (columnsRefused) {
      const kept = columns.filter((column) => !isOnRequest(column));
      setDropped(columns.length - kept.length);
      setColumns(kept);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps -- reacts to the failure only
  }, [failure]);
  const recovering = staleCursor || oldSort || columnsRefused;
  const groupGone = failedOn('group_id', 'NOT_FOUND');
  const refused = failure && !recovering ? refusedListFields(failure, Boolean(filters.custom_filters || customColumns)) : null;
  /** Takes away what the list was refused for: the conditions and the columns of the company's fields. */
  function dropFields() {
    setColumns(columns.filter((column) => !isFieldColumn(column)));
    setCleared((n) => n + 1);
    applyFilters({ ...filters, custom_filters: '' });
  }

  function onSearch(event: FormEvent) {
    event.preventDefault();
    change({ q: searchText.trim() });
  }
  function clearAll() {
    setSearchText('');
    setCleared((n) => n + 1);
    applyFilters(NO_FILTERS);
  }
  const afterLastChip = useCallback(() => (clearButton.current ?? searchBox.current)?.focus(), []);

  const filtered = Object.values(filters).some((value) => value !== '');
  const card = activeCard(filters);
  const pressed = card && card !== 'ALL' ? card : null;
  const updateLink =
    can(PERMISSION.employeeWrite) || can(PERMISSION.personalWrite) ? (
      <Button asChild variant="outline">
        {/* The filters come along: the file can hold just the people shown here. */}
        <Link href={`${PEOPLE_PATHS.fileUpdate}${listSearch(filters, DEFAULT_ORDER, null)}`}>
          <FileSpreadsheetIcon aria-hidden="true" />
          {t('fileUpdate.open')}
        </Link>
      </Button>
    ) : null;
  const addButton = can(PERMISSION.employeeWrite) ? (
    <>
      <Button asChild variant="outline">
        <Link href={PEOPLE_PATHS.importJisr}>
          <FileUpIcon aria-hidden="true" />
          {t('list.import')}
        </Link>
      </Button>
      <Button asChild>
        <Link href={PEOPLE_PATHS.newEmployee}>
          <PlusIcon aria-hidden="true" />
          {t('list.add')}
        </Link>
      </Button>
    </>
  ) : null;
  const more = (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button type="button" variant="outline" size="icon" aria-label={t('list.pageMenu')}>
          <EllipsisVerticalIcon aria-hidden="true" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">
        <DropdownMenuItem onSelect={() => navigate(PEOPLE_PATHS.invitations)}>{t('invitations.title')}</DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
  const screen: ListScreen = { columns: shown, filters, order };
  const countsReady = counts.state.status === 'ready' ? counts.state.data : null;

  return (
    <>
      <PageHeader title={t('list.title')} subtitle={t('list.subtitle')} actions={<>{updateLink}{addButton}{more}</>} />
      {can(PERMISSION.employeeWrite) ? <DraftsLine /> : null}

      <div className="mb-4 flex flex-col gap-2">
        <ViewsMenu
          views={viewsState}
          appliedId={viewId}
          screen={screen}
          onApply={applyView}
          onDefault={applyDefault}
          onChanged={(saved, message) => {
            reloadViews();
            setViewGone(false);
            if (saved) {
              saveViewId(who, saved.id);
              go({ viewId: saved.id });
            } else {
              saveViewId(who, null);
              go({ viewId: null });
            }
            setSaid(t(`list.views.${message}`));
          }}
          onReload={reloadViews}
          companyWide={limited === false}
        />
        {viewGone ? (
          <InlineMessage tone="warning" role="alert">
            {t('list.views.gone')}
          </InlineMessage>
        ) : null}
        <p role="status" className="sr-only">
          {said}
        </p>
      </div>

      <section aria-label={t('list.cards.label')} className="mb-4">
        <CountCards filters={filters} counts={counts} onPress={(next) => applyFilters(pressCard(filters, next))} />
        {counts.state.status === 'failed' && state.status === 'ready' && state.data.limited ? <LimitedNote /> : null}
      </section>

      <section aria-label={t('list.filters')} className="mb-6 flex flex-col gap-4">
        <form role="search" onSubmit={onSearch} className="flex flex-wrap items-end gap-3">
          <Field label={t('list.search')} className="min-w-64 flex-1">
            {(control) => (
              <Input
                {...control}
                ref={searchBox}
                type="search"
                value={searchText}
                placeholder={t('list.searchPlaceholder')}
                onChange={(event) => setSearchText(event.target.value)}
              />
            )}
          </Field>
          <Button type="submit" variant="outline">
            <SearchIcon aria-hidden="true" />
            {t('list.search')}
          </Button>
        </form>
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
          <Field label={t('list.legalEntity')}>
            {(control) => (
              <Select {...control} value={filters.legal_entity_id} onChange={(event) => change({ legal_entity_id: event.target.value })}>
                <option value="">{t('list.all')}</option>
                {lookups.entities.map((entity) => (
                  <option key={entity.id} value={entity.id}>
                    {pick(entity.name_ar, entity.name_en)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
          <Field label={t('list.orgUnit')} hint={filters.org_unit_id ? t('list.orgUnitHint') : undefined}>
            {(control) => (
              <Select {...control} value={filters.org_unit_id} onChange={(event) => change({ org_unit_id: event.target.value })}>
                <option value="">{t('list.all')}</option>
                {lookups.units.map((unit) => (
                  <option key={unit.id} value={unit.id}>
                    {pick(unit.name_ar, unit.name_en)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
          <Field label={t('list.state.label')}>
            {(control) => (
              <Select
                {...control}
                value={filters.employment_state}
                onChange={(event) => change({ employment_state: event.target.value as EmployeeFilters['employment_state'] })}
              >
                <option value="">{t('list.all')}</option>
                {EMPLOYMENT_STATES.map((value) => (
                  <option key={value} value={value}>
                    {t(`list.state.${value}`)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
        </div>
        <div className="flex flex-wrap gap-2">
          <Button type="button" variant="outline" size="sm" className="max-sm:h-11" aria-expanded={moreOpen} onClick={() => setMoreOpen((open) => !open)}>
            <ListFilterIcon aria-hidden="true" />
            {moreCount > 0 ? t('list.moreActive', { n: moreCount }) : t('list.more')}
          </Button>
          {filtered ? (
            <Button ref={clearButton} variant="ghost" size="sm" className="max-sm:h-11" onClick={clearAll}>
              {t('list.clear')}
            </Button>
          ) : null}
        </div>
        {moreOpen ? (
          <MoreEmployeeFilters key={cleared} filters={filters} lookups={lookups} groups={groups} onChange={change}>
            {fields.length > 0 || filters.custom_filters ? (
              <FieldConditions fields={fields} applied={filters.custom_filters} onApply={(custom_filters) => change({ custom_filters })} />
            ) : null}
          </MoreEmployeeFilters>
        ) : null}
        <FilterChips filters={filters} lookups={lookups} groups={groups ?? []} onRemove={(chip) => applyFilters(withoutChip(filters, chip))} afterLast={afterLastChip} />
      </section>

      {dropped > 0 ? (
        <InlineMessage tone="info" role="status" className="mb-3">
          {t('list.colsDropped', { count: dropped })}
        </InlineMessage>
      ) : null}

      {state.status === 'loading' || recovering ? (
        <LoadingState lines={6} />
      ) : groupGone ? (
        <InlineMessage tone="warning" role="alert" className="flex flex-col items-start gap-3">
          <p>{t('list.groupGone')}</p>
          <Button type="button" variant="outline" size="sm" onClick={() => change({ group_id: '' })}>
            {t('list.groupGoneAction')}
          </Button>
        </InlineMessage>
      ) : refused ? (
        <InlineMessage tone="warning" role="alert" className="flex flex-col items-start gap-3">
          <p>{t(refused === 'personal' ? 'fields.list.personalRefused' : 'fields.list.fieldRefused')}</p>
          <Button type="button" variant="outline" size="sm" onClick={dropFields}>
            {t('fields.list.dropFields')}
          </Button>
        </InlineMessage>
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} />
      ) : state.data.items.length === 0 && pageIndex === 0 ? (
        filtered ? (
          <EmptyState
            icon={SearchIcon}
            title={t('list.noResultsTitle')}
            description={pressed && chipsOf(filters).length === 1 && !filters.q ? t(`list.cards.none.${pressed}`) : t('list.noResults')}
          />
        ) : (
          <EmptyState icon={UsersIcon} title={t('list.emptyTitle')} description={t('list.empty')} action={addButton} />
        )
      ) : (
        <>
          <div className="mb-3 flex flex-wrap items-start gap-2">
            <Button type="button" variant="outline" size="sm" className="max-sm:h-11" aria-expanded={choosing} onClick={() => setChoosing((open) => !open)}>
              <Columns3Icon aria-hidden="true" />
              {t('list.columns')}
            </Button>
            <ListDownload filters={filters} order={order} columns={shown} customColumns={customColumns} />
            <p role="status" className="self-center text-sm text-muted-foreground">
              {(() => {
                const from = pageIndex * pageSize + 1;
                const to = pageIndex * pageSize + state.data.items.length;
                const range = countsReady
                  ? t('list.rangeOf', { from, to, total: listTotal(filters, countsReady) })
                  : state.data.page.has_more
                    ? t('list.range', { from, to })
                    : t('list.total', { count: to });
                return isDefaultOrder(order)
                  ? range
                  : `${range} · ${t(order.descending ? 'list.sort.status_desc' : 'list.sort.status_asc', { column: sortLabel(order.sort) })}`;
              })()}
            </p>
            {choosing ? (
              <ColumnPanel
                columns={usable}
                offered={offered}
                labelOf={labelOf}
                hiddenGroups={[
                  { key: 'personal', label: t('list.colGroup.personal'), has: isPersonalColumn, locked: true },
                  { key: 'identity', label: t('list.colGroup.identity'), has: isIdentityColumn, locked: true },
                  { key: 'fields', label: t('fields.list.group'), has: isFieldColumn, max: COLUMNS_MAX, note: t('fields.list.columnsMax', { n: COLUMNS_MAX }) },
                ]}
                footnote={standard.some(isOnRequest) ? t('list.colAudited') : undefined}
                onChange={(next) => setColumns(next)}
                onReset={() => setColumns(DEFAULT_COLUMNS)}
              />
            ) : null}
          </div>
          <div
            className={cn('relative overflow-x-auto rounded-card border border-border', focusRingClasses)}
            role="region"
            aria-label={t('list.caption')}
            tabIndex={0}
          >
            <table className="w-full text-sm">
              <caption className="sr-only">{t('list.caption')}</caption>
              <thead className="bg-muted text-muted-foreground">
                <tr>
                  {/* With many columns the table scrolls sideways: the name stays in view where there is room. */}
                  <SortHeader label={t('list.col.NAME')} code={nameSortCode(locale)} order={order} onSort={sortBy} className="min-w-40 bg-muted md:sticky md:start-0" />
                  {shown.map((column) => (
                    <SortHeader
                      key={column}
                      label={labelOf(column)}
                      code={isListColumn(column) ? sortCodeOf(column) : null}
                      locked={isOnRequest(column)}
                      order={order}
                      onSort={sortBy}
                    />
                  ))}
                </tr>
              </thead>
              <tbody>
                {state.data.items.map((employee) => (
                  <tr key={employee.id} className="group border-t border-border hover:bg-accent">
                    <th scope="row" className={cn(thClasses, 'bg-background font-medium group-hover:bg-accent md:sticky md:start-0')}>
                      <Link
                        href={PEOPLE_PATHS.employee(employee.id)}
                        className="rounded-input text-primary underline-offset-4 outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring"
                      >
                        {pick(employee.full_name_ar, employee.full_name_en)}
                      </Link>
                      <bdi lang={otherLang} className="block text-xs font-normal text-muted-foreground">
                        {other(employee.full_name_ar, employee.full_name_en)}
                      </bdi>
                    </th>
                    {shown.map((column) => (
                      <td key={column} className={tdClasses}>
                        {cell(employee, column) ?? <NotSet />}
                      </td>
                    ))}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          <nav aria-label={t('list.pagination')} className="mt-4 flex flex-wrap items-center gap-3">
            {pageIndex > 0 || state.data.page.has_more ? (
              <>
                <Button variant="outline" disabled={pageIndex === 0} onClick={() => setCursors((c) => c.slice(0, -1))}>
                  {t('common.previous')}
                </Button>
                <span className="text-sm text-muted-foreground" aria-live="polite">
                  {t('common.pageN', { page: pageIndex + 1 })}
                </span>
                <Button
                  variant="outline"
                  disabled={!state.data.page.has_more}
                  onClick={() => {
                    const next = state.data.page.next_cursor;
                    if (next) setCursors((c) => [...c, next]);
                  }}
                >
                  {t('common.next')}
                </Button>
              </>
            ) : null}
            <Field label={t('list.pageSize')} className="ms-auto flex-row items-center gap-2">
              {(control) => (
                <Select
                  {...control}
                  className="w-24"
                  value={String(pageSize)}
                  onChange={({ target }) => {
                    setPageSize(Number(target.value) as PageSize);
                    setCursors([undefined]);
                  }}
                >
                  {PAGE_SIZES.map((size) => (
                    <option key={size} value={size}>
                      {size}
                    </option>
                  ))}
                </Select>
              )}
            </Field>
          </nav>
        </>
      )}
    </>
  );
}
