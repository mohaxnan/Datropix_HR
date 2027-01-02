import { instantToCivilDate } from '@datropix/date-utils';
import { ArrowDownIcon, ArrowUpIcon, ChevronsUpDownIcon, GavelIcon, InfoIcon, PaperclipIcon, PlusIcon } from 'lucide-react';
import { type ReactNode, useRef, useState } from 'react';
import { currentLocale } from '@/app/i18n';
import { Link, navigate, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { focusRingClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { FilterTabs, LoadMore, Ltr, TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { usePaged } from '@/modules/approvals/usePaged';
import { formatSar } from '@/modules/payroll/payrollModel';
import { type Categories, useCategories } from './categories';
import { disciplineApi } from './disciplineApi';
import { takesMoney } from './disciplineModel';
import { DisciplineTabs } from './DisciplineTabs';
import type { ViolationCategoryCount, ViolationLogEntry, ViolationLogPage } from './disciplineTypes';
import { LogStateBadge, Money, SeverityBadge, TellingBadge, tdClasses, thClasses, useOccurrenceLabel, usePenaltyLabel, useTypeName } from './disciplineUi';
import { LogFilterBar } from './LogFilterBar';
import { LOG_STATES, type LogFilters, type LogSort, isFiltered, keepSearch, logEntryHref, logHref, logQuery, readLogFilters, reasonOfState } from './logModel';
import { DISCIPLINE_PATHS } from './paths';
import { RecordViolationDialog } from './RecordViolationDialog';
import { type Severities, useSeverities } from './severities';
import { useDisciplineTranslation } from './useDisciplineTranslation';

/** "50+" when the first page is full: the list of objections has no count of its own. */
const countText = (items: number, hasMore: boolean): string => (hasMore ? `${items}+` : String(items));

/**
 * «بحاجة لإجراء» (spec 09 §1), for who answers objections: those to answer and the overdue ones. What waits for a
 * decision is in the tab of the open ones. A chip with 0 is not shown.
 */
function ObjectionChips() {
  const { t } = useDisciplineTranslation();
  const client = useApiClient();
  const open = useApiLoad(() => disciplineApi.listObjections(client, { status: 'SUBMITTED', limit: 50 }), [client]);
  const overdue = useApiLoad(() => disciplineApi.listObjections(client, { overdue: true, limit: 50 }), [client]);
  const chips = [
    { key: 'objections', list: open.state, href: DISCIPLINE_PATHS.objections as string, danger: false },
    { key: 'overdue', list: overdue.state, href: `${DISCIPLINE_PATHS.objections}?overdue=1`, danger: true },
  ].flatMap(({ list, ...chip }) => (list.status === 'ready' && list.data.items.length > 0 ? [{ ...chip, count: countText(list.data.items.length, list.data.page.has_more) }] : []));
  if (chips.length === 0) return null;
  return (
    <section aria-labelledby="needs-action-title" className="mb-4">
      <h2 id="needs-action-title" className="mb-2 text-sm font-medium text-muted-foreground">
        {t('needs.title')}
      </h2>
      <ul className="flex flex-wrap gap-2">
        {chips.map((chip) => (
          <li key={chip.key}>
            <Button type="button" size="sm" variant="outline" onClick={() => navigate(chip.href)} className={chip.danger ? 'border-danger-border text-danger-fg' : undefined}>
              {t(`needs.${chip.key}`)}
              <span className="rounded-badge bg-muted px-1.5 text-xs tabular-nums">{chip.count}</span>
            </Button>
          </li>
        ))}
      </ul>
    </section>
  );
}

/** How many of each category fit the other filters; pressed, the list shows that one only. One whose rule is gone has no category to ask for. */
export function CategoryCounts({ counts, categories, value, onChange }: { counts: readonly ViolationCategoryCount[]; categories: Categories; value: string; onChange: (category: string) => void }) {
  const { t } = useDisciplineTranslation();
  if (counts.length === 0) return null;
  return (
    <div role="group" aria-label={t('log.byCategory')} className="mb-4 flex flex-wrap items-center gap-2 text-sm">
      <span className="text-muted-foreground">{t('log.byCategory')}</span>
      {counts.map(({ category, count }) =>
        category === null ? (
          <span key="none" className="text-muted-foreground">
            {`${t('log.ruleGone')} (${count})`}
          </span>
        ) : (
          <Button key={category} type="button" size="sm" variant={value === category ? 'secondary' : 'outline'} aria-pressed={value === category} onClick={() => onChange(value === category ? '' : category)}>
            {`${categories.name(category)} (${count})`}
          </Button>
        ),
      )}
    </div>
  );
}

/** `/discipline/violations`: the log of all violations the reader may see, with its counts, search, filters and order. */
export function ViolationsPage() {
  const { t, i18n } = useDisciplineTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const filters = readLogFilters(useLocationSearch());
  const query = logQuery(filters, currentLocale(i18n));
  const list = usePaged<ViolationLogEntry, ViolationLogPage>((cursor) => disciplineApi.log(client, query, cursor), [client, JSON.stringify(query)]);
  const categories = useCategories();
  const severities = useSeverities();
  const [recording, setRecording] = useState(false);
  const mayRecord = can(PERMISSION.disciplineRecord);
  const filtered = isFiltered(filters);
  // The counts stay while the next list is read.
  const lastPage = useRef<Pick<ViolationLogPage, 'counts' | 'by_category'> | null>(null);
  if (list.state.status === 'ready') lastPage.current = list.state.data;
  const counts = lastPage.current?.counts ?? null;
  const countOf = (key: 'ALL' | (typeof LOG_STATES)[number]) => (counts ? { ALL: counts.all, OPEN: counts.open, CLOSED: counts.closed, EXEMPTED: counts.exempted, EXPIRED: counts.expired ?? null }[key] : null);

  function apply(next: LogFilters) {
    keepSearch(next.q);
    navigate(logHref(next), { replace: true });
    // The address says only that there is a search: another word is the same address.
    if (logHref(next) === logHref(filters)) setSearch(next.q);
  }
  const [, setSearch] = useState(filters.q);

  return (
    <>
      <PageHeader
        title={t('log.title')}
        actions={
          <>
            {can(PERMISSION.disciplineObjectionDecide) ? (
              <Button asChild variant="outline">
                <Link href={DISCIPLINE_PATHS.objections}>{t('obj.queue')}</Link>
              </Button>
            ) : null}
            {can(PERMISSION.disciplineReport) ? (
              <Button asChild variant="outline">
                <Link href={DISCIPLINE_PATHS.newReport}>{t('report.action')}</Link>
              </Button>
            ) : null}
            {mayRecord ? (
              <Button type="button" onClick={() => setRecording(true)}>
                <PlusIcon aria-hidden="true" />
                {t('list.record')}
              </Button>
            ) : null}
          </>
        }
      />
      <DisciplineTabs current="log" />
      <p className="mb-4 flex flex-wrap items-center gap-x-2 gap-y-1 rounded-card border border-info-border bg-info-bg px-4 py-3 text-sm text-info-fg">
        <InfoIcon className="size-4 shrink-0" aria-hidden="true" />
        {counts && !filtered ? <span>{t('log.reportedSoFar', { n: counts.all })}</span> : null}
        <Link href={DISCIPLINE_PATHS.table} className={cn('font-medium underline underline-offset-4', focusRingClasses)}>
          {t('log.rulesLink')}
        </Link>
      </p>
      {can(PERMISSION.disciplineObjectionDecide) ? <ObjectionChips /> : null}
      <LogFilterBar filters={filters} categories={categories} severities={severities} onApply={apply} />
      <FilterTabs
        label={t('list.filter')}
        tabs={(['ALL', ...LOG_STATES] as const).map((key) => {
          const n = countOf(key);
          return { key, label: n === null ? t(`log.state.${key}`) : `${t(`log.state.${key}`)} (${n})` };
        })}
        value={filters.state || 'ALL'}
        onChange={(key) => apply({ ...filters, state: key === 'ALL' ? '' : key })}
      />
      <CategoryCounts counts={lastPage.current?.by_category ?? []} categories={categories} value={filters.category} onChange={(category) => apply({ ...filters, category })} />
      {list.state.status === 'loading' ? (
        <LoadingState lines={6} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : list.items.length === 0 ? (
        <EmptyState
          icon={GavelIcon}
          title={filtered ? t('list.emptyFiltered') : t('list.emptyTitle')}
          description={filtered ? undefined : t('list.empty')}
          action={
            !filtered && mayRecord ? (
              <Button type="button" onClick={() => setRecording(true)}>
                {t('list.record')}
              </Button>
            ) : undefined
          }
        />
      ) : (
        <>
          <LogTable items={list.items} categories={categories} severities={severities} filters={filters} onSort={(sort, order) => apply({ ...filters, sort, order })} />
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
        </>
      )}
      {recording ? (
        <RecordViolationDialog onClose={() => setRecording(false)} onCreated={(violation) => navigate(`${DISCIPLINE_PATHS.violation(violation.id)}?new=1`)} />
      ) : null}
    </>
  );
}

/** A head that sorts the list; pressed again it turns the order round. */
function SortHead({ sort, filters, onSort, children }: { sort: LogSort; filters: LogFilters; onSort: (sort: LogSort, order: 'ASC' | 'DESC') => void; children: ReactNode }) {
  const active = filters.sort === sort;
  const Icon = !active ? ChevronsUpDownIcon : filters.order === 'ASC' ? ArrowUpIcon : ArrowDownIcon;
  // Names begin with the first letter, everything else with the newest or the highest.
  const next = active ? (filters.order === 'ASC' ? 'DESC' : 'ASC') : sort === 'NAME' ? 'ASC' : 'DESC';
  return (
    <th scope="col" className={thClasses} aria-sort={active ? (filters.order === 'ASC' ? 'ascending' : 'descending') : 'none'}>
      <button type="button" className={cn('inline-flex min-h-6 cursor-pointer items-center gap-1 rounded-input font-medium hover:text-foreground', focusRingClasses)} onClick={() => onSort(sort, next)}>
        {children}
        <Icon className={cn('size-3.5 shrink-0', !active && 'opacity-60')} aria-hidden="true" />
      </button>
    </th>
  );
}

/** What the penalty is and takes. After an objection or an exemption the recorded amount is no longer what is taken, so it is not shown as such. */
function PenaltyCell({ entry }: { entry: ViolationLogEntry }) {
  const { t } = useDisciplineTranslation();
  const penaltyLabel = usePenaltyLabel();
  const line = !takesMoney(entry.penalty.kind) ? null : entry.state === 'EXEMPTED' ? (
    entry.deducted_amount > 0 ? t('log.takenBefore', { amount: formatSar(entry.deducted_amount) }) : null
  ) : entry.status === 'REJECTED' || entry.status === 'CANCELLED' ? null : entry.objection_status === 'AMENDED' ? (
    t('log.reducedAmount')
  ) : (
    <>
      <Money halalas={entry.deduction_amount} unit /> · {t(`deduction.${entry.deduction_status}`)}
    </>
  );
  return (
    <>
      {penaltyLabel(entry.penalty)}
      {line ? <span className="block text-xs text-muted-foreground">{line}</span> : null}
    </>
  );
}

function LogTable({ items, categories, severities, filters, onSort }: { items: readonly ViolationLogEntry[]; categories: Categories; severities: Severities; filters: LogFilters; onSort: (sort: LogSort, order: 'ASC' | 'DESC') => void }) {
  const { t } = useDisciplineTranslation();
  const dates = useDateFormatters();
  const pick = usePick();
  const typeName = useTypeName();
  const occurrenceLabel = useOccurrenceLabel();
  const caption = t('list.caption');
  const nameOf = (person: { full_name_ar: string; full_name_en: string }) => pick(person.full_name_ar, person.full_name_en);
  const linkClasses = cn('rounded-input text-primary underline-offset-4 hover:underline', focusRingClasses);
  const clip = (entry: ViolationLogEntry) =>
    entry.attachment_count > 0 ? (
      <span className="inline-flex items-center gap-1 text-xs text-muted-foreground">
        <PaperclipIcon className="size-3.5" aria-hidden="true" />
        <span aria-hidden="true">{entry.attachment_count}</span>
        <span className="sr-only">{t('log.file', { n: entry.attachment_count })}</span>
      </span>
    ) : null;
  const expiry = (entry: ViolationLogEntry) =>
    entry.expires_on ? <span className="block text-xs text-muted-foreground">{t(entry.state === 'EXPIRED' ? 'log.countedUntil' : 'log.countsUntil', { date: dates.civil(entry.expires_on) })}</span> : null;
  return (
    <>
      <ul aria-label={caption} className="flex flex-col gap-3 md:hidden">
        {items.map((entry) => (
          <li key={entry.id} className="flex flex-col gap-2 rounded-card border border-border bg-card p-3 text-sm">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <Link href={logEntryHref(entry.id, filters)} className={cn('font-medium', linkClasses)}>
                {nameOf(entry.employee)}
              </Link>
              <span className="text-xs text-muted-foreground">
                <Ltr>{entry.number}</Ltr> · {dates.civil(entry.occurred_on)}
              </span>
            </div>
            <span>
              {typeName(entry)}
              <span className="block text-xs text-muted-foreground">
                {entry.category ? <>{categories.name(entry.category)} · </> : null}
                {occurrenceLabel(entry.prior_count + 1)}
              </span>
            </span>
            <span className="text-muted-foreground">
              <PenaltyCell entry={entry} />
            </span>
            <div className="flex flex-wrap items-center gap-2">
              <LogStateBadge state={entry.state} />
              <TellingBadge telling={entry.telling} />
              {entry.severity ? <SeverityBadge severity={entry.severity} severities={severities} /> : null}
              <span className="text-xs text-muted-foreground">{t(`log.why.${reasonOfState(entry)}`)}</span>
              {expiry(entry)}
              {clip(entry)}
            </div>
          </li>
        ))}
      </ul>
      <div className="hidden md:block">
        <TableRegion label={caption}>
          <table className="w-full text-sm">
            <caption className="sr-only">{caption}</caption>
            <thead className="bg-muted text-muted-foreground">
              <tr>
                <th scope="col" className={thClasses}>{t('log.col.number')}</th>
                {/* The numbers are given in the order of recording, so this is the order of the day it was recorded. */}
                <SortHead sort="NUMBER" filters={filters} onSort={onSort}>{t('log.col.createdAt')}</SortHead>
                <SortHead sort="NAME" filters={filters} onSort={onSort}>{t('log.col.employee')}</SortHead>
                <th scope="col" className={thClasses}>{t('log.col.violation')}</th>
                <th scope="col" className={thClasses}>{t('log.category')}</th>
                <SortHead sort="OCCURRED_ON" filters={filters} onSort={onSort}>{t('log.col.occurredOn')}</SortHead>
                <SortHead sort="SEVERITY" filters={filters} onSort={onSort}>{t('log.col.severity')}</SortHead>
                <th scope="col" className={thClasses}>{t('log.col.reporter')}</th>
                <th scope="col" className={thClasses}>{t('log.col.penalty')}</th>
                <th scope="col" className={thClasses}>{t('log.col.state')}</th>
              </tr>
            </thead>
            <tbody>
              {items.map((entry) => (
                <tr key={entry.id} className="border-t border-border hover:bg-accent/40">
                  <td className={tdClasses}>
                    <span className="inline-flex flex-col gap-1">
                      <Ltr>{entry.number}</Ltr>
                      {clip(entry)}
                    </span>
                  </td>
                  <td className={tdClasses}>{dates.civil(instantToCivilDate(entry.created_at))}</td>
                  <th scope="row" className={cn(thClasses, 'min-w-40 align-top')}>
                    <Link href={logEntryHref(entry.id, filters)} className={linkClasses}>
                      {nameOf(entry.employee)}
                    </Link>
                    <span className="block text-xs font-normal text-muted-foreground">
                      <Ltr>{entry.employee.employee_code}</Ltr>
                      {entry.job_title_ar || entry.job_title_en ? <> · {pick(entry.job_title_ar ?? '', entry.job_title_en ?? '')}</> : null}
                    </span>
                  </th>
                  <td className={cn(tdClasses, 'min-w-48')}>
                    <span className="line-clamp-2">{typeName(entry)}</span>
                    <span className="block text-xs text-muted-foreground">{occurrenceLabel(entry.prior_count + 1)}</span>
                  </td>
                  <td className={tdClasses}>{entry.category ? categories.name(entry.category) : '—'}</td>
                  <td className={tdClasses}>
                    {dates.civil(entry.occurred_on)}
                    {entry.occurred_time ? (
                      <span className="block text-xs text-muted-foreground">
                        <Ltr>{entry.occurred_time}</Ltr>
                      </span>
                    ) : null}
                  </td>
                  <td className={tdClasses}>
                    <SeverityBadge severity={entry.severity} severities={severities} />
                  </td>
                  <td className={tdClasses}>{entry.reporter ? nameOf(entry.reporter) : <span className="text-muted-foreground">{t('log.noReporter')}</span>}</td>
                  <td className={tdClasses}>
                    <PenaltyCell entry={entry} />
                  </td>
                  <td className={tdClasses}>
                    <LogStateBadge state={entry.state} />
                    <span className="mt-1 block text-xs text-muted-foreground">{t(`log.why.${reasonOfState(entry)}`)}</span>
                    {expiry(entry)}
                    {entry.telling ? (
                      <span className="mt-1 block">
                        <TellingBadge telling={entry.telling} />
                      </span>
                    ) : null}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </TableRegion>
      </div>
    </>
  );
}
