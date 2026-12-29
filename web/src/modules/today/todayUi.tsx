import { CalendarClockIcon, type LucideIcon } from 'lucide-react';
import type { ReactNode } from 'react';
import { Link } from '@/app/router';
import { ApiFailureState, EmptyState, LoadingState, StaleNotice } from '@/components/states';
import type { LoadState } from '@/lib/apiResult';
import { useTodayCivilDate } from '@/lib/date';
import { cn } from '@/lib/utils';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { Badge, Ltr, useBilingual } from '@/modules/people/peopleUi';
import { TODAY_CARD_LIMIT, type TodayEmployeeRef } from './todayApi';
import { useTodayTranslation } from './useTodayTranslation';

/**
 * The board's `as_of` is the server's civil day (Asia/Riyadh). A card is stale when that day is not
 * today any more, i.e. the page was left open past midnight (spec §5: never show stale data silently).
 */
export function isStale(asOf: string, today: string): boolean {
  return /^\d{4}-\d{2}-\d{2}$/.test(asOf) && asOf !== today;
}

/** Start of a civil day in Saudi time, as the instant `StaleNotice` formats. */
function startOfDay(civil: string): string {
  return `${civil}T00:00:00+03:00`;
}

/** "In 4 days" / "Tomorrow" / "Today" / "4 days ago": urgent (≤ 7 days or passed) in the danger tone. */
export function DaysLeft({ days }: { days: number }) {
  const { t } = useTodayTranslation();
  const text =
    days < 0
      ? t('contracts.passed', { n: -days })
      : days === 0
        ? t('contracts.todayLabel')
        : days === 1
          ? t('contracts.inOneDay')
          : t('contracts.inDays', { n: days });
  return (
    <Badge tone={days <= 7 ? 'danger' : 'warning'} icon={CalendarClockIcon}>
      {text}
    </Badge>
  );
}

/** The first `TODAY_CARD_LIMIT` rows; the card says how many more the full list has. */
export function firstRows<T>(rows: T[]): { shown: T[]; more: number } {
  return { shown: rows.slice(0, TODAY_CARD_LIMIT), more: Math.max(0, rows.length - TODAY_CARD_LIMIT) };
}

export function MoreRows({ n }: { n: number }) {
  const { t } = useTodayTranslation();
  return n > 0 ? <p className="text-xs text-muted-foreground">{t('card.more', { n })}</p> : null;
}

export const linkClasses =
  'rounded-input text-primary outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring';

/** A count chip in a card header: text, never colour alone. */
export function CountChip({ children, tone = 'muted' }: { children: ReactNode; tone?: 'muted' | 'warning' | 'danger' }) {
  return (
    <span
      className={cn(
        'inline-flex items-center whitespace-nowrap rounded-badge border px-2 py-0.5 text-xs font-medium tabular-nums',
        tone === 'danger'
          ? 'border-danger-border bg-danger-bg text-danger-fg'
          : tone === 'warning'
            ? 'border-warning-border bg-warning-bg text-warning-fg'
            : 'border-border bg-muted text-muted-foreground',
      )}
    >
      {children}
    </span>
  );
}

interface TodayCardProps<T> {
  /** Stable id: the heading id and the test hook. */
  id: string;
  title: string;
  icon: LucideIcon;
  state: LoadState<T>;
  onRetry: () => void;
  /** Count chips next to the title (only once data is there). */
  summary?: (data: T) => ReactNode;
  /** A control under the title (e.g. a window switch); shown in every state. */
  controls?: ReactNode;
  isEmpty: (data: T) => boolean;
  emptyText: string;
  /** `as_of` (civil date) of the data, for the stale flag. */
  asOf?: (data: T) => string;
  viewAll?: { href: string; label?: string };
  className?: string;
  children: (data: T) => ReactNode;
}

/**
 * One board section: its own loading / empty / error / denied / stale state, so one failing or
 * forbidden section never blanks the board (each section is its own call and its own permission).
 */
export function TodayCard<T>({
  id,
  title,
  icon: Icon,
  state,
  onRetry,
  summary,
  controls,
  isEmpty,
  emptyText,
  asOf,
  viewAll,
  className,
  children,
}: TodayCardProps<T>) {
  const { t } = useTodayTranslation();
  const today = useTodayCivilDate();
  const headingId = `today-${id}-title`;
  return (
    <section
      aria-labelledby={headingId}
      data-testid={`today-${id}`}
      className={cn('flex min-w-0 flex-col gap-4 rounded-card border border-border bg-card p-4 text-card-foreground sm:p-5', className)}
    >
      <header className="flex flex-wrap items-center gap-2">
        <Icon aria-hidden="true" className="size-5 shrink-0 text-muted-foreground" />
        <h2 id={headingId} className="flex-1 text-base font-semibold">
          {title}
        </h2>
        {state.status === 'ready' && summary ? <div className="flex flex-wrap gap-1.5">{summary(state.data)}</div> : null}
      </header>
      {controls}
      <div className="flex min-w-0 flex-1 flex-col gap-3">
        {state.status === 'loading' ? (
          <LoadingState lines={3} />
        ) : state.status === 'failed' ? (
          <ApiFailureState failure={state.failure} onRetry={onRetry} headingLevel={3} />
        ) : (
          <>
            {asOf && isStale(asOf(state.data), today) ? (
              <StaleNotice asOf={startOfDay(asOf(state.data))} onRefresh={onRetry} />
            ) : null}
            {isEmpty(state.data) ? (
              <EmptyState icon={Icon} title={title} description={emptyText} headingLevel={3} className="py-6" />
            ) : (
              children(state.data)
            )}
          </>
        )}
      </div>
      {viewAll ? (
        <footer>
          <Link href={viewAll.href} className={cn(linkClasses, 'text-sm font-medium')}>
            {viewAll.label ?? t('card.viewAll')}
          </Link>
        </footer>
      ) : null}
    </section>
  );
}

/** A plain list of rows inside a card. */
export function CardList({ label, children }: { label: string; children: ReactNode }) {
  return (
    <ul aria-label={label} className="flex flex-col divide-y divide-border">
      {children}
    </ul>
  );
}

export function CardRow({ children, aside }: { children: ReactNode; aside?: ReactNode }) {
  return (
    <li className="flex flex-wrap items-start justify-between gap-x-3 gap-y-1 py-2.5 first:pt-0 last:pb-0">
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">{children}</div>
      {aside ? <div className="shrink-0">{aside}</div> : null}
    </li>
  );
}

/** The employee's name (link to the profile) with the code under it. */
export function EmployeeName({ employee }: { employee: TodayEmployeeRef }) {
  const { pick } = useBilingual();
  return (
    <span className="flex min-w-0 flex-col">
      <Link href={PEOPLE_PATHS.employee(employee.id)} className={cn(linkClasses, 'truncate font-medium')}>
        {pick(employee.full_name_ar, employee.full_name_en)}
      </Link>
      <span className="text-xs text-muted-foreground">
        <Ltr>{employee.employee_code}</Ltr>
      </span>
    </span>
  );
}

declare module 'react' {
  interface CSSProperties {
    /** Bar length in `BarList` (a percentage), read by the `w-(--bar-size)` utility. */
    '--bar-size'?: string;
  }
}

export interface BarDatum {
  id: string;
  label: string;
  value: number;
}

/**
 * A horizontal bar chart without a chart library: one row per group, the bar grows from inline-start
 * (right in Arabic). The numbers are text (the bars are decoration), so the chart reads the same to a
 * screen reader as a list "name: count".
 */
export function BarList({ label, data, rowText }: { label: string; data: BarDatum[]; rowText: (d: BarDatum) => string }) {
  const max = Math.max(1, ...data.map((d) => d.value));
  return (
    <ul aria-label={label} className="flex flex-col gap-2.5">
      {data.map((d) => (
        <li key={d.id} className="flex flex-col gap-1">
          <span className="sr-only">{rowText(d)}</span>
          <div aria-hidden="true" className="flex items-baseline justify-between gap-3 text-sm">
            <span className="truncate">{d.label}</span>
            <span className="font-medium tabular-nums">{d.value}</span>
          </div>
          <div aria-hidden="true" className="h-2 w-full overflow-hidden rounded-badge bg-muted">
            <div
              className="h-full w-(--bar-size) rounded-badge bg-primary"
              style={{ '--bar-size': `${Math.round((d.value / max) * 100)}%` }}
            />
          </div>
        </li>
      ))}
    </ul>
  );
}
