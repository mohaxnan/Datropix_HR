import { Building2Icon, ChevronDownIcon, CircleCheckIcon, ClockIcon, FileXIcon, RefreshCwIcon, TriangleAlertIcon, UsersIcon } from 'lucide-react';
import { type ReactNode, useCallback, useEffect, useId, useMemo, useRef, useState } from 'react';
import { Link, navigate, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { Badge, usePick } from '@/modules/approvals/approvalsUi';
import { currentMembership, useOptionalSession } from '@/modules/auth/session';
import { monthOf, shiftMonth } from '@/modules/leave/leaveModel';
import { peopleApi } from '@/modules/people/peopleApi';
import { reportsApi } from '@/modules/reports/reportsApi';
import { REPORT_PATHS } from '@/modules/reports/paths';
import { filtersQuery } from '@/modules/reports/reportsModel';
import { TIME_PATHS, readSheetQuery } from '../paths';
import { callNoContent, safeLocalStorage } from '../scheduleUi';
import { MonthNav } from '../timeUi';
import { EmployeePanel } from './EmployeePanel';
import { EmployeesSection } from './EmployeesSection';
import { ItemsSection, type UnitOption } from './ItemsSection';
import { sheetApi } from './sheetApi';
import { unsetPolicies } from './sheetModel';
import type { SheetEmployee, SheetKey, TimeSheet } from './sheetTypes';
import {
  MessageBar,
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

function rememberEntity(id: string) {
  try {
    safeLocalStorage()?.setItem(LAST_ENTITY, id);
  } catch {
    // Blocked or full storage: the entity is simply chosen again next time.
  }
}

/**
 * `/time/sheet?entity=&month=` — the monthly attendance sheet of one legal entity (spec ux/15, T-0149 4a):
 * the exceptions of the month with one action for each, what company policy settled, and everybody's totals.
 * Confirming is a later part: the page says so and offers no button for it.
 */
export function SheetPage() {
  const { t } = useSheetTranslation();
  const client = useApiClient();
  const pick = usePick();
  const today = useTodayCivilDate();
  const query = readSheetQuery(useLocationSearch());
  const entities = useApiLoad(() => reportsApi.legalEntities(client), [client]);
  const list = entities.state.status === 'ready' ? entities.state.data.items : [];
  const [last] = useState(() => safeLocalStorage()?.getItem(LAST_ENTITY) ?? null);

  const thisMonth = monthOf(today);
  const asked = query.month && query.month <= thisMonth ? query.month : null;
  const month = asked ?? shiftMonth(thisMonth, -1);
  // A manager may not list the legal entities (403): the link or the last one used still opens his sheet.
  const known = (id: string | null) => (id && (entities.state.status === 'failed' || list.some((item) => item.id === id)) ? id : null);
  const entity = known(query.entity) ?? (list.length === 1 ? list[0]!.id : known(last));

  const go = (next: { entity?: string | null; month?: string }) =>
    navigate(TIME_PATHS.sheet(next.entity ?? entity, next.month ?? month), { replace: true });

  let body: ReactNode;
  if (entities.state.status === 'loading') body = <LoadingState lines={8} />;
  else if (entity) {
    body = (
      <Sheet
        key={`${entity}|${month}`}
        sheetKey={{ entity, month }}
        // The default is last month until its sheet is confirmed, then this month.
        onConfirmed={asked ? undefined : () => go({ month: thisMonth })}
      />
    );
  } else if (entities.state.status === 'failed') {
    body =
      entities.state.failure.kind === 'denied' ? (
        <EmptyState icon={Building2Icon} title={t('entity.unknownTitle')} description={t('entity.unknownBody')} />
      ) : (
        <ApiFailureState failure={entities.state.failure} onRetry={entities.reload} />
      );
  } else if (list.length === 0) body = <EmptyState icon={Building2Icon} title={t('entity.noneTitle')} description={t('entity.noneBody')} />;
  else body = <EmptyState icon={Building2Icon} title={t('entity.pickTitle')} description={t('entity.pickBody')} />;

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

type SheetState = { status: 'loading' } | { status: 'failed'; failure: ApiFailure } | { status: 'ready'; sheet: TimeSheet };

function Sheet({ sheetKey, onConfirmed }: { sheetKey: SheetKey; onConfirmed?: () => void }) {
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
        : before !== null && JSON.stringify(before.counts) !== JSON.stringify(outcome.data.counts);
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

  const canDecide = permissions.can(PERMISSION.timeSheetManage);
  const canReview = !canDecide && permissions.can(PERMISSION.timeSheetReview);
  const isOwner =
    session?.state.status === 'signed-in' && (currentMembership(session.state.session)?.role_codes.includes('owner') ?? false);
  const punch = permissions.can(PERMISSION.timePunchManage);
  const leave = permissions.can(PERMISSION.leaveSubmitOnBehalf);
  const roster = permissions.can(PERMISSION.timeRosterAssign);
  const access = useMemo<SheetAccess>(
    () => ({ canDecide, canReview, isOwner, rights: { punch, leave, roster } }),
    [canDecide, canReview, isOwner, punch, leave, roster],
  );
  const sheet = state.status === 'ready' ? state.sheet : null;
  const value = useMemo<SheetContextValue | null>(
    () =>
      sheet && {
        sheetKey: { entity, month },
        sheet,
        message,
        say: setMessage,
        undo,
        undoing,
        change,
        changed,
        openPerson: setPerson,
        footer,
      },
    [entity, month, sheet, message, undo, undoing, change, changed, footer],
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
        {/* The last message with its undo, and the actions of the ticked rows: always in reach. */}
        <div data-sticky-actions className="sticky bottom-0 z-10 mt-6 flex flex-col gap-2 bg-background empty:hidden">
          <div ref={setFooter} className="border-t border-border py-3 empty:hidden" />
          <div className={message && !person ? 'pb-3' : undefined}>{person ? null : <MessageBar />}</div>
        </div>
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
  const { canDecide, canReview } = useSheetAccess();
  const units = useApiLoad(() => peopleApi.listOrgUnits(client), [client]);
  const unitList: UnitOption[] =
    units.state.status === 'ready' ? units.state.data.items.map((unit) => ({ id: unit.id, name: pick(unit.name_ar, unit.name_en) })) : [];
  const { counts } = sheet;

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
  const noPunches = sheet.no_punches && sheet.computed_to !== null;
  return (
    <div className="flex flex-col gap-6">
      <SheetHead />
      <Steps />
      <InlineMessage tone="info">
        <p>{t('notYet')}</p>
        {canDecide ? (
          <p className="mt-1">
            {t('export')}{' '}
            <Link
              href={`${REPORT_PATHS.report('ATTENDANCE')}${filtersQuery({ legal_entity_id: sheet.legal_entity_id, from: sheet.from, to: sheet.to })}`}
              className="font-medium underline underline-offset-4"
            >
              {t('exportLink')}
            </Link>
          </p>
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
      {canReview ? <ManagerBar /> : canDecide ? <HrNotes /> : <InlineMessage tone="info">{t('denied.decide')}</InlineMessage>}
      {noPunches ? (
        <EmptyState
          icon={FileXIcon}
          title={t('nopunch.title')}
          description={`${t('nopunch.body')}${permissions.can(PERMISSION.timePunchManage) ? '' : ` ${t('nopunch.noRight')}`}`}
          action={<ImportLink />}
        />
      ) : (
        <>
          <Suspicious />
          <Section title={t(canReview ? 'group.review' : 'group.decide')} count={counts.open_items} open>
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
    </div>
  );
}

/** A part of the page that opens and closes; its rows are read when it opens first. */
function Section({ title, count, open: startsOpen = false, children }: { title: string; count: number; open?: boolean; children: ReactNode }) {
  const { t } = useSheetTranslation();
  const id = useId();
  const [open, setOpen] = useState(startsOpen);
  const [opened, setOpened] = useState(startsOpen);
  return (
    <section aria-labelledby={`${id}-title`} className="border-t border-border pt-4">
      <h2 id={`${id}-title`} className="text-base font-semibold">
        <button
          type="button"
          aria-expanded={open}
          aria-controls={`${id}-body`}
          className="flex min-h-11 w-full items-center gap-2 rounded-input text-start outline-none focus-visible:ring-2 focus-visible:ring-ring"
          onClick={() => {
            setOpen(!open);
            setOpened(true);
          }}
        >
          <ChevronDownIcon className={cn('size-4 shrink-0 transition-transform motion-reduce:transition-none', !open && 'ltr:-rotate-90 rtl:rotate-90')} aria-hidden="true" />
          {t('chip', { label: title, n: count })}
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
  const text = useSheetText();
  const { counts, no_punches, confirmed_at, confirmed_by } = sheet;
  const isConfirmed = sheet.status === 'CONFIRMED';
  const status = isConfirmed ? 'confirmed' : sheet.reopened ? 'reopened' : sheet.month_running ? 'running' : 'open';
  return (
    <div className="flex flex-wrap items-center gap-x-4 gap-y-2 text-sm">
      <Badge tone={isConfirmed ? 'success' : 'info'} icon={isConfirmed ? CircleCheckIcon : ClockIcon}>
        {t(`status.${status}`)}
      </Badge>
      <span>{t('unit.employees', { count: counts.employees })}</span>
      <span>{sheet.computed_to ? t('head.computedTo', { date: dates.civil(sheet.computed_to) }) : t('head.notComputed')}</span>
      {sheet.closes_on < sheet.to ? <span>{t('head.closesOn', { date: dates.civil(sheet.closes_on) })}</span> : null}
      {counts.excluded > 0 ? <span>{t('head.excluded', { count: counts.excluded })}</span> : null}
      {isConfirmed && confirmed_at ? (
        <span>
          {confirmed_by
            ? t('head.confirmedBy', { name: text.name(confirmed_by), date: dates.instant(confirmed_at) })
            : t('head.confirmedAt', { date: dates.instant(confirmed_at) })}
        </span>
      ) : null}
      {sheet.computed_to && !no_punches ? (
        <span role="status" className="font-medium">
          {t('decide.count', { count: counts.open_items })}
        </span>
      ) : null}
    </div>
  );
}

/** ①②③ — where the month stands. The two later steps say that they are not available yet. */
function Steps() {
  const { t } = useSheetTranslation();
  return (
    <ol aria-label={t('steps.label')} className="flex flex-col gap-2 text-sm sm:flex-row sm:gap-6">
      {(['review', 'confirm', 'payroll'] as const).map((step, index) => (
        <li key={step} aria-current={index === 0 ? 'step' : undefined} className={cn('flex items-center gap-2', index > 0 && 'text-muted-foreground')}>
          <span
            aria-hidden="true"
            className={cn(
              'inline-flex size-6 shrink-0 items-center justify-center rounded-full border text-xs font-semibold tabular-nums',
              index === 0 ? 'border-primary bg-primary text-primary-foreground' : 'border-border',
            )}
          >
            {index + 1}
          </span>
          <span>
            <span className={index === 0 ? 'font-semibold' : undefined}>{t(`steps.${step}`)}</span>{' '}
            <span className="block text-xs">{t(index === 0 ? 'steps.current' : 'steps.later')}</span>
          </span>
        </li>
      ))}
    </ol>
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
      say({ tone: 'danger', text: t(`refused.${refused}`) });
    }
  }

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
