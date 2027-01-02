import {
  CalendarClockIcon,
  CalendarRangeIcon,
  ChevronDownIcon,
  CopyIcon,
  EllipsisVerticalIcon,
  PlusIcon,
  StarIcon,
  TriangleAlertIcon,
  UserCogIcon,
} from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { Link, navigate } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { Field, Input, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { Badge, FilterTabs, Notice, usePick } from '@/modules/approvals/approvalsUi';
import { addDays } from '@datropix/date-utils';
import { TIME_PATHS } from './paths';
import { scheduleApi } from './scheduleApi';
import { SAUDI_WEEK, alikePeriods, dayLengths, punchWindows, checkOutIsCut, WINDOW_MAX_MINUTES, formToInput, inUseCount, patternToForm, periodsToDays, effectivePeriods } from './scheduleModel';
import type { PatternKind, WorkPattern } from './scheduleTypes';
import { ConfirmDialog, PatternSwatch, RefusalMessage, useClock, useHours, usePatterns } from './scheduleUi';
import { LegacyAssignmentsView } from './AssignmentLog';
import { useScheduleTranslation } from './useScheduleTranslation';

type Tab = 'patterns' | 'assignments';
type KindFilter = 'all' | PatternKind;
type StatusFilter = 'active' | 'inactive' | 'all';

/** `/admin/time` and `/admin/time/patterns` — the company's work patterns (spec ux/07 §1). */
export function PatternsPage() {
  const { t } = useScheduleTranslation();
  const [tab, setTab] = useState<Tab>('patterns');
  return (
    <>
      <PageHeader
        title={t('patterns.title')}
        subtitle={t('patterns.subtitle')}
        actions={
          <div className="flex flex-wrap gap-2">
            <Button asChild variant="outline">
              <Link href={TIME_PATHS.roster}>
                <CalendarRangeIcon aria-hidden="true" />
                {t('patterns.links.roster')}
              </Link>
            </Button>
            <Button asChild variant="outline">
              <Link href={TIME_PATHS.specialCases}>
                <UserCogIcon aria-hidden="true" />
                {t('patterns.links.special')}
              </Link>
            </Button>
          </div>
        }
      />
      <FilterTabs
        label={t('patterns.title')}
        value={tab}
        onChange={setTab}
        tabs={[
          { key: 'patterns', label: t('patterns.tab.patterns') },
          { key: 'assignments', label: t('patterns.tab.assignments') },
        ]}
      />
      {tab === 'patterns' ? <PatternsList /> : <LegacyAssignmentsView />}
    </>
  );
}

/** "أحد، اثنين، ثلاثاء" — short weekday names in Saudi week order. */
export function useDaysLabel() {
  const { t } = useScheduleTranslation();
  return (days: readonly number[]) =>
    SAUDI_WEEK.filter((day) => days.includes(day))
      .map((day) => t(`weekdayShort.${day}`))
      .join(t('common.list'));
}

/** One line of what a pattern asks: days + times (FIXED) or hours (OPEN). */
export function usePatternSummary() {
  const { t } = useScheduleTranslation();
  const hours = useHours();
  const clock = useClock();
  const daysLabel = useDaysLabel();
  return (pattern: WorkPattern) => {
    if (pattern.kind === 'OPEN') {
      const required = pattern.open_required_minutes ?? 0;
      return pattern.open_mode === 'WEEKLY'
        ? t('patterns.summary.openWeekly', { hours: hours(required) })
        : t('patterns.summary.openDaily', { hours: hours(required), days: daysLabel(pattern.work_days) });
    }
    const ordered = SAUDI_WEEK.filter((day) => pattern.work_days.includes(day));
    if (ordered.length === 0) return t('patterns.summary.noDays');
    const days = periodsToDays(pattern.periods, { start: '08:00', end: '17:00', breakMinutes: '0' });
    const distinct = new Set(ordered.map((day) => JSON.stringify(effectivePeriods(days, day))));
    if (distinct.size > 1) return `${daysLabel(ordered)} · ${t('patterns.summary.varies')}`;
    return `${daysLabel(ordered)} ${clock.periods(pattern.periods.filter((period) => period.weekday === ordered[0]))}`;
  };
}

/** The clock times of a pattern whose days are alike, each with a mark when it ends the next day. */
function PatternTimes({ pattern }: { pattern: WorkPattern }) {
  const { t } = useScheduleTranslation();
  const clock = useClock();
  const periods = alikePeriods(pattern);
  if (!periods) return null;
  return (
    <span className="flex flex-wrap items-center gap-x-2 gap-y-1 tabular-nums">
      {periods.map((period) => (
        <span key={period.seq} className="inline-flex flex-wrap items-center gap-1">
          {clock.period(period.start_time, period.end_time, false)}
          {period.ends_next_day ? <span className={CHIP}>{t('patterns.cell.nextDay')}</span> : null}
        </span>
      ))}
    </span>
  );
}

const CHIP = 'inline-flex items-center rounded-badge border border-border bg-muted px-2 py-0.5 text-xs text-foreground';

/** What a pattern asks beyond its times: how long a day is, how far the start may move, and when each punch counts. */
function PatternCells({ pattern }: { pattern: WorkPattern }) {
  const { t } = useScheduleTranslation();
  const hours = useHours();
  const clock = useClock();
  const length = dayLengths(pattern);
  const windows = punchWindows(pattern);
  const fixed = pattern.kind === 'FIXED';
  const flexible = pattern.flexible_start_minutes ?? 0;
  const opens = pattern.check_out_opens_before ?? null;
  const none = (
    <span className="text-muted-foreground">
      <span aria-hidden="true">—</span>
      <span className="sr-only">{t('patterns.cell.none')}</span>
    </span>
  );
  const at = ({ time, day }: { time: string; day: number }) =>
    `${clock.time(time)}${day > 0 ? ` ${t('patterns.summary.nextDay')}` : day < 0 ? ` ${t('patterns.cell.dayBefore')}` : ''}`;
  const chips = (from: string, until: string) => (
    <span className="flex flex-col items-start gap-1">
      <span className={CHIP}>{from}</span>
      <span className={CHIP}>{until}</span>
    </span>
  );
  return (
    <>
      <PatternCell label={t('patterns.col.duration')} className="lg:col-span-2">
        {length === null ? (
          none
        ) : (
          <span className="tabular-nums">
            {length.min === length.max
              ? hours(length.min)
              : t('patterns.cell.hoursFromTo', { from: hours(length.min), to: hours(length.max) })}
            {pattern.open_mode === 'WEEKLY' ? ` ${t('patterns.cell.aWeek')}` : ''}
            {length.rest > 0 ? <span className="block text-xs text-muted-foreground">{t('patterns.cell.rest', { n: length.rest })}</span> : null}
          </span>
        )}
      </PatternCell>
      <PatternCell label={t('patterns.col.flexible')} className="lg:col-span-1">
        {fixed && flexible > 0 ? t('common.minutes', { n: flexible }) : none}
      </PatternCell>
      <PatternCell label={t('patterns.col.checkIn')} className="lg:col-span-2">
        {!fixed
          ? none
          : chips(
              windows ? t('patterns.cell.from', { time: at(windows.in_from) }) : t('patterns.cell.beforeStart', { n: pattern.check_in_opens_before }),
              pattern.check_in_closes_after === null
                ? t('patterns.cell.noEnd')
                : windows
                  ? t('patterns.cell.until', { time: at(windows.in_until!) })
                  : t('patterns.cell.afterStart', { n: flexible + pattern.check_in_closes_after }),
            )}
      </PatternCell>
      <PatternCell label={t('patterns.col.checkOut')} className="lg:col-span-2">
        {!fixed
          ? none
          : chips(
              opens === null
                ? t('patterns.cell.noStart')
                : windows
                  ? t('patterns.cell.from', { time: at(windows.out_from!) })
                  : t('patterns.cell.beforeEnd', { n: opens }),
              windows
                ? t('patterns.cell.until', { time: at(windows.out_until) })
                : t(checkOutIsCut(pattern) ? 'patterns.cell.afterEndCut' : 'patterns.cell.afterEnd', { n: flexible + pattern.check_out_closes_after, hours: WINDOW_MAX_MINUTES / 60 }),
            )}
      </PatternCell>
    </>
  );
}

/** What the server stores for an open check-in end, and how late a check-in still counts then: a flexible start adds to it. */
const STORED_CHECK_IN_END = 240;

function DefaultCheckInEnd({ flexible }: { flexible: number }) {
  const { t } = useScheduleTranslation();
  return <p>{flexible > 0 ? t('patterns.defaultConfirm.checkInEndFlexible', { n: STORED_CHECK_IN_END + flexible }) : t('patterns.defaultConfirm.checkInEnd')}</p>;
}

/** One cell; its column's name is written beside it where there is no head row (phone), and read out everywhere. */
function PatternCell({ label, className, children }: { label: string; className: string; children: ReactNode }) {
  return (
    <div className={`col-span-12 flex gap-2 sm:col-span-6 lg:block ${className}`}>
      <span className="shrink-0 text-muted-foreground lg:sr-only">{label}: </span>
      {children}
    </div>
  );
}

type Pending =
  | { action: 'default' | 'deactivate'; pattern: WorkPattern }
  | { action: 'blocked'; pattern: WorkPattern; people: number }
  | null;

function PatternsList() {
  const { t } = useScheduleTranslation();
  const client = useApiClient();
  const pick = usePick();
  const permissions = usePermissions();
  const today = useTodayCivilDate();
  const summary = usePatternSummary();
  const daysLabel = useDaysLabel();
  const [status, setStatus] = useState<StatusFilter>('active');
  const [kind, setKind] = useState<KindFilter>('all');
  const [search, setSearch] = useState('');
  const patterns = usePatterns({ includeInactive: status !== 'active' });
  const [pending, setPending] = useState<Pending>(null);
  const [copying, setCopying] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const canManage = permissions.can(PERMISSION.timeShiftManage);

  const newMenu = canManage ? (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button type="button" className="w-full sm:w-auto">
          <PlusIcon aria-hidden="true" />
          {t('patterns.new.menu')}
          <ChevronDownIcon aria-hidden="true" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">
        <DropdownMenuItem asChild>
          <Link href={TIME_PATHS.newPattern('FIXED')}>{t('patterns.new.fixed')}</Link>
        </DropdownMenuItem>
        <DropdownMenuItem asChild>
          <Link href={TIME_PATHS.newPattern('OPEN')}>{t('patterns.new.open')}</Link>
        </DropdownMenuItem>
        <DropdownMenuItem onSelect={() => setCopying(true)}>{t('patterns.new.copy')}</DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  ) : null;

  if (patterns.load.state.status === 'loading') return <LoadingState lines={5} />;
  if (patterns.load.state.status === 'failed') {
    return <ApiFailureState failure={patterns.load.state.failure} onRetry={patterns.load.reload} />;
  }
  const all = patterns.list;
  const needle = search.trim().toLowerCase();
  const shown = all.filter(
    (pattern) =>
      (status === 'all' || (status === 'active' ? pattern.active : !pattern.active)) &&
      (kind === 'all' || pattern.kind === kind) &&
      (!needle || `${pattern.name_ar} ${pattern.name_en} ${pattern.code}`.toLowerCase().includes(needle)),
  );

  async function toggleActive(pattern: WorkPattern) {
    setFailure(null);
    const outcome = await callApi(() =>
      pattern.active ? scheduleApi.deactivatePattern(client, pattern.id) : scheduleApi.activatePattern(client, pattern.id),
    );
    const name = pick(pattern.name_ar, pattern.name_en);
    if (outcome.ok) {
      setPending(null);
      setNotice(pattern.active ? t('patterns.deactivate.done', { name }) : t('patterns.activate.done', { name }));
      patterns.load.reload();
      return null;
    }
    if (outcome.failure.code === 'IN_USE' || outcome.failure.details.some((detail) => detail.code === 'IN_USE')) {
      setPending({ action: 'blocked', pattern, people: inUseCount(outcome.failure, pattern.people_count) });
      return null;
    }
    return outcome.failure;
  }

  async function makeDefault(pattern: WorkPattern) {
    const body = { ...formToInput(patternToForm(pattern), { applyFrom: addDays(today, 1) }), is_default: true };
    const outcome = await callApi(() => scheduleApi.updatePattern(client, pattern.id, body));
    if (!outcome.ok) return outcome.failure;
    setPending(null);
    setNotice(t('patterns.defaultConfirm.done', { name: pick(pattern.name_ar, pattern.name_en) }));
    patterns.load.reload();
    return null;
  }

  return (
    <>
      <div className="mb-4 flex flex-col gap-3 md:flex-row md:flex-wrap md:items-end">
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-3 md:flex-1">
          <Field label={t('patterns.search')}>
            {(control) => <Input {...control} type="search" name="q" value={search} onChange={(event) => setSearch(event.target.value)} />}
          </Field>
          <Field label={t('patterns.filter.kind')}>
            {(control) => (
              <Select {...control} name="kind" value={kind} onChange={(event) => setKind(event.target.value as KindFilter)}>
                <option value="all">{t('patterns.filter.all')}</option>
                <option value="FIXED">{t('patterns.kind.fixed')}</option>
                <option value="OPEN">{t('patterns.kind.open')}</option>
              </Select>
            )}
          </Field>
          <Field label={t('patterns.filter.status')}>
            {(control) => (
              <Select {...control} name="status" value={status} onChange={(event) => setStatus(event.target.value as StatusFilter)}>
                <option value="active">{t('patterns.status.active')}</option>
                <option value="inactive">{t('patterns.status.inactive')}</option>
                <option value="all">{t('patterns.status.all')}</option>
              </Select>
            )}
          </Field>
        </div>
        {newMenu}
      </div>
      <Notice text={notice} />
      {failure ? <RefusalMessage failure={failure} /> : null}
      {all.length === 0 && status === 'active' ? (
        <EmptyState icon={CalendarClockIcon} title={t('patterns.emptyTitle')} description={t('patterns.empty')} action={newMenu} />
      ) : shown.length === 0 ? (
        <EmptyState icon={CalendarClockIcon} title={t('patterns.emptyTitle')} description={t('patterns.emptyFiltered')} />
      ) : (
        <section aria-label={t('patterns.caption')} className="overflow-hidden rounded-card border border-border bg-card">
          <div
            aria-hidden="true"
            className="hidden bg-muted px-4 py-3 text-sm font-medium text-muted-foreground lg:grid lg:grid-cols-12 lg:gap-4"
          >
            <span className="col-span-4">{t('patterns.col.name')}</span>
            <span className="col-span-2">{t('patterns.col.duration')}</span>
            <span className="col-span-1">{t('patterns.col.flexible')}</span>
            <span className="col-span-2">{t('patterns.col.checkIn')}</span>
            <span className="col-span-2">{t('patterns.col.checkOut')}</span>
          </div>
          <ul className="divide-y divide-border">
            {shown.map((pattern) => {
              const name = pick(pattern.name_ar, pattern.name_en);
              return (
                <li
                  key={pattern.id}
                  aria-label={name}
                  className="grid grid-cols-12 gap-x-3 gap-y-2 px-4 py-3 text-sm lg:items-start lg:gap-4"
                >
                  <div className="col-span-10 flex min-w-0 gap-2 lg:col-span-4">
                    <PatternSwatch color={pattern.color} className="mt-1" />
                    <div className="flex min-w-0 flex-col items-start gap-1">
                      <PatternTimes pattern={pattern} />
                      <div className="flex flex-wrap items-center gap-2">
                        {canManage ? (
                          <Link href={TIME_PATHS.pattern(pattern.id)} className="font-medium underline-offset-4 hover:underline">
                            {name}
                          </Link>
                        ) : (
                          <span className="font-medium">{name}</span>
                        )}
                        {pattern.is_default ? (
                          <Badge tone="info" icon={StarIcon}>
                            {t('patterns.default')}
                          </Badge>
                        ) : null}
                        {!pattern.active ? (
                          <Badge tone="muted" icon={CalendarClockIcon}>
                            {t('patterns.status.inactive')}
                          </Badge>
                        ) : null}
                        {pattern.warnings.length > 0 ? (
                          <Badge tone="warning" icon={TriangleAlertIcon}>
                            {t('patterns.warnings', { count: pattern.warnings.length })}
                          </Badge>
                        ) : null}
                      </div>
                      <p className="flex flex-wrap gap-x-3 text-xs text-muted-foreground">
                        <span>{pattern.kind === 'FIXED' ? t('patterns.kind.fixed') : t('patterns.kind.open')}</span>
                        <span>{alikePeriods(pattern) ? daysLabel(pattern.work_days) : summary(pattern)}</span>
                        <span className="tabular-nums" title={t('patterns.peopleHint')}>
                          {t('patterns.people', { count: pattern.people_count })}
                        </span>
                      </p>
                    </div>
                  </div>
                  <div className="col-span-2 justify-self-end lg:order-last lg:col-span-1">
                    {canManage ? (
                      <PatternMenu
                        pattern={pattern}
                        name={name}
                        onCopy={() => navigate(TIME_PATHS.newPattern(pattern.kind, pattern.id))}
                        onDefault={() => setPending({ action: 'default', pattern })}
                        onToggle={() =>
                          pattern.active ? setPending({ action: 'deactivate', pattern }) : void toggleActive(pattern).then(setFailure)
                        }
                      />
                    ) : null}
                  </div>
                  <PatternCells pattern={pattern} />
                </li>
              );
            })}
          </ul>
        </section>
      )}
      {copying ? <CopyPatternDialog patterns={all.filter((pattern) => pattern.active)} onClose={() => setCopying(false)} /> : null}
      {pending?.action === 'default' ? (
        <ConfirmDialog
          title={t('patterns.defaultConfirm.title')}
          confirmLabel={t('patterns.defaultConfirm.do')}
          onConfirm={() => makeDefault(pending.pattern)}
          onClose={() => setPending(null)}
        >
          <p>{t('patterns.defaultConfirm.text', { name: pick(pending.pattern.name_ar, pending.pattern.name_en) })}</p>
          {pending.pattern.kind === 'FIXED' && pending.pattern.check_in_closes_after === null ? <DefaultCheckInEnd flexible={pending.pattern.flexible_start_minutes ?? 0} /> : null}
        </ConfirmDialog>
      ) : null}
      {pending?.action === 'deactivate' ? (
        <ConfirmDialog
          title={t('patterns.deactivate.title')}
          confirmLabel={t('patterns.deactivate.do')}
          destructive
          onConfirm={() => toggleActive(pending.pattern)}
          onClose={() => setPending(null)}
        >
          <p>{t('patterns.deactivate.text', { name: pick(pending.pattern.name_ar, pending.pattern.name_en) })}</p>
        </ConfirmDialog>
      ) : null}
      {pending?.action === 'blocked' ? (
        <Dialog open onOpenChange={(open) => (!open ? setPending(null) : undefined)}>
          <DialogContent closeLabel={t('common.close')}>
            <DialogTitle>{t('patterns.deactivate.title')}</DialogTitle>
            <DialogDescription>
              {t('patterns.deactivate.blocked', { people: t('common.employees', { count: pending.people }) })}
            </DialogDescription>
            <DialogFooter>
              <Button type="button" variant="outline" onClick={() => setPending(null)}>
                {t('common.close')}
              </Button>
              <Button asChild>
                <Link href={TIME_PATHS.rosterForPattern(pending.pattern.id)}>{t('patterns.deactivate.blockedLink')}</Link>
              </Button>
            </DialogFooter>
          </DialogContent>
        </Dialog>
      ) : null}
    </>
  );
}

function PatternMenu({
  pattern,
  name,
  onCopy,
  onDefault,
  onToggle,
}: {
  pattern: WorkPattern;
  name: string;
  onCopy: () => void;
  onDefault: () => void;
  onToggle: () => void;
}) {
  const { t } = useScheduleTranslation();
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button type="button" size="icon" variant="ghost" aria-label={t('patterns.menu.label', { name })}>
          <EllipsisVerticalIcon aria-hidden="true" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">
        <DropdownMenuItem asChild>
          <Link href={TIME_PATHS.pattern(pattern.id)}>{t('patterns.menu.edit')}</Link>
        </DropdownMenuItem>
        <DropdownMenuItem onSelect={onCopy}>
          <CopyIcon aria-hidden="true" />
          {t('patterns.menu.copy')}
        </DropdownMenuItem>
        {!pattern.is_default && pattern.active ? <DropdownMenuItem onSelect={onDefault}>{t('patterns.menu.default')}</DropdownMenuItem> : null}
        {!pattern.is_default ? (
          <DropdownMenuItem onSelect={onToggle}>{pattern.active ? t('patterns.menu.deactivate') : t('patterns.menu.activate')}</DropdownMenuItem>
        ) : null}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/** «نسخ نمط قائم»: choose the pattern and the kind of the copy, then the editor opens prefilled. */
function CopyPatternDialog({ patterns, onClose }: { patterns: readonly WorkPattern[]; onClose: () => void }) {
  const { t } = useScheduleTranslation();
  const pick = usePick();
  const [id, setId] = useState(patterns[0]?.id ?? '');
  const chosen = patterns.find((pattern) => pattern.id === id);
  const [kind, setKind] = useState<PatternKind>(chosen?.kind ?? 'FIXED');
  return (
    <Dialog open onOpenChange={(open) => (!open ? onClose() : undefined)}>
      <DialogContent closeLabel={t('common.close')}>
        <DialogTitle>{t('patterns.copy.title')}</DialogTitle>
        <DialogDescription>{t('patterns.copy.description')}</DialogDescription>
        <Field label={t('patterns.copy.pattern')} required>
          {(control) => (
            <Select
              {...control}
              name="copy_of"
              value={id}
              onChange={(event) => {
                setId(event.target.value);
                const next = patterns.find((pattern) => pattern.id === event.target.value);
                if (next) setKind(next.kind);
              }}
            >
              <option value="">{t('patterns.copy.choose')}</option>
              {patterns.map((pattern) => (
                <option key={pattern.id} value={pattern.id}>
                  {pick(pattern.name_ar, pattern.name_en)}
                </option>
              ))}
            </Select>
          )}
        </Field>
        <Field label={t('patterns.copy.kind')}>
          {(control) => (
            <Select {...control} name="copy_kind" value={kind} onChange={(event) => setKind(event.target.value as PatternKind)}>
              <option value="FIXED">{t('patterns.kind.fixed')}</option>
              <option value="OPEN">{t('patterns.kind.open')}</option>
            </Select>
          )}
        </Field>
        <DialogFooter>
          <Button type="button" variant="outline" onClick={onClose}>
            {t('common.cancel')}
          </Button>
          <Button type="button" disabled={!id} onClick={() => navigate(TIME_PATHS.newPattern(kind, id))}>
            {t('patterns.copy.go')}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
