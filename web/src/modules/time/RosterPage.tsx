import {
  CalendarRangeIcon,
  ChevronLeftIcon,
  ChevronRightIcon,
  EllipsisVerticalIcon,
  FileDownIcon,
  FileSpreadsheetIcon,
  PrinterIcon,
  SendIcon,
  Trash2Icon,
  UsersIcon,
} from 'lucide-react';
import { type KeyboardEvent, useEffect, useMemo, useRef, useState } from 'react';
import { Link, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogTitle } from '@/components/ui/dialog';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { CheckboxField, FilterTabs, LoadMore, Notice, usePick } from '@/modules/approvals/approvalsUi';
import { peopleApi } from '@/modules/people/peopleApi';
import { reportsApi } from '@/modules/reports/reportsApi';
import { useRequestsOutcomeText } from './AffectedRequests';
import { AssignDialog, type AssignTarget } from './AssignDialog';
import { TIME_PATHS, readRosterLink } from './paths';
import { PublishDialog } from './PublishDialog';
import { RosterImportDialog } from './RosterImportDialog';
import { DayCounts, RosterViewFields, useGroupHeader, useGroupName, useWorkLocations } from './RosterTools';
import { type RosterSection, dayCountsByDate, rosterSections } from './rosterToolsModel';
import { MAX_SCOPE_EMPLOYEES, type RosterFilters, type RosterViewFilters, scheduleApi } from './scheduleApi';
import {
  NO_ROSTER_FILTERS,
  ROSTER_VIEWS,
  type RosterView,
  cellKey,
  cellKind,
  datesBetween,
  isoWeekday,
  readSavedFilters,
  rosterRange,
  saveFilters,
  selectionSummary,
  stepAnchor,
} from './scheduleModel';
import type { Roster, RosterDayCount, RosterDraft, RosterRow, ScheduleDay, WorkPattern } from './scheduleTypes';
import {
  ConfirmDialog,
  PatternSwatch,
  RefusalMessage,
  callNoContent,
  downloadText,
  safeLocalStorage,
  useClock,
  useDayText,
  useIsWide,
  usePatterns,
} from './scheduleUi';
import { useScheduleTranslation } from './useScheduleTranslation';

type CellRef = { row: RosterRow; day: ScheduleDay };
type Pending =
  | { kind: 'remove'; ref: CellRef; draft: RosterDraft }
  | { kind: 'unpublish'; ref: CellRef; assignmentId: string }
  | { kind: 'discard' }
  | null;

/** The roster rows loaded so far (cursor pages of 50) for one query. */
interface Loaded {
  first: Roster;
  rows: RosterRow[];
  cursor: string | null;
}

/** `/time/roster` — the resolved published schedule per person and day, with the draft on top (spec ux/07 §3). */
export function RosterPage() {
  const { t } = useScheduleTranslation();
  const client = useApiClient();
  const pick = usePick();
  const dates = useDateFormatters();
  const permissions = usePermissions();
  const today = useTodayCivilDate();
  const search = useLocationSearch();
  const wide = useIsWide();
  const canAssign = permissions.can(PERMISSION.timeRosterAssign);
  const canPublish = permissions.can(PERMISSION.timeRosterPublish);
  const canChangePast = permissions.can(PERMISSION.timeRosterChangePast);
  const canManagePatterns = permissions.can(PERMISSION.timeShiftManage);

  const [view, setView] = useState<RosterView>('week');
  const [link] = useState(() => readRosterLink(search));
  const [anchor, setAnchor] = useState(link.date ?? today);
  const [filters, setFilters] = useState(() => {
    const stored = readSavedFilters(safeLocalStorage());
    // A link to one person must find him whatever was filtered last time.
    const saved = link.q ? { ...NO_ROSTER_FILTERS, group_by: stored.group_by } : stored;
    const fromLink = new URLSearchParams(search).get('pattern');
    return { ...saved, shift_id: fromLink && /^[0-9a-f-]{36}$/i.test(fromLink) ? fromLink : saved.shift_id };
  });
  const [query, setQuery] = useState(link.q);
  const [typed, setTyped] = useState(link.q);
  const [showDraft, setShowDraft] = useState(canAssign);
  const [version, setVersion] = useState(0);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [selectMode, setSelectMode] = useState(false);
  const [menu, setMenu] = useState<CellRef | null>(null);
  const [assign, setAssign] = useState<AssignTarget | null>(null);
  const [publishScope, setPublishScope] = useState<{ from: string; to: string; employee_ids?: string[] } | null>(null);
  const [pending, setPending] = useState<Pending>(null);
  const [importOpen, setImportOpen] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const requestsText = useRequestsOutcomeText();
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [loaded, setLoaded] = useState<Loaded | null>(null);

  const patterns = usePatterns({ includeInactive: true });
  const entities = useApiLoad(() => reportsApi.legalEntities(client), [client]);
  const units = useApiLoad(() => peopleApi.listOrgUnits(client), [client]);
  const entityList = entities.state.status === 'ready' ? entities.state.data.items.map((item) => ({ id: item.id, name: pick(item.name_ar, item.name_en) })) : [];
  const unitList = units.state.status === 'ready' ? units.state.data.items.map((item) => ({ id: item.id, name: pick(item.name_ar, item.name_en) })) : [];
  const locationList = useWorkLocations();
  const groupName = useGroupName(filters.group_by, unitList, locationList);
  const groupHeader = useGroupHeader(groupName);

  useEffect(() => {
    const id = window.setTimeout(() => setQuery(typed.trim()), 300);
    return () => window.clearTimeout(id);
  }, [typed]);

  useEffect(() => saveFilters(safeLocalStorage(), filters), [filters]);

  const range = rosterRange(view, anchor);
  const rosterFilters: RosterFilters = {
    legal_entity_id: filters.legal_entity_id || undefined,
    org_unit_id: filters.org_unit_id || undefined,
    shift_id: filters.shift_id || undefined,
    q: query || undefined,
    work_location_id: filters.work_location_id || undefined,
    unassigned: filters.unassigned || undefined,
  };
  // The roster read alone takes the grouping (T-0262 S1).
  const viewFilters: RosterViewFilters = { ...rosterFilters, group_by: filters.group_by || undefined };
  // Publish and discard cover the drafts of the filter the roster shows (the search box is not a scope).
  const scopeFilters = {
    legal_entity_id: rosterFilters.legal_entity_id ?? null,
    org_unit_id: rosterFilters.org_unit_id ?? null,
    shift_id: rosterFilters.shift_id ?? null,
    work_location_id: rosterFilters.work_location_id ?? null,
    unassigned: rosterFilters.unassigned ?? null,
  };
  // With either filter the server leaves drafts made for a whole org unit out of the scope.
  const unitDraftsLeftOut = Boolean(filters.work_location_id || filters.unassigned);
  const anyFilter = Boolean(filters.legal_entity_id || filters.org_unit_id || filters.shift_id || unitDraftsLeftOut);
  const includeDrafts = canAssign && showDraft;
  const first = useApiLoad(
    () => scheduleApi.roster(client, { ...viewFilters, ...range, include_drafts: includeDrafts }),
    [client, range.from, range.to, JSON.stringify(viewFilters), includeDrafts, version],
  );

  useEffect(() => {
    if (first.state.status === 'ready') {
      const data = first.state.data;
      setLoaded({ first: data, rows: data.items, cursor: data.page.has_more ? (data.page.next_cursor ?? null) : null });
    } else if (first.state.status === 'loading') {
      setSelected(new Set());
    }
  }, [first.state]);

  const [moreBusy, setMoreBusy] = useState(false);
  const [moreFailure, setMoreFailure] = useState<ApiFailure | null>(null);
  async function loadMore() {
    if (!loaded?.cursor) return;
    setMoreBusy(true);
    setMoreFailure(null);
    const outcome = await callApi(() =>
      scheduleApi.roster(client, { ...viewFilters, ...range, include_drafts: includeDrafts, cursor: loaded.cursor ?? undefined }),
    );
    setMoreBusy(false);
    if (!outcome.ok) {
      setMoreFailure(outcome.failure);
      return;
    }
    setLoaded({
      first: loaded.first,
      rows: [...loaded.rows, ...outcome.data.items],
      cursor: outcome.data.page.has_more ? (outcome.data.page.next_cursor ?? null) : null,
    });
  }

  const rows = useMemo(() => loaded?.rows ?? [], [loaded]);
  const sections = useMemo(() => rosterSections(rows, loaded?.first.groups ?? [], filters.group_by), [rows, loaded, filters.group_by]);
  const counts = useMemo(() => dayCountsByDate(loaded?.first.day_counts ?? []), [loaded]);
  const names = useMemo(() => new Map(rows.map((row) => [row.employee_id, pick(row.full_name_ar, row.full_name_en)])), [rows, pick]);
  const employeeName = (id: string) => names.get(id) ?? t('common.unknownEmployee');
  const unitName = (id: string) => unitList.find((unit) => unit.id === id)?.name ?? t('common.unknownEmployee');
  const rangeLabel = t('common.range', { from: dates.civil(range.from), to: dates.civil(range.to) });
  // The scope has no `q`: with a search, publish and discard name the people of the whole search result (u769-2).
  // Not all of it loaded, or more than the server takes → neither, until the rest is shown or the search cleared.
  const searching = Boolean(query);
  const searchIds = searching ? rows.map((row) => row.employee_id) : undefined;
  const searchScopeBlocked =
    searching && (first.state.status !== 'ready' || !loaded || Boolean(loaded.cursor) || rows.length > MAX_SCOPE_EMPLOYEES);
  const reload = () => setVersion((n) => n + 1);

  function changed(text: string) {
    setNotice(text);
    setFailure(null);
    reload();
  }

  async function makeRest(ref: CellRef) {
    if (ref.day.date < today) {
      setMenu(null);
      setAssign({ employeeIds: [ref.row.employee_id], from: ref.day.date, to: ref.day.date, kind: 'temporary', restDay: true });
      return;
    }
    const outcome = await callApi(() =>
      scheduleApi.createChanges(client, {
        employee_ids: [ref.row.employee_id],
        kind: 'TEMPORARY',
        rest_day: true,
        from: ref.day.date,
        to: ref.day.date,
      }),
    );
    setMenu(null);
    if (outcome.ok) changed(t('roster.menu.restAdded'));
    else setFailure(outcome.failure);
  }

  async function exportCsv() {
    setFailure(null);
    const outcome = await callApi(() => scheduleApi.exportRoster(client, { ...rosterFilters, ...range }));
    if (!outcome.ok) {
      setFailure(outcome.failure);
      return;
    }
    downloadText(outcome.data.file_name, outcome.data.content, outcome.data.content_type || 'text/csv');
    setNotice(t('roster.menu.exported', { name: outcome.data.file_name }));
  }

  function toggle(keys: string[], on?: boolean) {
    setSelected((previous) => {
      const next = new Set(previous);
      const add = on ?? keys.some((key) => !next.has(key));
      for (const key of keys) {
        if (add) next.add(key);
        else next.delete(key);
      }
      return next;
    });
  }

  function openBulk() {
    const summary = selectionSummary(selected);
    if (!summary) return;
    setAssign({ employeeIds: summary.employeeIds, from: summary.from < today && !canChangePast ? today : summary.from, to: summary.to === summary.from ? undefined : summary.to });
  }

  const header = (
    <PageHeader
      title={t('roster.title')}
      subtitle={t('roster.subtitle')}
      actions={
        <div className="flex flex-wrap items-center gap-2">
          {canAssign ? (
            <Button type="button" variant="outline" onClick={() => setImportOpen(true)}>
              <FileSpreadsheetIcon aria-hidden="true" />
              {t('roster.menu.import')}
            </Button>
          ) : null}
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <Button type="button" variant="outline" aria-label={t('roster.menu.page')}>
                <EllipsisVerticalIcon aria-hidden="true" />
                <span className="sm:hidden">{t('roster.menu.page')}</span>
              </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end">
              <DropdownMenuItem onSelect={() => void exportCsv()}>
                <FileDownIcon aria-hidden="true" />
                {t('roster.menu.export')}
              </DropdownMenuItem>
              <DropdownMenuItem onSelect={() => window.print()}>
                <PrinterIcon aria-hidden="true" />
                {t('roster.menu.print')}
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
        </div>
      }
    />
  );

  const draftChanges = loaded?.first.draft_changes ?? 0;
  const draftPeople = loaded?.first.draft_employees ?? 0;

  return (
    <>
      {header}
      <p className="mb-2 hidden text-lg font-semibold print:block">{t('roster.printTitle', { range: rangeLabel })}</p>
      <div className="mb-4 flex flex-col gap-3 print:hidden">
        <div className="flex flex-wrap items-center gap-2">
          <Button type="button" variant="outline" size="sm" onClick={() => setAnchor(stepAnchor(view, anchor, -1))}>
            <ChevronRightIcon className="ltr:rotate-180" aria-hidden="true" />
            {t('roster.prev')}
          </Button>
          <h2 className="min-w-0 flex-1 text-center text-sm font-semibold sm:text-base" aria-live="polite">
            <span className="sr-only">{t('roster.rangeTitle', { range: '' })}</span>
            {rangeLabel}
          </h2>
          <Button type="button" variant="outline" size="sm" onClick={() => setAnchor(stepAnchor(view, anchor, 1))}>
            {t('roster.next')}
            <ChevronLeftIcon className="ltr:rotate-180" aria-hidden="true" />
          </Button>
          <Button type="button" variant="ghost" size="sm" onClick={() => setAnchor(today)}>
            {t('roster.today')}
          </Button>
        </div>
        <div role="group" aria-label={t('roster.filter.label')} className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-4">
          <Field label={t('roster.view.label')}>
            {(control) => (
              <Select {...control} name="view" value={view} onChange={(event) => setView(event.target.value as RosterView)}>
                {ROSTER_VIEWS.map((item) => (
                  <option key={item} value={item}>
                    {t(`roster.view.${item}`)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
          <Field label={t('roster.filter.entity')}>
            {(control) => (
              <Select {...control} name="legal_entity_id" value={filters.legal_entity_id} onChange={(event) => setFilters({ ...filters, legal_entity_id: event.target.value })}>
                <option value="">{t('roster.filter.all')}</option>
                {entityList.map((item) => (
                  <option key={item.id} value={item.id}>
                    {item.name}
                  </option>
                ))}
              </Select>
            )}
          </Field>
          <Field label={t('roster.filter.unit')} hint={t('roster.filter.unitHint')}>
            {(control) => (
              <Select {...control} name="org_unit_id" value={filters.org_unit_id} onChange={(event) => setFilters({ ...filters, org_unit_id: event.target.value })}>
                <option value="">{t('roster.filter.all')}</option>
                {unitList.map((item) => (
                  <option key={item.id} value={item.id}>
                    {item.name}
                  </option>
                ))}
              </Select>
            )}
          </Field>
          <Field label={t('roster.filter.pattern')}>
            {(control) => (
              <Select {...control} name="shift_id" value={filters.shift_id} onChange={(event) => setFilters({ ...filters, shift_id: event.target.value })}>
                <option value="">{t('roster.filter.all')}</option>
                {patterns.list.map((pattern) => (
                  <option key={pattern.id} value={pattern.id}>
                    {pick(pattern.name_ar, pattern.name_en)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
          <Field label={t('roster.filter.search')}>
            {(control) => <Input {...control} type="search" name="q" value={typed} onChange={(event) => setTyped(event.target.value)} />}
          </Field>
          <RosterViewFields filters={filters} locations={locationList} onChange={(patch) => setFilters({ ...filters, ...patch })} />
        </div>
        <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
          <div className="flex flex-col">
            <CheckboxField name="unassigned" label={t('roster.filter.unassigned')} checked={filters.unassigned} onChange={(unassigned) => setFilters({ ...filters, unassigned })} />
            <p className="text-xs text-muted-foreground">{t('roster.filter.unassignedHint')}</p>
          </div>
          {anyFilter ? (
            <Button type="button" variant="ghost" size="sm" onClick={() => setFilters({ ...NO_ROSTER_FILTERS, group_by: filters.group_by })}>
              {t('roster.filter.clear')}
            </Button>
          ) : null}
        </div>
        <div className="flex flex-wrap items-center gap-x-4 gap-y-2 text-xs text-muted-foreground">
          {canAssign ? (
            <label className="flex min-h-(--control-height) items-center gap-2 text-sm font-medium text-foreground">
              <input type="checkbox" name="show_draft" className="size-4 accent-primary" checked={showDraft} onChange={(event) => setShowDraft(event.target.checked)} />
              {t('roster.show_draft')}
            </label>
          ) : null}
          <ul aria-label={t('roster.legend.label')} className="flex flex-wrap gap-x-4 gap-y-1">
            <li>{t('roster.legend.published')}</li>
            <li>{t('roster.legend.temp')}</li>
            {canAssign && showDraft ? <li>{t('roster.legend.draft')}</li> : null}
          </ul>
        </div>
        {canAssign && !showDraft ? <p className="text-xs text-muted-foreground">{t('roster.draftHiddenNote')}</p> : null}
      </div>
      <Notice text={notice} />
      {failure ? (
        <div className="mb-4">
          <RosterRefusal failure={failure} />
        </div>
      ) : null}

      {first.state.status === 'failed' ? (
        <ApiFailureState failure={first.state.failure} onRetry={first.reload} />
      ) : first.state.status === 'loading' || !loaded ? (
        <RosterSkeleton days={datesBetween(range.from, range.to).length} />
      ) : rows.length === 0 ? (
        patterns.load.state.status === 'ready' && patterns.list.length === 0 ? (
          <EmptyState
            icon={CalendarRangeIcon}
            title={t('roster.emptyTitle')}
            description={t('roster.empty.no_patterns')}
            action={
              canManagePatterns ? (
                <Button asChild>
                  <Link href={TIME_PATHS.patterns}>{t('roster.empty.no_patternsLink')}</Link>
                </Button>
              ) : undefined
            }
          />
        ) : (
          <EmptyState icon={UsersIcon} title={t('roster.emptyTitle')} description={t('roster.empty.filter')} />
        )
      ) : (
        <>
          {canAssign && selected.size > 0 ? (
            <div className="mb-3 flex flex-wrap items-center gap-2 rounded-input border border-border bg-muted px-3 py-2 text-sm print:hidden" role="status">
              <span>{t('roster.selection', { count: selected.size })}</span>
              <Button type="button" size="sm" onClick={openBulk}>
                {t('roster.bulk', { n: selectionSummary(selected)?.employeeIds.length ?? 0 })}
              </Button>
              <Button type="button" size="sm" variant="ghost" onClick={() => setSelected(new Set())}>
                {t('roster.bulkClear')}
              </Button>
            </div>
          ) : null}
          {wide ? (
            <RosterGrid
              sections={sections}
              grouped={Boolean(filters.group_by)}
              groupHeader={groupHeader}
              counts={counts}
              dates={datesBetween(range.from, range.to)}
              today={today}
              caption={t('roster.caption', { range: rangeLabel })}
              showDraft={includeDrafts}
              patterns={patterns.byId}
              selected={selected}
              canSelect={canAssign}
              onToggle={toggle}
              onOpen={(ref) => setMenu(ref)}
            />
          ) : (
            <RosterLists
              sections={sections}
              grouped={Boolean(filters.group_by)}
              groupHeader={groupHeader}
              counts={counts}
              dates={datesBetween(range.from, range.to)}
              today={today}
              showDraft={includeDrafts}
              patterns={patterns.byId}
              selected={selected}
              canSelect={canAssign}
              selectMode={selectMode}
              onSelectMode={setSelectMode}
              onToggle={toggle}
              onOpen={(ref) => setMenu(ref)}
            />
          )}
          {counts.size > 0 ? <p className="mt-2 text-xs text-muted-foreground">{t('roster.counts.note')}</p> : null}
          <LoadMore hasMore={Boolean(loaded.cursor)} loading={moreBusy} failure={moreFailure} onClick={() => void loadMore()} />
        </>
      )}

      {includeDrafts && draftChanges > 0 ? (
        <div className="sticky bottom-0 z-10 mt-4 flex flex-col gap-2 rounded-card border border-dashed border-primary bg-card px-4 py-3 shadow-lg sm:flex-row sm:flex-wrap sm:items-center sm:justify-between print:hidden" role="region" aria-label={t('roster.cell.draft')}>
          <p className="text-sm font-medium">
            {t('roster.draft_bar', {
              changes: t('roster.draftChanges', { count: draftChanges }),
              people: t('common.employees', { count: draftPeople }),
              range: rangeLabel,
            })}
          </p>
          <div className="flex flex-wrap gap-2">
            {canPublish ? (
              <Button type="button" disabled={searchScopeBlocked} onClick={() => setPublishScope({ from: range.from, to: range.to })}>
                <SendIcon aria-hidden="true" />
                {t('roster.review_publish')}
              </Button>
            ) : null}
            <Button type="button" variant="outline" disabled={searchScopeBlocked} onClick={() => setPending({ kind: 'discard' })}>
              <Trash2Icon aria-hidden="true" />
              {t('roster.discard')}
            </Button>
          </div>
          {searchScopeBlocked ? <p className="text-xs text-muted-foreground sm:basis-full">{t('roster.searchScopeBlocked')}</p> : null}
        </div>
      ) : null}

      {menu ? (
        <CellMenu
          cell={menu}
          today={today}
          patterns={patterns.byId}
          canAssign={canAssign}
          canPublish={canPublish}
          canChangePast={canChangePast}
          onClose={() => setMenu(null)}
          onAssign={() => {
            setMenu(null);
            setAssign({ employeeIds: [menu.row.employee_id], from: menu.day.date });
          }}
          onMakeRest={() => void makeRest(menu)}
          onRemove={(draft) => {
            setMenu(null);
            setPending({ kind: 'remove', ref: menu, draft });
          }}
          onUnpublish={(assignmentId) => {
            setMenu(null);
            setPending({ kind: 'unpublish', ref: menu, assignmentId });
          }}
        />
      ) : null}
      {assign ? (
        <AssignDialog
          target={assign}
          patterns={patterns.list}
          units={unitList}
          employeeName={employeeName}
          today={today}
          canPublish={canPublish}
          canChangePast={canChangePast}
          canCustomTimes={canManagePatterns}
          onClose={() => setAssign(null)}
          onAdded={(result) => {
            setAssign(null);
            changed(t('roster.added'));
            if (result.publish) {
              setPublishScope({ from: result.from, to: result.to, employee_ids: result.employeeIds.length > 0 ? result.employeeIds : undefined });
            }
          }}
        />
      ) : null}
      {publishScope ? (
        <PublishDialog
          scope={{ ...publishScope, ...scopeFilters, employee_ids: publishScope.employee_ids ?? searchIds }}
          patterns={patterns.byId}
          employeeName={employeeName}
          unitName={unitName}
          unitDraftsLeftOut={unitDraftsLeftOut}
          searchNarrowed={searching && !publishScope.employee_ids}
          onClose={() => setPublishScope(null)}
          onPublished={(text) => {
            setPublishScope(null);
            changed(text);
          }}
        />
      ) : null}
      {importOpen ? (
        <RosterImportDialog
          canPublish={canPublish}
          onClose={(end) => {
            setImportOpen(false);
            if (end.goTo) setAnchor(end.goTo);
            if (end.reread) {
              // The file's rows are drafts: they show only with the draft on.
              setShowDraft(true);
              changed(t('rosterImport.inRoster'));
            }
          }}
        />
      ) : null}
      {pending?.kind === 'discard' ? (
        <ConfirmDialog
          title={t('roster.discardTitle')}
          confirmLabel={t('roster.discard')}
          destructive
          onClose={() => setPending(null)}
          onConfirm={async () => {
            const outcome = await callApi(() =>
              scheduleApi.discardDrafts(client, { ...range, ...scopeFilters, employee_ids: searchIds }),
            );
            if (!outcome.ok) return outcome.failure;
            setPending(null);
            changed(t('roster.discarded', { count: outcome.data.discarded }));
            return null;
          }}
        >
          <p>{t('roster.discardConfirm')}</p>
          {unitDraftsLeftOut ? (
            <InlineMessage role="status">{t('roster.discardUnitDraftsNote')}</InlineMessage>
          ) : null}
          {searching ? <InlineMessage>{t('roster.discardSearchScopeNote')}</InlineMessage> : null}
        </ConfirmDialog>
      ) : null}
      {pending?.kind === 'remove' ? (
        <ConfirmDialog
          title={t('roster.menu.removeTitle')}
          confirmLabel={t('roster.cell.remove')}
          destructive
          onClose={() => setPending(null)}
          onConfirm={async () => {
            const outcome = await callNoContent(() => scheduleApi.deleteChange(client, pending.draft.assignment_id));
            if (outcome) return outcome;
            setPending(null);
            changed(t('roster.menu.removed'));
            return null;
          }}
        >
          <p>{t('roster.menu.removeConfirm')}</p>
        </ConfirmDialog>
      ) : null}
      {pending?.kind === 'unpublish' ? (
        <ConfirmDialog
          title={t('roster.menu.unpublishTitle')}
          confirmLabel={t('publish.unpublish')}
          onClose={() => setPending(null)}
          onConfirm={async () => {
            const outcome = await callApi(() => scheduleApi.unpublish(client, [pending.assignmentId]));
            if (!outcome.ok) return outcome.failure;
            setPending(null);
            changed([t('roster.menu.unpublished'), ...requestsText(outcome.data)].join(' '));
            return null;
          }}
        >
          <p>{t('roster.menu.unpublishConfirm')}</p>
        </ConfirmDialog>
      ) : null}
    </>
  );
}

/** Refusals of roster actions: past day / locked payroll month get their own sentence (D4). */
function RosterRefusal({ failure }: { failure: ApiFailure }) {
  const { t } = useScheduleTranslation();
  const codes = [failure.code, ...failure.details.map((detail) => detail.code)];
  if (codes.includes('PAST_DATE')) return <InlineMessage tone="danger" role="alert">{t('roster.past_locked')}</InlineMessage>;
  if (codes.includes('PAYROLL_LOCKED')) return <InlineMessage tone="danger" role="alert">{t('roster.payroll_locked')}</InlineMessage>;
  return <RefusalMessage failure={failure} />;
}

function RosterSkeleton({ days }: { days: number }) {
  const { t } = useScheduleTranslation();
  return <LoadingState lines={Math.min(8, Math.max(4, Math.ceil(days / 2)))} label={t('roster.title')} />;
}

/** Text of a draft change (always says «مسودة» in words, never colour alone). */
function useDraftText() {
  const { t } = useScheduleTranslation();
  const pick = usePick();
  return (draft: RosterDraft, patterns: ReadonlyMap<string, WorkPattern>) => {
    const pattern = draft.shift_id ? patterns.get(draft.shift_id) : undefined;
    const value = draft.rest_day ? t('roster.cell.rest') : pattern ? pick(pattern.name_ar, pattern.name_en) : t('roster.cell.custom');
    return draft.kind === 'TEMPORARY' ? `${t('roster.cell.temp')}: ${value}` : value;
  };
}

/** One cell's published value + its draft, as shown inside grid cells and list rows. */
function CellBody({ day, showDraft, patterns, compact = false }: { day: ScheduleDay; showDraft: boolean; patterns: ReadonlyMap<string, WorkPattern>; compact?: boolean }) {
  const { t } = useScheduleTranslation();
  const dayText = useDayText();
  const draftText = useDraftText();
  const kind = cellKind(day);
  const muted = kind === 'rest' || kind === 'holiday' || kind === 'none' || kind === 'leave';
  return (
    <span className="flex min-w-0 flex-col gap-1">
      <span className={cn('flex min-w-0 items-center gap-1', muted && 'text-muted-foreground')}>
        {kind === 'pattern' || kind === 'temp' || kind === 'open' ? <PatternSwatch color={day.color} /> : null}
        {kind === 'temp' ? <span aria-hidden="true">◆</span> : null}
        <span className={cn(compact && 'truncate')}>{dayText(day, { withTimes: !compact })}</span>
      </span>
      {day.ramadan ? <span className="text-xs text-muted-foreground">{t('roster.cell.ramadan')}</span> : null}
      {showDraft && day.draft ? (
        <span className="rounded-input border border-dashed border-foreground/60 px-1 py-0.5 text-xs">
          <span aria-hidden="true">⬚ </span>
          {t('roster.cell.draftValue', { value: draftText(day.draft, patterns) })}
        </span>
      ) : null}
    </span>
  );
}

function useCellName() {
  const { t } = useScheduleTranslation();
  const pick = usePick();
  const dates = useDateFormatters();
  const dayText = useDayText();
  const draftText = useDraftText();
  return (row: RosterRow, day: ScheduleDay, showDraft: boolean, patterns: ReadonlyMap<string, WorkPattern>) => {
    const base = {
      employee: pick(row.full_name_ar, row.full_name_en),
      date: `${t(`weekday.${isoWeekday(day.date)}`)} ${dates.civil(day.date)}`,
      value: dayText(day),
    };
    return showDraft && day.draft ? t('roster.cell.nameDraft', { ...base, draft: draftText(day.draft, patterns) }) : t('roster.cell.name', base);
  };
}

/** Desktop grid: `role=grid`, arrows move (RTL: ← = next day), Enter opens the cell menu, Space selects. */
function RosterGrid({
  sections,
  grouped,
  groupHeader,
  counts,
  dates,
  today,
  caption,
  showDraft,
  patterns,
  selected,
  canSelect,
  onToggle,
  onOpen,
}: {
  sections: RosterSection[];
  /** Group header rows (T-0262 S1) between the sections. */
  grouped: boolean;
  groupHeader: (section: RosterSection) => string;
  counts: ReadonlyMap<string, RosterDayCount>;
  dates: string[];
  today: string;
  caption: string;
  showDraft: boolean;
  patterns: ReadonlyMap<string, WorkPattern>;
  selected: ReadonlySet<string>;
  canSelect: boolean;
  onToggle: (keys: string[], on?: boolean) => void;
  onOpen: (ref: CellRef) => void;
}) {
  const { t, i18n } = useScheduleTranslation();
  const pick = usePick();
  const formatters = useDateFormatters();
  const cellName = useCellName();
  const [active, setActive] = useState({ row: 0, col: 0 });
  const gridRef = useRef<HTMLTableElement>(null);
  const rtl = i18n.dir() === 'rtl';
  const rows = sections.flatMap((section) => section.rows);
  const hasCounts = counts.size > 0;
  const headerRows = 1 + (hasCounts ? 1 : 0) + (grouped ? sections.length : 0);

  function focusCell(row: number, col: number) {
    const r = Math.max(0, Math.min(rows.length - 1, row));
    const c = Math.max(0, Math.min(dates.length - 1, col));
    setActive({ row: r, col: c });
    gridRef.current?.querySelector<HTMLElement>(`[data-cell="${r}-${c}"]`)?.focus();
    return { r, c };
  }

  function onKeyDown(event: KeyboardEvent, row: number, col: number) {
    const next = rtl ? { ArrowLeft: 1, ArrowRight: -1 } : { ArrowLeft: -1, ArrowRight: 1 };
    const moves: Record<string, [number, number]> = {
      ArrowLeft: [row, col + next.ArrowLeft],
      ArrowRight: [row, col + next.ArrowRight],
      ArrowDown: [row + 1, col],
      ArrowUp: [row - 1, col],
      Home: [row, 0],
      End: [row, dates.length - 1],
    };
    const move = moves[event.key];
    if (move) {
      event.preventDefault();
      const target = focusCell(move[0], move[1]);
      if (event.shiftKey && canSelect) {
        onToggle([cellKey(rows[row]!.employee_id, dates[col]!), cellKey(rows[target.r]!.employee_id, dates[target.c]!)], true);
      }
      return;
    }
    if (event.key === 'Enter') {
      event.preventDefault();
      onOpen({ row: rows[row]!, day: rows[row]!.days[col]! });
      return;
    } else if (event.key === ' ' && canSelect) {
      event.preventDefault();
      onToggle([cellKey(rows[row]!.employee_id, dates[col]!)]);
    }
  }

  return (
    <div className="overflow-x-auto rounded-card border border-border" role="region" aria-label={caption} tabIndex={-1}>
      <table ref={gridRef} role="grid" aria-label={caption} aria-rowcount={rows.length + headerRows} className="w-full border-collapse text-sm">
        <thead className="bg-muted text-muted-foreground">
          <tr>
            <th scope="col" className="sticky start-0 z-10 min-w-44 bg-muted px-3 py-2 text-start font-medium">
              {t('roster.col.employee')}
            </th>
            {dates.map((date) => {
              const weekday = isoWeekday(date);
              const keys = rows.map((row) => cellKey(row.employee_id, date));
              const label = (
                <>
                  <span className="block">{t(`weekdayShort.${weekday}`)}</span>
                  <span className="block tabular-nums">{Number(date.slice(8))}</span>
                </>
              );
              return (
                <th key={date} scope="col" title={formatters.civil(date)} className={cn('min-w-28 px-2 py-2 text-center font-medium', date === today && 'text-primary')}>
                  {canSelect ? (
                    <button type="button" className="w-full rounded-input hover:bg-card" aria-label={t('roster.selectDay', { day: `${t(`weekday.${weekday}`)} ${formatters.civil(date)}` })} onClick={() => onToggle(keys)}>
                      {label}
                    </button>
                  ) : (
                    label
                  )}
                </th>
              );
            })}
          </tr>
          {hasCounts ? (
            <tr className="border-t border-border">
              <th scope="row" className="sticky start-0 z-10 bg-muted px-3 py-2 text-start text-xs font-medium">
                {t('roster.counts.row')}
              </th>
              {dates.map((date) => (
                <th key={date} scope="col" className="px-2 py-2 text-start align-top font-normal">
                  <DayCounts count={counts.get(date)} label={t('roster.counts.day', { date: formatters.civil(date) })} />
                </th>
              ))}
            </tr>
          ) : null}
        </thead>
        {sections.map((section, sectionIndex) => {
          const offset = sections.slice(0, sectionIndex).reduce((sum, previous) => sum + previous.rows.length, 0);
          return (
            <tbody key={section.id ?? `none-${sectionIndex}`}>
              {grouped ? (
                <tr className="border-t border-border bg-muted/60">
                  <th scope="rowgroup" colSpan={dates.length + 1} className="px-3 py-2 text-start text-sm font-semibold">
                    <span className="sticky start-3">{groupHeader(section)}</span>
                  </th>
                </tr>
              ) : null}
              {section.rows.map((row, index) => {
                const r = offset + index;
                const name = pick(row.full_name_ar, row.full_name_en);
                const rowKeys = row.days.map((day) => cellKey(row.employee_id, day.date));
                return (
                  <tr key={row.employee_id} className="border-t border-border">
                    <th scope="row" className="sticky start-0 z-10 bg-card px-3 py-2 text-start align-top font-medium">
                      <span className="flex items-start gap-2">
                        {canSelect ? (
                          <input
                            type="checkbox"
                            className="mt-1 size-4 accent-primary"
                            aria-label={t('roster.selectRow', { name })}
                            checked={rowKeys.every((key) => selected.has(key))}
                            onChange={(event) => onToggle(rowKeys, event.target.checked)}
                          />
                        ) : null}
                        <span>
                          {name}
                          <span className="block text-xs font-normal text-muted-foreground">{row.employee_code}</span>
                        </span>
                      </span>
                    </th>
                    {row.days.map((day, c) => {
                      const key = cellKey(row.employee_id, day.date);
                      const isSelected = selected.has(key);
                      const past = day.date < today;
                      return (
                        <td
                          key={day.date}
                          role="gridcell"
                          data-cell={`${r}-${c}`}
                          tabIndex={active.row === r && active.col === c ? 0 : -1}
                          aria-selected={canSelect ? isSelected : undefined}
                          aria-label={cellName(row, day, showDraft, patterns)}
                          onFocus={() => setActive({ row: r, col: c })}
                          onKeyDown={(event) => onKeyDown(event, r, c)}
                          onClick={(event) => (event.shiftKey && canSelect ? onToggle([key]) : onOpen({ row, day }))}
                          className={cn(
                            'cursor-pointer border-s border-border px-2 py-2 align-top text-xs outline-none hover:bg-muted focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset',
                            past && 'bg-muted/40',
                            showDraft && day.draft && 'bg-card',
                            isSelected && 'bg-accent ring-2 ring-primary ring-inset',
                          )}
                        >
                          <CellBody day={day} showDraft={showDraft} patterns={patterns} compact />
                          {isSelected ? <span className="sr-only">{t('roster.cell.selected')}</span> : null}
                        </td>
                      );
                    })}
                  </tr>
                );
              })}
            </tbody>
          );
        })}
      </table>
    </div>
  );
}

/** Phone (< 768 px, D5): «عرض اليوم» = a date strip + everyone on that day; «عرض الموظف» = one person's days. */
function RosterLists({
  sections,
  grouped,
  groupHeader,
  counts,
  dates,
  today,
  showDraft,
  patterns,
  selected,
  canSelect,
  selectMode,
  onSelectMode,
  onToggle,
  onOpen,
}: {
  sections: RosterSection[];
  grouped: boolean;
  groupHeader: (section: RosterSection) => string;
  counts: ReadonlyMap<string, RosterDayCount>;
  dates: string[];
  today: string;
  showDraft: boolean;
  patterns: ReadonlyMap<string, WorkPattern>;
  selected: ReadonlySet<string>;
  canSelect: boolean;
  selectMode: boolean;
  onSelectMode: (on: boolean) => void;
  onToggle: (keys: string[], on?: boolean) => void;
  onOpen: (ref: CellRef) => void;
}) {
  const { t } = useScheduleTranslation();
  const pick = usePick();
  const formatters = useDateFormatters();
  const rows = sections.flatMap((section) => section.rows);
  const [mode, setMode] = useState<'day' | 'person'>('day');
  const [date, setDate] = useState(dates.includes(today) ? today : dates[0]!);
  const [person, setPerson] = useState(rows[0]?.employee_id ?? '');
  const shownDate = dates.includes(date) ? date : dates[0]!;
  const weekIndex = Math.floor(dates.indexOf(shownDate) / 7);
  const week = dates.slice(weekIndex * 7, weekIndex * 7 + 7);
  const personRow = rows.find((row) => row.employee_id === person) ?? rows[0];

  const item = (row: RosterRow, day: ScheduleDay, title: string) => {
    const key = cellKey(row.employee_id, day.date);
    return (
      <li key={key} className="flex items-stretch gap-2 border-t border-border first:border-t-0">
        {selectMode ? (
          <label className="flex min-h-11 flex-1 items-center gap-3 px-3 py-2">
            <input type="checkbox" className="size-5 accent-primary" checked={selected.has(key)} onChange={(event) => onToggle([key], event.target.checked)} />
            <span className="min-w-0 flex-1">
              <span className="block font-medium">{title}</span>
              <CellBody day={day} showDraft={showDraft} patterns={patterns} />
            </span>
          </label>
        ) : (
          <button type="button" className="flex min-h-11 flex-1 flex-col items-start gap-1 px-3 py-2 text-start hover:bg-muted" onClick={() => onOpen({ row, day })}>
            <span className="font-medium">{title}</span>
            <CellBody day={day} showDraft={showDraft} patterns={patterns} />
          </button>
        )}
      </li>
    );
  };

  return (
    <div className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <FilterTabs
          label={t('roster.view.mobileLabel')}
          value={mode}
          onChange={setMode}
          tabs={[
            { key: 'day', label: t('roster.view.day') },
            { key: 'person', label: t('roster.view.person') },
          ]}
        />
        {canSelect ? (
          <Button type="button" size="sm" variant={selectMode ? 'secondary' : 'outline'} aria-pressed={selectMode} onClick={() => onSelectMode(!selectMode)}>
            {selectMode ? t('roster.selectDone') : t('roster.selectMode')}
          </Button>
        ) : null}
      </div>
      {mode === 'day' ? (
        <>
          <div className="flex items-center gap-1">
            <Button type="button" size="icon" variant="ghost" aria-label={t('roster.mobile.prevWeek')} disabled={weekIndex === 0} onClick={() => setDate(dates[(weekIndex - 1) * 7]!)}>
              <ChevronRightIcon className="ltr:rotate-180" aria-hidden="true" />
            </Button>
            <div role="group" aria-label={t('roster.mobile.days')} className="grid flex-1 grid-cols-7 gap-1">
              {week.map((day) => (
                <button
                  key={day}
                  type="button"
                  aria-pressed={day === shownDate}
                  aria-label={`${t(`weekday.${isoWeekday(day)}`)} ${formatters.civil(day)}`}
                  onClick={() => setDate(day)}
                  className={cn(
                    'flex min-h-11 flex-col items-center justify-center rounded-input border border-border text-xs',
                    day === shownDate ? 'border-primary bg-primary text-primary-foreground' : 'bg-card',
                    day === today && day !== shownDate && 'border-primary',
                  )}
                >
                  <span aria-hidden="true">{t(`weekdayShort.${isoWeekday(day)}`)}</span>
                  <span aria-hidden="true" className="tabular-nums">
                    {Number(day.slice(8))}
                  </span>
                </button>
              ))}
            </div>
            <Button type="button" size="icon" variant="ghost" aria-label={t('roster.mobile.nextWeek')} disabled={(weekIndex + 1) * 7 >= dates.length} onClick={() => setDate(dates[(weekIndex + 1) * 7]!)}>
              <ChevronLeftIcon className="ltr:rotate-180" aria-hidden="true" />
            </Button>
          </div>
          <section aria-label={t('roster.mobile.list', { date: formatters.civil(shownDate) })} className="rounded-card border border-border bg-card">
            <h3 className="border-b border-border px-3 py-2 text-sm font-semibold">{`${t(`weekday.${isoWeekday(shownDate)}`)} ${formatters.civil(shownDate)}`}</h3>
            <DayCounts
              count={counts.get(shownDate)}
              label={t('roster.counts.day', { date: formatters.civil(shownDate) })}
              className="flex-row flex-wrap gap-x-3 border-b border-border px-3 py-2"
            />
            {sections.map((section, index) => (
              <div key={section.id ?? `none-${index}`}>
                {grouped ? <h4 className="border-b border-border bg-muted px-3 py-1.5 text-xs font-semibold">{groupHeader(section)}</h4> : null}
                <ul>
                  {section.rows.map((row) => {
                    const day = row.days.find((candidate) => candidate.date === shownDate);
                    return day ? item(row, day, pick(row.full_name_ar, row.full_name_en)) : null;
                  })}
                </ul>
              </div>
            ))}
          </section>
        </>
      ) : (
        <>
          <Field label={t('roster.mobile.employee')}>
            {(control) => (
              <Select {...control} name="person" value={personRow?.employee_id ?? ''} onChange={(event) => setPerson(event.target.value)}>
                {sections.map((section, index) => {
                  const options = section.rows.map((row) => (
                    <option key={row.employee_id} value={row.employee_id}>
                      {pick(row.full_name_ar, row.full_name_en)} · {row.employee_code}
                    </option>
                  ));
                  return grouped ? (
                    <optgroup key={section.id ?? `none-${index}`} label={groupHeader(section)}>
                      {options}
                    </optgroup>
                  ) : (
                    options
                  );
                })}
              </Select>
            )}
          </Field>
          {personRow ? (
            <section aria-label={t('roster.mobile.personList', { name: pick(personRow.full_name_ar, personRow.full_name_en) })} className="rounded-card border border-border bg-card">
              <ul>{personRow.days.map((day) => item(personRow, day, `${t(`weekday.${isoWeekday(day.date)}`)} ${formatters.civil(day.date)}`))}</ul>
            </section>
          ) : null}
        </>
      )}
    </div>
  );
}

/** The cell menu (dialog; a bottom sheet feel on phones): what applies, the draft, and the actions allowed. */
function CellMenu({
  cell,
  today,
  patterns,
  canAssign,
  canPublish,
  canChangePast,
  onClose,
  onAssign,
  onMakeRest,
  onRemove,
  onUnpublish,
}: {
  cell: CellRef;
  today: string;
  patterns: ReadonlyMap<string, WorkPattern>;
  canAssign: boolean;
  canPublish: boolean;
  canChangePast: boolean;
  onClose: () => void;
  onAssign: () => void;
  onMakeRest: () => void;
  onRemove: (draft: RosterDraft) => void;
  onUnpublish: (assignmentId: string) => void;
}) {
  const { t } = useScheduleTranslation();
  const pick = usePick();
  const formatters = useDateFormatters();
  const dayText = useDayText();
  const draftText = useDraftText();
  const clock = useClock();
  const { row, day } = cell;
  const past = day.date < today;
  const editable = canAssign && (!past || canChangePast);
  const canUnpublish = canPublish && day.assignment_id !== null && day.date > today && cellKind(day) !== 'leave';
  const date = `${t(`weekday.${isoWeekday(day.date)}`)} ${formatters.civil(day.date)}`;
  return (
    <Dialog open onOpenChange={(open) => (!open ? onClose() : undefined)}>
      <DialogContent closeLabel={t('common.close')} className="max-sm:mt-auto max-sm:rounded-b-none">
        <DialogTitle>{t('roster.menu.title', { employee: pick(row.full_name_ar, row.full_name_en), date })}</DialogTitle>
        <DialogDescription asChild>
          <div className="flex flex-col gap-1 text-sm">
            <p>{t('roster.menu.current', { value: dayText(day) })}</p>
            {day.periods.length > 0 ? (
              <p className="text-muted-foreground" dir="auto">
                {clock.periods(day.periods)}
              </p>
            ) : null}
            {day.note ? <p className="text-muted-foreground">{t('roster.menu.note', { note: day.note })}</p> : null}
            {day.draft ? (
              <p className="rounded-input border border-dashed border-foreground/60 px-2 py-1">{t('roster.menu.draft', { value: draftText(day.draft, patterns) })}</p>
            ) : null}
            {past ? <p className="text-muted-foreground">{canChangePast ? t('roster.menu.past') : t('roster.past_locked')}</p> : null}
          </div>
        </DialogDescription>
        <div className="flex flex-col gap-2">
          {editable ? (
            <>
              <Button type="button" onClick={onAssign}>
                {t('roster.cell.assign')}
              </Button>
              {cellKind(day) !== 'leave' ? (
                <Button type="button" variant="outline" onClick={onMakeRest}>
                  {t('roster.cell.make_rest')}
                </Button>
              ) : null}
            </>
          ) : null}
          {canAssign && day.draft ? (
            <Button type="button" variant="outline" onClick={() => onRemove(day.draft!)}>
              {t('roster.cell.remove')}
            </Button>
          ) : null}
          {canUnpublish ? (
            <Button type="button" variant="outline" onClick={() => onUnpublish(day.assignment_id!)}>
              {t('publish.unpublish')}
            </Button>
          ) : null}
          <Button asChild variant="ghost">
            <Link href={TIME_PATHS.employeeMonth(row.employee_id, day.date.slice(0, 7))}>{t('roster.cell.attendance')}</Link>
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}
