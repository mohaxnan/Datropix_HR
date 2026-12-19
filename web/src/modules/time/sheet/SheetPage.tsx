import type { ApiClient } from '@datropix/api-client';
import { addDays } from '@datropix/date-utils';
import { Building2Icon, CheckIcon, ChevronDownIcon, CircleCheckIcon, ClockIcon, FileXIcon, RefreshCwIcon, TriangleAlertIcon, UsersIcon } from 'lucide-react';
import { type ReactNode, useCallback, useEffect, useId, useMemo, useRef, useState } from 'react';
import { Link, navigate, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, type ClientResult, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { Badge, usePick } from '@/modules/approvals/approvalsUi';
import { currentMembership, useOptionalSession } from '@/modules/auth/session';
import { monthOf, shiftMonth } from '@/modules/leave/leaveModel';
import { PAYROLL_PATHS } from '@/modules/payroll/paths';
import { peopleApi } from '@/modules/people/peopleApi';
import { reportsApi } from '@/modules/reports/reportsApi';
import { TIME_PATHS, readSheetQuery } from '../paths';
import { callNoContent, safeLocalStorage } from '../scheduleUi';
import { MonthNav, useMonthLabel } from '../timeUi';
import { ConfirmDialog } from './ConfirmDialog';
import { DifferencesSection } from './DifferencesSection';
import { EmployeePanel } from './EmployeePanel';
import { EmployeesSection } from './EmployeesSection';
import { ItemsSection, type UnitOption } from './ItemsSection';
import { ConfirmedNote, SheetFiles, SheetHistory } from './SheetRecord';
import { confirmBlockers, isPaySent, isWithoutPunches, openRowsOf } from './confirmModel';
import { sheetApi } from './sheetApi';
import { unsetPolicies } from './sheetModel';
import type { SheetEmployee, SheetKey, TimeSheet, TimeSheetListItem } from './sheetTypes';
import {
  MessageBar,
  SECTION,
  type SectionId,
  type SheetAccess,
  SheetAccessContext,
  SheetContext,
  type SheetContextValue,
  type SheetMessage,
  useSheet,
  useSheetAccess,
  useSheetText,
} from './sheetUi';
import { useSheetTranslation } from './useSheetTranslation';

const LAST_ENTITY = 'datropix.time.sheet.entity';
/** How many undo calls run side by side (a bulk undo is one call a decision). */
const UNDO_AT_ONCE = 5;

/** The line with the state of the sheet (focus target). */
const STATE_ID = 'sheet-state';

function rememberEntity(id: string) {
  try {
    safeLocalStorage()?.setItem(LAST_ENTITY, id);
  } catch {
    // Blocked or full storage: the entity is simply chosen again next time.
  }
}

/** A legal entity the caller may open; `sheet` = what the list of sheets says about this month. */
interface EntityRow {
  readonly id: string;
  readonly name_ar: string;
  readonly name_en: string;
  readonly sheet: Pick<TimeSheetListItem, 'status' | 'employees'> | null;
}

/**
 * The sheets within the caller's reach: a manager finds his own without any company permission. Someone
 * who only views attendance is refused that list, and the company's legal entities answer for him.
 */
async function findSheets(client: ApiClient, month: string): Promise<ClientResult<{ items: EntityRow[] }>> {
  const sheets = await sheetApi.list(client, month);
  if (sheets.data) {
    const items = sheets.data.items.map(({ legal_entity_id, name_ar, name_en, status, employees }) => ({
      id: legal_entity_id,
      name_ar,
      name_en,
      sheet: { status, employees },
    }));
    return { data: { items }, response: sheets.response };
  }
  if (sheets.response.status !== 403) return sheets;
  const entities = await reportsApi.legalEntities(client);
  if (!entities.data) return entities;
  return {
    data: { items: entities.data.items.map(({ id, name_ar, name_en }) => ({ id, name_ar, name_en, sheet: null })) },
    response: entities.response,
  };
}

/**
 * `/time/sheet?entity=&month=` — the monthly attendance sheet of one legal entity (spec ux/15, T-0149):
 * the exceptions of the month with one action for each, what company policy settled, everybody's totals,
 * the confirmation, what changed after it, and whether payroll takes its numbers from here (the company chooses).
 */
export function SheetPage() {
  const { t } = useSheetTranslation();
  const client = useApiClient();
  const pick = usePick();
  const today = useTodayCivilDate();
  const monthLabel = useMonthLabel();
  const query = readSheetQuery(useLocationSearch());
  const [last] = useState(() => safeLocalStorage()?.getItem(LAST_ENTITY) ?? null);

  const thisMonth = monthOf(today);
  const asked = query.month && query.month <= thisMonth ? query.month : null;
  const month = asked ?? shiftMonth(thisMonth, -1);
  const sheets = useApiLoad(() => findSheets(client, month), [client, month]);
  const list = sheets.state.status === 'ready' ? sheets.state.data.items : [];
  // No list: a link, or the sheet used last, still opens; the server checks the access again.
  const known = (id: string | null) => (id && (sheets.state.status === 'failed' || list.some((item) => item.id === id)) ? id : null);
  // A link to an entity without a sheet in this month never opens another entity's sheet in its place.
  const entity = query.entity ? known(query.entity) : list.length === 1 ? list[0]!.id : known(last);
  const current = list.find((item) => item.id === entity);

  const go = (next: { entity?: string | null; month?: string }) =>
    navigate(TIME_PATHS.sheet(next.entity ?? entity ?? query.entity, next.month ?? month), { replace: true });

  let body: ReactNode;
  if (sheets.state.status === 'loading') body = <LoadingState lines={8} />;
  else if (entity) {
    body = (
      <Sheet
        key={`${entity}|${month}`}
        sheetKey={{ entity, month }}
        entityName={current ? pick(current.name_ar, current.name_en) : null}
        // The default is last month until its sheet is confirmed, then this month.
        onConfirmed={asked ? undefined : () => go({ month: thisMonth })}
      />
    );
  } else if (sheets.state.status === 'failed') {
    body =
      sheets.state.failure.kind === 'denied' ? (
        <EmptyState
          icon={Building2Icon}
          title={t('entity.unknownTitle')}
          description={t('entity.unknownBody')}
          action={
            <Button asChild variant="outline">
              <Link href={TIME_PATHS.attendance}>{t('entity.myRecord')}</Link>
            </Button>
          }
        />
      ) : (
        <ApiFailureState failure={sheets.state.failure} onRetry={sheets.reload} />
      );
  } else if (list.length === 0) {
    body = <EmptyState icon={Building2Icon} title={t('entity.noneTitle')} description={t('entity.noneBody', { month: monthLabel(month) })} />;
  } else body = <SheetLinks list={list} month={month} />;

  return (
    <>
      <PageHeader title={t('title')} subtitle={t('subtitle')} />
      <div className="flex flex-wrap items-start gap-x-6">
        <MonthNav month={month} today={today} onChange={(next) => go({ month: next })} />
        {list.length > 1 ? (
          <Field label={t('entity.label')} className="mb-4 w-full sm:w-64">
            {(control) => (
              <Select {...control} value={entity ?? ''} onChange={(event) => go({ entity: event.target.value })}>
                {entity ? null : <option value="">{t('entity.choose')}</option>}
                {list.map((item) => (
                  <option key={item.id} value={item.id}>
                    {pick(item.name_ar, item.name_en)}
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

/** Several sheets and none chosen yet: each with where it stands. */
function SheetLinks({ list, month }: { list: readonly EntityRow[]; month: string }) {
  const { t } = useSheetTranslation();
  const pick = usePick();
  const monthLabel = useMonthLabel();
  return (
    <section aria-labelledby="sheet-pick">
      <h2 id="sheet-pick" className="text-base font-semibold">
        {t('entity.pickTitle')}
      </h2>
      <p className="mt-1 text-sm text-muted-foreground">{t('entity.pickBody', { month: monthLabel(month) })}</p>
      <ul className="mt-4 flex flex-col divide-y divide-border rounded-card border border-border bg-card">
        {list.map((item) => {
          const name = pick(item.name_ar, item.name_en);
          return (
            <li key={item.id} className="flex flex-wrap items-center gap-x-4 gap-y-1 px-4 py-3 text-sm">
              <Link
                href={TIME_PATHS.sheet(item.id, month)}
                aria-label={t('entity.open', { name })}
                className="flex min-h-(--control-height) items-center font-semibold text-primary underline-offset-4 hover:underline"
              >
                {name}
              </Link>
              {item.sheet ? (
                <>
                  <StatusBadge status={item.sheet.status === 'CONFIRMED' ? 'confirmed' : 'open'} />
                  <span className="text-muted-foreground">{t('unit.employees', { count: item.sheet.employees })}</span>
                </>
              ) : null}
            </li>
          );
        })}
      </ul>
    </section>
  );
}

function StatusBadge({ status }: { status: 'open' | 'running' | 'reopened' | 'confirmed' | 'sent' }) {
  const { t } = useSheetTranslation();
  const isConfirmed = status === 'confirmed' || status === 'sent';
  return (
    <Badge tone={isConfirmed ? 'success' : 'info'} icon={isConfirmed ? CircleCheckIcon : ClockIcon}>
      {t(`status.${status}`)}
    </Badge>
  );
}

type SheetState = { status: 'loading' } | { status: 'failed'; failure: ApiFailure } | { status: 'ready'; sheet: TimeSheet };

function Sheet({ sheetKey, entityName, onConfirmed }: { sheetKey: SheetKey; entityName: string | null; onConfirmed?: () => void }) {
  const { t } = useSheetTranslation();
  const client = useApiClient();
  const permissions = usePermissions();
  const session = useOptionalSession();
  const { entity, month } = sheetKey;
  const [state, setState] = useState<SheetState>({ status: 'loading' });
  const [attempt, setAttempt] = useState(0);
  const [message, setMessage] = useState<SheetMessage | null>(null);
  const [undoing, setUndoing] = useState(false);
  const [change, setChange] = useState({ n: 0, source: '' });
  const [stale, setStale] = useState(false);
  const [person, setPerson] = useState<SheetEmployee['employee'] | null>(null);
  const [footer, setFooter] = useState<HTMLElement | null>(null);
  const [confirming, setConfirming] = useState(false);
  const monthLabel = useMonthLabel();
  const [jump, setJump] = useState<SheetContextValue['jump']>(null);
  const goTo = useCallback((section: SectionId) => setJump((prev) => ({ n: (prev?.n ?? 0) + 1, section })), []);
  const confirmed = useRef(onConfirmed);
  const live = useRef(true);
  const sheetRef = useRef<TimeSheet | null>(null);
  useEffect(() => {
    confirmed.current = onConfirmed;
  });

  useEffect(() => {
    live.current = true;
    setState({ status: 'loading' });
    void callApi(() => sheetApi.get(client, { entity, month })).then((outcome) => {
      if (!live.current) return;
      if (!outcome.ok) {
        // Nobody in reach but himself: his own record is the page for him (spec §2).
        if (outcome.failure.kind === 'denied') navigate(`${TIME_PATHS.attendance}?month=${month}`, { replace: true });
        else setState({ status: 'failed', failure: outcome.failure });
        return;
      }
      rememberEntity(entity);
      if (outcome.data.status === 'CONFIRMED' && confirmed.current) {
        confirmed.current();
        return;
      }
      sheetRef.current = outcome.data;
      setState({ status: 'ready', sheet: outcome.data });
    });
    return () => {
      live.current = false;
    };
  }, [client, entity, month, attempt]);

  /** Reads the counts again; `expected` open rows tell whether somebody else changed the sheet meanwhile. */
  const readCounts = useCallback(
    async (expected: number | null, own: boolean) => {
      const before = sheetRef.current;
      const outcome = await callApi(() => sheetApi.get(client, { entity, month }));
      if (!live.current || !outcome.ok) return;
      const moved = own
        ? expected !== null && outcome.data.counts.open_items !== expected
        : before !== null &&
          JSON.stringify([before.status, before.counts, before.differences]) !==
            JSON.stringify([outcome.data.status, outcome.data.counts, outcome.data.differences]);
      if (moved) setStale(true);
      sheetRef.current = outcome.data;
      setState({ status: 'ready', sheet: outcome.data });
    },
    [client, entity, month],
  );

  const changed = useCallback(
    (source: string, openDelta?: number) => {
      const before = sheetRef.current;
      setChange((prev) => ({ n: prev.n + 1, source }));
      void readCounts(openDelta === undefined || !before ? null : before.counts.open_items + openDelta, true);
    },
    [readCounts],
  );

  // Back on the page after a while: did the numbers move? The rows wait for the reader's «تحديث».
  useEffect(() => {
    const check = () => {
      if (document.visibilityState === 'visible' && sheetRef.current) void readCounts(null, false);
    };
    document.addEventListener('visibilitychange', check);
    return () => document.removeEventListener('visibilitychange', check);
  }, [readCounts]);

  const undo = useCallback(
    async (ids: readonly string[]) => {
      setUndoing(true);
      let code: string | null = null;
      let failed = 0;
      for (let start = 0; start < ids.length; start += UNDO_AT_ONCE) {
        const outcomes = await Promise.all(
          ids.slice(start, start + UNDO_AT_ONCE).map((id) => callNoContent(() => sheetApi.undo(client, { entity, month }, id))),
        );
        for (const failure of outcomes) {
          if (!failure) continue;
          failed += 1;
          code = failure.details[0]?.code ?? null;
        }
      }
      setUndoing(false);
      if (failed === 0) setMessage({ tone: 'success', text: t('saved.undone') });
      else if (ids.length > 1) setMessage({ tone: 'warning', text: t('saved.undoPart', { done: ids.length - failed, failed }) });
      else {
        const known = code === 'ALREADY_UNDONE' || code === 'SHEET_CONFIRMED' || code === 'OWN_RECORD' ? code : 'other';
        setMessage({ tone: 'danger', text: t(`refused.${known}`), undo: known === 'other' ? ids : undefined });
      }
      changed('undo');
    },
    [client, entity, month, changed, t],
  );

  const isOpen = state.status === 'ready' && state.sheet.status === 'OPEN';
  const manages = permissions.can(PERMISSION.timeSheetManage);
  const reviews = !manages && permissions.can(PERMISSION.timeSheetReview);
  const confirms = permissions.can(PERMISSION.timeSheetConfirm);
  const isConfirmed = state.status === 'ready' && state.sheet.status === 'CONFIRMED';
  const canDecide = manages && isOpen;
  const canReview = reviews && isOpen;
  const isOwner =
    session?.state.status === 'signed-in' && (currentMembership(session.state.session)?.role_codes.includes('owner') ?? false);
  const punch = permissions.can(PERMISSION.timePunchManage);
  const leave = permissions.can(PERMISSION.leaveSubmitOnBehalf);
  const roster = permissions.can(PERMISSION.timeRosterAssign);
  const access = useMemo<SheetAccess>(
    () => ({ canDecide, canReview, manages, reviews, confirms, isConfirmed, isOwner, rights: { punch, leave, roster, own: isOwner } }),
    [canDecide, canReview, manages, reviews, confirms, isConfirmed, isOwner, punch, leave, roster],
  );
  const sheet = state.status === 'ready' ? state.sheet : null;
  // Confirmed or reopened: the button that did it is gone, so the focus goes to the state of the sheet.
  const status = sheet?.status;
  const shown = useRef(status);
  useEffect(() => {
    const before = shown.current;
    shown.current = status;
    if (!before || !status || before === status) return;
    window.setTimeout(() => {
      if (document.activeElement === null || document.activeElement === document.body) document.getElementById(STATE_ID)?.focus();
    }, 0);
  }, [status]);
  const value = useMemo<SheetContextValue | null>(
    () =>
      sheet && {
        sheetKey: { entity, month },
        entityName,
        sheet,
        message,
        say: setMessage,
        undo,
        undoing,
        change,
        changed,
        openPerson: setPerson,
        goTo,
        jump,
        footer,
      },
    [entity, month, entityName, sheet, message, undo, undoing, change, changed, goTo, jump, footer],
  );

  if (state.status === 'failed') return <ApiFailureState failure={state.failure} onRetry={() => setAttempt((n) => n + 1)} />;
  if (!value) return <LoadingState lines={8} />;
  return (
    <SheetAccessContext.Provider value={access}>
      <SheetContext.Provider value={value}>
        <SheetBody
          stale={stale}
          onRefresh={() => {
            setStale(false);
            setChange((prev) => ({ n: prev.n + 1, source: 'refresh' }));
          }}
        />
        {/* The last message with its undo, and the actions of the ticked rows (or the confirmation): always in reach. */}
        <div data-sticky-actions className="sticky bottom-0 z-10 mt-6 flex flex-col gap-2 bg-background">
          <div ref={setFooter} className="peer border-t border-border py-3 empty:hidden" />
          {confirms && value.sheet.status === 'OPEN' && value.sheet.counts.employees > 0 ? (
            <div className="border-t border-border py-3 peer-[:not(:empty)]:hidden">
              <ConfirmBar onOpen={() => setConfirming(true)} />
            </div>
          ) : null}
          <div className={message && !person ? 'pb-3' : undefined}>{person ? null : <MessageBar />}</div>
        </div>
        {/* Not inside the bar: that goes away when the sheet turns out to be confirmed, and the dialog says by whom. */}
        {confirming ? (
          <ConfirmDialog
            onClose={() => setConfirming(false)}
            onDone={() => {
              setConfirming(false);
              setMessage({ tone: 'success', text: `${t('confirm.done', { month: monthLabel(month) })} ${t(`confirm.next.${value.sheet.policy.attendance_source}`)}` });
              changed('confirm');
              // Keeps this month on screen: without a month in the link the page moves on to the next one.
              navigate(TIME_PATHS.sheet(entity, month), { replace: true });
            }}
          />
        ) : null}
        {person ? <EmployeePanel key={person.id} employee={person} onClose={() => setPerson(null)} /> : null}
      </SheetContext.Provider>
    </SheetAccessContext.Provider>
  );
}

function SheetBody({ stale, onRefresh }: { stale: boolean; onRefresh: () => void }) {
  const { t } = useSheetTranslation();
  const client = useApiClient();
  const pick = usePick();
  const permissions = usePermissions();
  const { sheet } = useSheet();
  const { manages, reviews } = useSheetAccess();
  const units = useApiLoad(() => peopleApi.listOrgUnits(client), [client]);
  const unitList: UnitOption[] =
    units.state.status === 'ready' ? units.state.data.items.map((unit) => ({ id: unit.id, name: pick(unit.name_ar, unit.name_en) })) : [];
  const { counts } = sheet;
  const isConfirmed = sheet.status === 'CONFIRMED';
  const waiting = isConfirmed ? sheet.differences.since_confirmed : sheet.differences.earlier;
  // Once shown it stays, so deciding the last difference does not take its list away from the reader.
  const [hadDifferences, setHadDifferences] = useState(false);
  if (waiting > 0 && !hadDifferences) setHadDifferences(true);

  if (counts.employees === 0) {
    return (
      <EmptyState
        icon={UsersIcon}
        title={t('empty.peopleTitle')}
        description={t('empty.people')}
        action={
          permissions.can(PERMISSION.employeeRead) ? (
            <Button asChild variant="outline">
              <Link href="/people/employees">{t('empty.peopleLink')}</Link>
            </Button>
          ) : undefined
        }
      />
    );
  }
  const noPunches = isWithoutPunches(sheet);
  const source = sheet.policy.attendance_source;
  const paySent = isPaySent(sheet.pay_run_state);
  return (
    <div className="flex flex-col gap-6">
      <SheetHead />
      <Steps />
      {isConfirmed ? <ConfirmedNote /> : null}
      <InlineMessage tone="info">
        {/* A run that was sent keeps the way it was calculated, whatever the company chose since. */}
        <p>{t(`pay.truth.${paySent ? 'SENT' : source}`)}</p>
        {manages && !paySent ? <p className="mt-1">{t(`pay.do.${source}`)}</p> : null}
        {manages && permissions.can(PERMISSION.payrollRunRead) ? (
          <Link href={PAYROLL_PATHS.runs} className="mt-1 inline-block font-medium underline underline-offset-4">
            {t('payLink')}
          </Link>
        ) : null}
      </InlineMessage>
      {stale ? (
        <InlineMessage tone="warning" role="status">
          <span className="flex flex-wrap items-center gap-3">
            {t('changed.title')}
            <Button type="button" size="sm" variant="outline" className="text-foreground" onClick={onRefresh}>
              <RefreshCwIcon aria-hidden="true" />
              {t('changed.refresh')}
            </Button>
          </span>
        </InlineMessage>
      ) : null}
      {reviews ? <ManagerBar /> : manages ? <HrNotes /> : isConfirmed ? null : <InlineMessage tone="info">{t('denied.decide')}</InlineMessage>}
      {isConfirmed || hadDifferences ? (
        <Section id={SECTION.differences} title={t(isConfirmed ? 'group.since' : 'group.differences')} count={waiting} open={waiting > 0}>
          <DifferencesSection />
        </Section>
      ) : null}
      {noPunches && isConfirmed ? null : noPunches ? (
        <EmptyState
          icon={FileXIcon}
          title={t('nopunch.title')}
          description={`${t('nopunch.body')}${permissions.can(PERMISSION.timePunchManage) ? '' : ` ${t('nopunch.noRight')}`}`}
          action={<ImportLink />}
        />
      ) : (
        <>
          {isConfirmed ? null : <Suspicious />}
          <Section
            id={SECTION.decide}
            title={t(isConfirmed ? 'group.leftOpen' : reviews ? 'group.review' : 'group.decide')}
            count={counts.open_items}
            open={!isConfirmed}
          >
            <ItemsSection group="DECIDE" units={unitList} />
          </Section>
          <Section title={t('group.policy')} count={counts.policy}>
            <ItemsSection group="POLICY" units={unitList} />
          </Section>
        </>
      )}
      <Section title={t('group.people')} count={counts.employees}>
        <EmployeesSection units={unitList} />
      </Section>
      {manages ? (
        <>
          <Section title={t('group.history')}>
            <SheetHistory />
          </Section>
          <SheetFiles units={unitList} />
        </>
      ) : null}
    </div>
  );
}

/** A part of the page that opens and closes; its rows are read when it opens first. */
function Section({
  id: section,
  title,
  count,
  open: startsOpen = false,
  children,
}: {
  /** Parts a message can lead to (`goTo`). */
  id?: SectionId;
  title: string;
  count?: number;
  open?: boolean;
  children: ReactNode;
}) {
  const { t } = useSheetTranslation();
  const { jump } = useSheet();
  const id = useId();
  const buttonRef = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(startsOpen);
  const [opened, setOpened] = useState(startsOpen);
  const done = useRef(jump?.n ?? 0);
  useEffect(() => {
    if (!jump || jump.section !== section || jump.n === done.current) return;
    done.current = jump.n;
    setOpen(true);
    setOpened(true);
    // After the dialog that sent the reader here is gone.
    window.setTimeout(() => buttonRef.current?.focus(), 0);
  }, [jump, section]);
  return (
    <section aria-labelledby={`${id}-title`} className="border-t border-border pt-4">
      <h2 id={`${id}-title`} className="text-base font-semibold">
        <button
          ref={buttonRef}
          type="button"
          aria-expanded={open}
          aria-controls={`${id}-body`}
          className="flex min-h-11 w-full scroll-mt-24 items-center gap-2 rounded-input text-start outline-none focus-visible:ring-2 focus-visible:ring-ring"
          onClick={() => {
            setOpen(!open);
            setOpened(true);
          }}
        >
          <ChevronDownIcon className={cn('size-4 shrink-0 transition-transform motion-reduce:transition-none', !open && 'ltr:-rotate-90 rtl:rotate-90')} aria-hidden="true" />
          {count === undefined ? title : t('chip', { label: title, n: count })}
        </button>
      </h2>
      <div id={`${id}-body`} hidden={!open} className="pt-3">
        {opened ? children : null}
      </div>
    </section>
  );
}

function SheetHead() {
  const { t } = useSheetTranslation();
  const { sheet } = useSheet();
  const dates = useDateFormatters();
  const { counts, no_punches } = sheet;
  const rows = openRowsOf(sheet);
  const isConfirmed = sheet.status === 'CONFIRMED';
  const status = isConfirmed ? (isPaySent(sheet.pay_run_state) ? 'sent' : 'confirmed') : sheet.reopened ? 'reopened' : sheet.month_running ? 'running' : 'open';
  return (
    <div id={STATE_ID} tabIndex={-1} className="flex scroll-mt-24 flex-wrap items-center gap-x-4 gap-y-2 text-sm outline-none">
      <StatusBadge status={status} />
      <span>{t('unit.employees', { count: counts.employees })}</span>
      <span>{sheet.computed_to ? t('head.computedTo', { date: dates.civil(sheet.computed_to) }) : t('head.notComputed')}</span>
      {sheet.closes_on < sheet.to ? <span>{t('head.closesOn', { date: dates.civil(sheet.closes_on) })}</span> : null}
      {counts.excluded > 0 ? <span>{t('head.excluded', { count: counts.excluded })}</span> : null}
      {sheet.computed_to && !no_punches && !isConfirmed ? (
        <span role="status" className="font-medium">
          {t('decide.count', { count: rows.must })}
          {rows.mayStay > 0 ? <span className="block text-xs font-normal text-muted-foreground">{t('decide.mayStay', { count: rows.mayStay })}</span> : null}
        </span>
      ) : null}
    </div>
  );
}

/** ①②③ — where the month stands. The third step says so when the company takes attendance from elsewhere. */
function Steps() {
  const { t } = useSheetTranslation();
  const { sheet } = useSheet();
  // Rows that may stay open do not keep the review step current (T-0231 s3).
  const current = sheet.status === 'CONFIRMED' ? (isPaySent(sheet.pay_run_state) ? 3 : 2) : openRowsOf(sheet).must === 0 && sheet.computed_to !== null ? 1 : 0;
  return (
    <ol aria-label={t('steps.label')} className="flex flex-col gap-2 text-sm sm:flex-row sm:gap-6">
      {(['review', 'confirm', 'payroll'] as const).map((step, index) => {
        const apart = step === 'payroll' && sheet.policy.attendance_source !== 'CONFIRMED_SHEET';
        const isCurrent = index === current && !apart;
        const state = apart ? 'apart' : index < current ? 'done' : isCurrent ? 'current' : 'next';
        return (
          <li key={step} aria-current={isCurrent ? 'step' : undefined} className={cn('flex items-center gap-2', !isCurrent && 'text-muted-foreground')}>
            <span
              aria-hidden="true"
              className={cn(
                'inline-flex size-6 shrink-0 items-center justify-center rounded-full border text-xs font-semibold tabular-nums',
                isCurrent ? 'border-primary bg-primary text-primary-foreground' : 'border-border',
              )}
            >
              {state === 'done' ? <CheckIcon className="size-4" /> : index + 1}
            </span>
            <span>
              <span className={isCurrent ? 'font-semibold' : undefined}>{t(`steps.${step}`)}</span>{' '}
              <span className="block text-xs">{t(`steps.${state}`)}</span>
            </span>
          </li>
        );
      })}
    </ol>
  );
}

/** «تأكيد الكشف», always in reach. It opens also when something stops the confirmation: the dialog names it. */
function ConfirmBar({ onOpen }: { onOpen: () => void }) {
  const { t } = useSheetTranslation();
  const { sheet } = useSheet();
  const today = useTodayCivilDate();
  const dates = useDateFormatters();
  const blockers = confirmBlockers(sheet, today);
  const ready = blockers.length === 0;
  return (
    <div className="flex flex-wrap items-center justify-between gap-3">
      <p className="text-sm">
        {ready
          ? t('confirm.ready')
          : blockers.some((blocker) => blocker.code === 'NOT_OVER')
            ? t('confirm.notOver', { date: dates.civil(addDays(sheet.closes_on, 1)) })
            : t('confirm.notReady')}
      </p>
      <Button type="button" variant={ready ? 'default' : 'outline'} className="max-sm:h-11 max-sm:w-full" onClick={onOpen}>
        {t(ready && isWithoutPunches(sheet) ? 'confirm.withoutEffect' : 'confirm.button')}
      </Button>
    </div>
  );
}

function ImportLink() {
  const { t } = useSheetTranslation();
  const permissions = usePermissions();
  if (!permissions.can(PERMISSION.timePunchManage)) return null;
  return (
    <Button asChild variant="outline" size="sm">
      <Link href={TIME_PATHS.punches}>{t('act.import')}</Link>
    </Button>
  );
}

/** More than half of the people have no punch on a day: the device, not the people. */
function Suspicious() {
  const { t } = useSheetTranslation();
  const { sheet } = useSheet();
  const text = useSheetText();
  if (sheet.suspicious_days.length === 0) return null;
  return (
    <InlineMessage tone="warning">
      <div className="flex flex-wrap items-start gap-3">
        <TriangleAlertIcon className="mt-0.5 size-4 shrink-0" aria-hidden="true" />
        <ul className="min-w-0 grow">
          {sheet.suspicious_days.map((day) => (
            <li key={day.date}>{t('suspicious.text', { date: text.day(day.date) })}</li>
          ))}
        </ul>
        <span className="text-foreground">
          <ImportLink />
        </span>
      </div>
    </InlineMessage>
  );
}

const NAMES_SHOWN = 5;

/** For HR: which managers reviewed their teams, and the policies the company has not chosen. */
function HrNotes() {
  const { t } = useSheetTranslation();
  const { sheet } = useSheet();
  const permissions = usePermissions();
  const text = useSheetText();
  const unset = unsetPolicies(sheet.policy);
  const reviews = sheet.team_reviews;
  const waiting = reviews.filter((review) => !review.reviewed_at).map((review) => text.name(review.manager));
  const maySet = permissions.can(PERMISSION.timeShiftManage);
  if (reviews.length === 0 && (unset.length === 0 || !maySet)) return null;
  return (
    <div className="flex flex-col gap-2 text-sm">
      {reviews.length > 0 ? (
        <p>
          {t('mgr.progress', { done: reviews.length - waiting.length, total: reviews.length })}
          {waiting.length > 0 ? (
            <span className="text-muted-foreground">
              {' · '}
              {t('mgr.waiting', { names: waiting.slice(0, NAMES_SHOWN).join(' · ') })}
              {waiting.length > NAMES_SHOWN ? ` ${t('mgr.more', { n: waiting.length - NAMES_SHOWN })}` : ''}
            </span>
          ) : null}
        </p>
      ) : null}
      {unset.length > 0 && maySet ? (
        <p className="text-muted-foreground">
          {t('policy.unset', { items: unset.map((key) => t(`policy.${key}`)).join(' · ') })}{' '}
          <Link href="/admin/settings/attendance" className="font-medium text-primary underline-offset-4 hover:underline">
            {t('policy.open')}
          </Link>
        </p>
      ) : null}
    </div>
  );
}

/** For the manager: what his answers are, and «أنهيت مراجعة فريقي». */
function ManagerBar() {
  const { t } = useSheetTranslation();
  const client = useApiClient();
  const { sheet, sheetKey, say, changed } = useSheet();
  const dates = useDateFormatters();
  const [busy, setBusy] = useState(false);
  // A caller who may only review is sent his own entry.
  const reviewedAt = sheet.team_reviews[0]?.reviewed_at ?? null;

  async function done() {
    setBusy(true);
    const outcome = await callApi(() => sheetApi.teamReviewed(client, sheetKey));
    setBusy(false);
    if (outcome.ok) {
      say({ tone: 'success', text: t('mgr.saved', { count: outcome.data.employee_count }) });
      changed('review');
    } else {
      const refused = outcome.failure.details[0]?.code === 'SHEET_CONFIRMED' ? 'SHEET_CONFIRMED' : 'other';
      if (refused === 'SHEET_CONFIRMED') changed('review');
      say({ tone: 'danger', text: t(`refused.${refused}`) });
    }
  }

  if (sheet.status === 'CONFIRMED') return <InlineMessage tone="info">{t('mgr.closed')}</InlineMessage>;
  return (
    <InlineMessage tone="info">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <p>{t('mgr.title')}</p>
          {reviewedAt ? <p className="mt-1 text-xs">{t('mgr.doneAt', { date: dates.instant(reviewedAt) })}</p> : null}
        </div>
        <Button type="button" disabled={busy} onClick={() => void done()}>
          {busy ? t('act.saving') : t('mgr.done')}
        </Button>
      </div>
    </InlineMessage>
  );
}
