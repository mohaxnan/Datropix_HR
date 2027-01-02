import { addDays } from '@datropix/date-utils';
import { Building2Icon, CircleCheckIcon, SearchXIcon } from 'lucide-react';
import { type ReactNode, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Link, navigate, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FilterTabs, LoadMore, usePick } from '@/modules/approvals/approvalsUi';
import { monthOf, monthRange, shiftMonth } from '@/modules/leave/leaveModel';
import { jobApi } from '@/modules/people/job/jobApi';
import { peopleApi } from '@/modules/people/peopleApi';
import { TIME_PATHS, readIssuesQuery } from '../../paths';
import { MonthNav, useMonthLabel } from '../../timeUi';
import { SearchAndUnit, type UnitOption, useTyped } from '../ItemsSection';
import { type BoardQuery, sheetApi } from '../sheetApi';
import { chooseSheet, findSheets, isNamedReviewer, lastSheetMonth, readSheetKey, rowKey, sheetKeyText } from '../sheetEntities';
import { useSheetName } from '../sheetUi';
import type { SheetBoardAction, SheetBoardActionResult, SheetBoardIssue, SheetBoardKind, SheetBoardState, SheetKey, TimeSheet } from '../sheetTypes';
import { useSheetTranslation } from '../useSheetTranslation';
import { ActionDialog } from './ActionDialog';
import { BoardRow, Outcome, PeriodPicker, useActionLabel } from './BoardParts';
import { ReadyDays } from './ReadyDays';
import {
  BOARD_KINDS,
  BOARD_MAX,
  BOARD_STATES,
  type Period,
  type Refusal,
  allowing,
  batchOf,
  countOf,
  defaultPeriod,
  isSelectable,
  issueKey,
  lastJudgedDay,
  markablePeriod,
  offeredActions,
  refusalsOf,
  resultKey,
  wholeMonth,
} from './boardModel';
import { useBoard } from './useBoard';

/**
 * `/time/issues?entity=&month=&from=&to=&employee=` — the daily attendance issues board (T-0256 S2): the absences,
 * late arrivals, early leave, short hours and missing punches of a day or a range, decided one by one or many at
 * once with the same decisions as the monthly sheet, and the days marked ready for payroll.
 */
export function IssuesBoardPage() {
  const { t } = useSheetTranslation();
  const client = useApiClient();
  const sheetName = useSheetName();
  const today = useTodayCivilDate();
  const monthLabel = useMonthLabel();
  const permissions = usePermissions();
  const query = readIssuesQuery(useLocationSearch());
  const thisMonth = monthOf(today);
  // The running month first: the board is worked day by day.
  const month = query.month && query.month <= shiftMonth(thisMonth, 1) ? query.month : thisMonth;
  const sheets = useApiLoad(() => findSheets(client, month), [client, month]);
  const list = sheets.state.status === 'ready' ? sheets.state.data.items : [];
  const chosen = chooseSheet(list, sheets.state.status === 'failed', query.entity ? { id: query.entity, group: query.group } : null);
  const current = list.find((item) => chosen !== null && rowKey(item) === sheetKeyText(chosen));

  const asked = chosen ?? { id: query.entity, group: query.group };
  const go = (next: { sheet?: { id: string | null; group: string | null }; month?: string }) => {
    const { id, group } = next.sheet ?? asked;
    navigate(TIME_PATHS.issues({ entity: id, group, month: next.month ?? month }), { replace: true });
  };

  let body: ReactNode;
  if (sheets.state.status === 'loading') body = <LoadingState lines={8} />;
  else if (chosen) {
    body = (
      <Board
        key={`${sheetKeyText(chosen)}|${month}`}
        entity={chosen.id}
        group={chosen.group}
        days={current?.sheet ? { from: current.sheet.from ?? monthRange(month).from, to: current.sheet.to ?? monthRange(month).to } : null}
        month={month}
        today={today}
        entityName={current ? sheetName(current) : null}
        named={isNamedReviewer(current, permissions)}
        initial={{ from: query.from, to: query.to, employee: query.employee }}
      />
    );
  } else if (sheets.state.status === 'failed') {
    body = <ApiFailureState failure={sheets.state.failure} onRetry={sheets.reload} />;
  } else if (list.length === 0) {
    body = <EmptyState icon={Building2Icon} title={t('entity.noneTitle')} description={t('entity.noneBody', { month: monthLabel(month) })} />;
  } else body = null;

  return (
    <>
      <PageHeader title={t('board.title')} subtitle={t('board.subtitle')} />
      <div className="flex flex-wrap items-start gap-x-6">
        <MonthNav month={month} today={today} last={lastSheetMonth(list, month, today)} onChange={(next) => go({ month: next })} />
        {list.length > 1 ? (
          <Field label={t('entity.label')} className="mb-4 w-full sm:w-64">
            {(control) => (
              <Select {...control} value={chosen ? sheetKeyText(chosen) : ''} onChange={(event) => go({ sheet: readSheetKey(event.target.value) })}>
                {chosen ? null : <option value="">{t('entity.choose')}</option>}
                {list.map((item) => (
                  <option key={rowKey(item)} value={rowKey(item)}>
                    {sheetName(item)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
        ) : null}
      </div>
      {body}
    </>
  );
}

interface LastOutcome {
  readonly n: number;
  readonly action: string;
  readonly done: number;
  readonly refusals: readonly Refusal[];
}

function Board({
  entity,
  group,
  days: listed,
  month,
  today,
  entityName,
  named,
  initial,
}: {
  entity: string;
  /** The pay group whose sheet it is; null = the legal entity's. */
  group: string | null;
  /** The days of the sheet; null = not known before it is read. */
  days: Period | null;
  month: string;
  today: string;
  entityName: string | null;
  /** He is the reviewer of this pay group. */
  named: boolean;
  initial: { from: string | null; to: string | null; employee: string | null };
}) {
  const { t } = useSheetTranslation();
  const client = useApiClient();
  const pick = usePick();
  const label = useActionLabel();
  const permissions = usePermissions();
  const manages = named || permissions.can(PERMISSION.timeSheetManage);
  const sheetKey: SheetKey = useMemo(() => ({ entity, group, month }), [entity, group, month]);
  const bounds: Period = listed ?? monthRange(month);
  const last = lastJudgedDay(bounds, today);
  const whole = wholeMonth(bounds, today);
  const yesterday = addDays(today, -1);
  const [period, setPeriod] = useState<Period>(() => {
    const start = defaultPeriod(bounds, today);
    const from = initial.from ?? start.from;
    const to = initial.to ?? (initial.from ?? start.to);
    return to < from ? { from, to: from } : { from, to };
  });
  const [employee, setEmployee] = useState(initial.employee);
  const [kind, setKind] = useState<SheetBoardKind | 'ALL'>('ALL');
  const [state, setState] = useState<SheetBoardState | ''>('OPEN');
  const [unit, setUnit] = useState('');
  const [place, setPlace] = useState('');
  const search = useTyped();
  const [picked, setPicked] = useState<ReadonlySet<string>>(new Set());
  const [dialog, setDialog] = useState<{ action: SheetBoardAction; sent: SheetBoardIssue[]; notApplicable: number; later: number } | null>(null);
  const [outcome, setOutcome] = useState<LastOutcome | null>(null);
  const [confirmedNow, setConfirmedNow] = useState(false);
  const [version, setVersion] = useState(0);
  const outcomeRef = useRef<HTMLDivElement>(null);

  // The sheet says whether the caller reads everybody on it (its `facts_key` is null otherwise) and its state.
  const sheet = useApiLoad(() => sheetApi.get(client, sheetKey), [client, sheetKey, version]);
  // The last answer stays while it is read again after an action: the notices and the mark do not blink.
  const [sheetData, setSheetData] = useState<TimeSheet | null>(null);
  useEffect(() => {
    if (sheet.state.status === 'ready') setSheetData(sheet.state.data);
  }, [sheet.state]);
  const units = useApiLoad(() => peopleApi.listOrgUnits(client), [client]);
  const unitList: UnitOption[] =
    units.state.status === 'ready' ? units.state.data.items.map((item) => ({ id: item.id, name: pick(item.name_ar, item.name_en) })) : [];
  // Every place, closed ones too: people may still carry a closed place on their record.
  const places = useApiLoad(() => jobApi.listWorkLocations(client), [client]);
  const placeList = places.state.status === 'ready' ? places.state.data.items : [];

  const valid = period.from <= period.to;
  const boardQuery: BoardQuery = {
    from: period.from,
    to: period.to,
    kind: kind === 'ALL' ? undefined : kind,
    state: state || undefined,
    org_unit_id: unit || undefined,
    work_location_id: place || undefined,
    employee_id: employee ?? undefined,
    q: search.query || undefined,
  };
  const board = useBoard(client, sheetKey, boardQuery, [valid ? JSON.stringify(boardQuery) : 'invalid']);
  const { refresh } = board;
  const ready = board.state.status === 'ready' ? board.state : null;
  const rows = useMemo(() => ready?.rows ?? [], [ready]);
  const confirmed = confirmedNow || ready?.board.confirmed === true || sheetData?.status === 'CONFIRMED';
  const limited = sheetData !== null && sheetData.status !== 'CONFIRMED' && sheetData.facts_key === null;

  // The address keeps the days and the person, so a link or a reload opens the same view.
  useEffect(() => {
    if (!valid) return;
    navigate(TIME_PATHS.issues({ entity, group, month, from: period.from, to: period.to, employee: employee ?? undefined }), { replace: true });
  }, [entity, group, month, period.from, period.to, employee, valid]);

  const selectable = rows.filter(isSelectable);
  const chosen = selectable.filter((issue) => picked.has(issueKey(issue)));
  const offered = offeredActions(chosen);

  const onSelect = useCallback((issue: SheetBoardIssue, on: boolean) => {
    setPicked((prev) => {
      const next = new Set(prev);
      if (on) next.add(issueKey(issue));
      else next.delete(issueKey(issue));
      return next;
    });
  }, []);

  function choose<T>(set: (value: T) => void) {
    return (value: T) => {
      set(value);
      setPicked(new Set());
    };
  }

  function open(action: SheetBoardAction, issues: readonly SheetBoardIssue[]) {
    const batch = batchOf(issues, action);
    if (batch.sent.length > 0) setDialog({ action, ...batch });
  }

  function done(result: SheetBoardActionResult) {
    if (!dialog) return;
    const { action, sent } = dialog;
    const doneKeys = new Set(result.results.filter((row) => row.outcome === 'DONE').map(resultKey));
    setDialog(null);
    setOutcome((prev) => ({
      n: (prev?.n ?? 0) + 1,
      action: label(action, sent.length === 1 ? sent[0] : null),
      done: result.done,
      refusals: refusalsOf(sent, result.results),
    }));
    setPicked((prev) => new Set([...prev].filter((key) => !doneKeys.has(key))));
    setVersion((n) => n + 1);
    void refresh();
  }

  function sheetConfirmed() {
    setDialog(null);
    setPicked(new Set());
    setConfirmedNow(true);
    setVersion((n) => n + 1);
    void refresh();
  }

  // The result is read out and takes the focus, so the next step starts from it.
  useEffect(() => {
    if (outcome) outcomeRef.current?.focus();
  }, [outcome]);

  const counts = ready?.board.counts ?? [];
  const tabs = [
    { key: 'ALL' as const, label: t('chip', { label: t('board.kind.ALL'), n: countOf(counts, 'ALL', state) }) },
    ...BOARD_KINDS.map((code) => ({ key: code, label: t('chip', { label: t(`board.kind.${code}`), n: countOf(counts, code, state) }) })),
  ];
  const filtered = kind !== 'ALL' || unit !== '' || place !== '' || search.query !== '' || state !== 'OPEN';
  function clearFilters() {
    setKind('ALL');
    setUnit('');
    setPlace('');
    setState('OPEN');
    search.clear();
    setPicked(new Set());
  }
  const notJudged = last === null || period.from > last;

  let list: ReactNode;
  if (!valid) list = null;
  else if (board.state.status === 'loading') list = <LoadingState lines={6} />;
  else if (board.state.status === 'failed') list = <ApiFailureState failure={board.state.failure} onRetry={board.reload} />;
  else if (rows.length === 0) {
    list = filtered ? (
      <EmptyState
        icon={SearchXIcon}
        title={t('empty.filterTitle')}
        description={t('empty.filter')}
        action={
          <Button type="button" variant="outline" onClick={clearFilters}>
            {t('filter.clear')}
          </Button>
        }
      />
    ) : (
      <EmptyState
        icon={CircleCheckIcon}
        title={t(state === 'OPEN' ? 'board.empty.openTitle' : 'board.empty.anyTitle')}
        description={notJudged ? t('board.empty.notJudged') : state === 'OPEN' && manages && !confirmed ? t('board.empty.openBody') : undefined}
      />
    );
  } else {
    list = (
      <>
        <div className="mb-2 flex min-h-(--control-height) flex-wrap items-center gap-x-4 gap-y-1 text-sm">
          {selectable.length > 0 ? (
            <label className="flex min-h-(--control-height) items-center gap-3 ps-4">
              <input
                type="checkbox"
                className="size-4 accent-primary"
                checked={chosen.length === selectable.length}
                ref={(element) => {
                  if (element) element.indeterminate = chosen.length > 0 && chosen.length < selectable.length;
                }}
                onChange={(event) => setPicked(event.target.checked ? new Set(selectable.map(issueKey)) : new Set())}
              />
              {t('bulk.pickShown')}
            </label>
          ) : null}
          <p role="status" className="ms-auto text-muted-foreground">
            {t('decide.shown', { shown: rows.length, total: ready?.board.total ?? rows.length })}
          </p>
        </div>
        <ul aria-label={t('board.title')} className="rounded-card border border-border bg-card">
          {rows.map((issue) => (
            <BoardRow
              key={issueKey(issue)}
              issue={issue}
              selected={picked.has(issueKey(issue))}
              onSelect={isSelectable(issue) ? onSelect : undefined}
              onAct={(action, one) => open(action, [one])}
              busy={dialog !== null}
            />
          ))}
        </ul>
        <LoadMore hasMore={Boolean(ready?.cursor)} loading={board.more.busy} failure={board.more.failure} onClick={() => void board.loadMore()} />
      </>
    );
  }

  return (
    <div className="flex flex-col pb-24">
      <div className="mb-4 flex flex-wrap items-center gap-x-4 gap-y-2 text-sm">
        {entityName ? <p className="font-medium">{entityName}</p> : null}
        <Link href={TIME_PATHS.sheet(entity, month, group)} className="font-medium text-primary underline-offset-4 hover:underline">
          {t('board.sheetLink')}
        </Link>
      </div>
      <div className="mb-4 flex flex-col gap-2">
        {confirmed ? <InlineMessage tone="info">{confirmedNow ? t('board.error.SHEET_CONFIRMED') : t('board.confirmed')}</InlineMessage> : null}
        {limited ? <InlineMessage tone="info">{t('board.limited')}</InlineMessage> : null}
        {!manages ? <InlineMessage tone="info">{t('board.viewOnly')}</InlineMessage> : null}
      </div>
      <PeriodPicker
        period={period}
        bounds={bounds}
        whole={whole}
        yesterday={yesterday >= bounds.from && yesterday <= bounds.to ? yesterday : null}
        onChange={(next) => {
          setPeriod(next);
          setPicked(new Set());
        }}
      />
      <FilterTabs label={t('board.kinds')} tabs={tabs} value={kind as 'ALL'} onChange={choose(setKind)} />
      <div className="mb-4 flex flex-wrap items-end gap-3">
        <SearchAndUnit typed={search.typed} onType={choose(search.setTyped)} unit={unit} onUnit={choose(setUnit)} units={unitList} />
        <Field label={t('board.state.label')} className="w-full sm:w-48">
          {(control) => (
            <Select {...control} value={state} onChange={(event) => choose(setState)(event.target.value as SheetBoardState | '')}>
              {BOARD_STATES.map((code) => (
                <option key={code} value={code}>
                  {t(`board.state.${code}`)}
                </option>
              ))}
              <option value="">{t('board.state.ALL')}</option>
            </Select>
          )}
        </Field>
        {/* A company without work locations (or a reader who may not list them) has nothing to choose here. */}
        {placeList.length > 0 || place ? (
          <Field label={t('board.place.label')} className="w-full sm:w-56">
            {(control) => (
              <Select {...control} value={place} onChange={(event) => choose(setPlace)(event.target.value)}>
                <option value="">{t('board.place.all')}</option>
                {placeList.map((item) => (
                  <option key={item.id} value={item.id}>
                    {item.status === 'ARCHIVED' ? t('board.place.closed', { name: pick(item.name_ar, item.name_en) }) : pick(item.name_ar, item.name_en)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
        ) : null}
      </div>
      {employee ? (
        <InlineMessage tone="info" className="mb-4">
          <span className="flex flex-wrap items-center gap-x-3">
            {t('board.oneEmployee')}
            <Button type="button" size="sm" variant="link" className="h-auto px-0" onClick={() => choose(setEmployee)(null)}>
              {t('board.everyone')}
            </Button>
          </span>
        </InlineMessage>
      ) : null}
      {outcome ? (
        <Outcome key={outcome.n} ref={outcomeRef} action={outcome.action} done={outcome.done} refusals={outcome.refusals} onDismiss={() => setOutcome(null)} />
      ) : null}
      {list}
      <ReadyDays
        sheetKey={sheetKey}
        period={period}
        markable={valid ? markablePeriod(period, bounds, today) : null}
        canMark={manages && sheetData !== null && !confirmed && !limited && valid}
        version={version}
        onShowDay={(date) => {
          setPeriod({ from: date, to: date });
          setPicked(new Set());
          setState('OPEN');
          setKind('ALL');
        }}
        onConfirmed={sheetConfirmed}
      />
      {chosen.length > 0 ? (
        <div
          role="group"
          aria-label={t('bulk.bar')}
          className="sticky bottom-0 z-10 -mx-4 mt-4 flex flex-wrap items-center gap-2 border-t border-border bg-card px-4 py-3 sm:mx-0 sm:rounded-card sm:border"
        >
          <p role="status" className="text-sm font-semibold">
            {t('bulk.selected', { n: chosen.length })}
          </p>
          {chosen.length > BOARD_MAX ? <p className="text-xs text-muted-foreground">{t('bulk.max')}</p> : null}
          <div className="ms-auto flex flex-wrap gap-2">
            {offered.map((action, index) => (
              <Button
                key={action}
                type="button"
                size="sm"
                className="max-sm:h-11"
                variant={index === 0 && action !== 'UNDO' ? 'default' : 'outline'}
                onClick={() => open(action, chosen)}
              >
                {t('chip', { label: label(action), n: Math.min(allowing(chosen, action).length, BOARD_MAX) })}
              </Button>
            ))}
            <Button type="button" size="sm" variant="ghost" className="max-sm:h-11" onClick={() => setPicked(new Set())}>
              {t('bulk.clear')}
            </Button>
          </div>
        </div>
      ) : null}
      {dialog ? (
        <ActionDialog
          sheetKey={sheetKey}
          action={dialog.action}
          sent={dialog.sent}
          notApplicable={dialog.notApplicable}
          later={dialog.later}
          onClose={() => setDialog(null)}
          onDone={done}
          onConfirmed={sheetConfirmed}
        />
      ) : null}
    </div>
  );
}
