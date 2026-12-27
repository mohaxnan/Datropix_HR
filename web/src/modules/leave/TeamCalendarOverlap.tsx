import { UsersIcon } from 'lucide-react';
import { type KeyboardEvent, type ReactNode, useRef } from 'react';
import { EmptyState } from '@/components/states';
import { InlineMessage } from '@/components/ui/field';
import { useDateFormatters } from '@/lib/date';
import { HalfDayLine } from './HalfDayUi';
import type { LeaveRequest } from './leaveTypes';
import { LeaveStatusBadge } from './leaveUi';
import { CALENDAR_TABS, type CalendarTab, overlapSpans } from './teamCalendarModel';
import { useLeaveTranslation } from './useLeaveTranslation';

const PANEL_ID = 'leave-calendar-panel';
const tabId = (tab: CalendarTab) => `leave-calendar-tab-${tab}`;

/** The two views of the team calendar (T-0254 S5) as tabs: arrows, Home and End move between them. */
export function CalendarTabs({ value, onChange }: { value: CalendarTab; onChange: (tab: CalendarTab) => void }) {
  const { t } = useLeaveTranslation();
  const buttons = useRef<Array<HTMLButtonElement | null>>([]);

  function onKey(event: KeyboardEvent<HTMLButtonElement>, index: number) {
    // Right-to-left first: the next tab is on the left in Arabic.
    const forward = document.documentElement.dir === 'rtl' ? 'ArrowLeft' : 'ArrowRight';
    const back = forward === 'ArrowLeft' ? 'ArrowRight' : 'ArrowLeft';
    const last = CALENDAR_TABS.length - 1;
    const next = { [forward]: index === last ? 0 : index + 1, [back]: index === 0 ? last : index - 1, Home: 0, End: last }[event.key];
    if (next === undefined) return;
    event.preventDefault();
    onChange(CALENDAR_TABS[next]!);
    buttons.current[next]?.focus();
  }

  return (
    <div role="tablist" aria-label={t('calendar.tab.label')} className="mb-4 flex flex-wrap gap-2 border-b border-border">
      {CALENDAR_TABS.map((key, index) => (
        <button
          key={key}
          ref={(element) => {
            buttons.current[index] = element;
          }}
          type="button"
          role="tab"
          id={tabId(key)}
          aria-selected={key === value}
          aria-controls={PANEL_ID}
          tabIndex={key === value ? 0 : -1}
          onKeyDown={(event) => onKey(event, index)}
          onClick={() => onChange(key)}
          className="-mb-px min-h-(--control-height) border-b-2 border-transparent px-3 text-sm font-medium text-muted-foreground outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring aria-selected:border-primary aria-selected:text-foreground"
        >
          {t(`calendar.tab.${key}`)}
        </button>
      ))}
    </div>
  );
}

/** What stands above both views, then the chosen view as the panel of its tab. */
export function CalendarFrame({ top, tab, children }: { top: ReactNode; tab: CalendarTab; children: ReactNode }) {
  return (
    <>
      {top}
      <div role="tabpanel" id={PANEL_ID} aria-labelledby={tabId(tab)}>
        {children}
      </div>
    </>
  );
}

/**
 * The overlap view: the days of the month on which two or more people are off in the same part of the day, with who
 * they are and whether each leave is approved or pending. It lists only the requests the server sent to this reader;
 * `incomplete` (a cut page, or the pending list did not load) says so instead of letting the list read as everything.
 */
export function TeamCalendarOverlap({
  requests,
  days,
  monthLabel,
  incomplete,
  nameOf,
  typeName,
}: {
  requests: readonly LeaveRequest[];
  days: readonly string[];
  monthLabel: string;
  incomplete: boolean;
  nameOf: (employeeId: string) => string;
  typeName: (code: string) => string;
}) {
  const { t } = useLeaveTranslation();
  const dates = useDateFormatters();
  const spans = overlapSpans(requests, days);
  const byName = (a: LeaveRequest, b: LeaveRequest) => nameOf(a.employee_id).localeCompare(nameOf(b.employee_id)) || a.start_date.localeCompare(b.start_date);

  return (
    <section aria-labelledby="leave-overlap-title">
      <h2 id="leave-overlap-title" className="mb-1 text-base font-semibold">
        {t('calendar.overlap.title', { month: monthLabel })}
      </h2>
      <p className="mb-1 text-sm text-muted-foreground">{t('calendar.overlap.intro')}</p>
      <p className="mb-4 text-sm text-muted-foreground">{t('calendar.overlap.halfRule')}</p>
      {incomplete ? (
        <InlineMessage tone="warning" role="status" className="mb-4">
          {t('calendar.overlap.incomplete')}
        </InlineMessage>
      ) : null}
      {spans.length === 0 ? (
        <EmptyState icon={UsersIcon} title={t('calendar.overlap.emptyTitle')} description={t('calendar.overlap.empty')} />
      ) : (
        <ul className="flex flex-col gap-3">
          {spans.map((span) => (
            <li key={span.from} className="rounded-card border border-border bg-card p-4">
              <h3 className="flex flex-wrap items-baseline gap-x-3 gap-y-1 text-sm font-semibold">
                <span>{span.from === span.to ? dates.civil(span.from) : t('calendar.overlap.range', { from: dates.civil(span.from), to: dates.civil(span.to) })}</span>
                <span className="text-xs font-normal text-muted-foreground">{t('calendar.overlap.people', { count: span.people })}</span>
              </h3>
              <ul className="mt-3 flex flex-col gap-2">
                {[...span.requests].sort(byName).map((request) => (
                  <li key={request.id} className="flex flex-wrap items-start justify-between gap-x-4 gap-y-1 border-t border-border pt-2 text-sm">
                    <div className="min-w-0">
                      <span className="block font-medium">{nameOf(request.employee_id)}</span>
                      <span className="block text-muted-foreground">
                        {typeName(request.leave_type_code)}
                        <HalfDayLine request={request} />
                      </span>
                      <span className="block text-xs text-muted-foreground">
                        {request.start_date === request.end_date
                          ? dates.civil(request.start_date)
                          : t('calendar.overlap.range', { from: dates.civil(request.start_date), to: dates.civil(request.end_date) })}
                      </span>
                    </div>
                    <LeaveStatusBadge status={request.status} />
                  </li>
                ))}
              </ul>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
