import { BarChart3Icon, CakeIcon, CalendarClockIcon, CalendarOffIcon, FileWarningIcon, InboxIcon, UserPlusIcon } from 'lucide-react';
import { useState } from 'react';
import { Button } from '@/components/ui/button';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { APPROVALS_PATHS } from '@/modules/approvals/paths';
import { useLeaveTypes } from '@/modules/leave/leaveUi';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { ExpiryBadge, useBilingual } from '@/modules/people/peopleUi';
import { usePeopleTranslation } from '@/modules/people/usePeopleTranslation';
import {
  CONTRACT_WINDOW_DAYS,
  documentEmployee,
  EXPIRY_WINDOWS,
  type ExpiryWindow,
  type TodayAbsence,
  todayApi,
} from './todayApi';
import { BarList, CardList, CardRow, CountChip, DaysLeft, EmployeeName, firstRows, MoreRows, TodayCard } from './todayUi';
import { useTodayTranslation } from './useTodayTranslation';

/** Every card reloads when `refreshKey` changes (the board's "Refresh all"). */
interface CardProps {
  refreshKey: number;
  className?: string;
}

/** A small single-choice switch (pressed buttons); used for the expiry window and the headcount grouping. */
function Segmented<V extends string | number>({
  label,
  value,
  options,
  onChange,
}: {
  label: string;
  value: V;
  options: ReadonlyArray<{ value: V; label: string }>;
  onChange: (value: V) => void;
}) {
  return (
    <div role="group" aria-label={label} className="flex flex-wrap gap-1.5">
      {options.map((option) => (
        <Button
          key={option.value}
          type="button"
          size="sm"
          variant={option.value === value ? 'default' : 'outline'}
          aria-pressed={option.value === value}
          onClick={() => onChange(option.value)}
        >
          {option.label}
        </Button>
      ))}
    </div>
  );
}

export function ExpiringDocumentsCard({ refreshKey, className }: CardProps) {
  const { t } = useTodayTranslation();
  const { t: tp } = usePeopleTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const [windowDays, setWindowDays] = useState<ExpiryWindow>(30);
  const { state, reload } = useApiLoad(() => todayApi.documents(client, windowDays), [client, windowDays, refreshKey]);
  return (
    <TodayCard
      id="documents"
      title={t('documents.title')}
      icon={FileWarningIcon}
      state={state}
      onRetry={reload}
      className={className}
      summary={(d) => {
        const expired = d.items.filter((row) => row.days_left < 0).length;
        return (
          <>
            {expired > 0 ? <CountChip tone="danger">{t('documents.expired', { n: expired })}</CountChip> : null}
            <CountChip tone="warning">{t('card.count', { n: d.items.length - expired })}</CountChip>
          </>
        );
      }}
      controls={
        <Segmented
          label={t('documents.window')}
          value={windowDays}
          onChange={setWindowDays}
          options={EXPIRY_WINDOWS.map((n) => ({ value: n, label: t('documents.windowOption', { n }) }))}
        />
      }
      isEmpty={(d) => d.items.length === 0}
      emptyText={t('documents.empty', { n: windowDays })}
      viewAll={{ href: PEOPLE_PATHS.expiring }}
    >
      {(d) => {
        const { shown, more } = firstRows(d.items);
        return (
          <>
            <CardList label={t('documents.caption', { n: windowDays })}>
              {shown.map((row) => (
                <CardRow key={row.document_id} aside={<ExpiryBadge daysLeft={row.days_left} />}>
                  <EmployeeName employee={documentEmployee(row)} />
                  <span className="text-xs text-muted-foreground">
                    {tp(`docType.${row.document_type}`)} · {dates.civil(row.expiry_date.gregorian)}
                  </span>
                </CardRow>
              ))}
            </CardList>
            <MoreRows n={more} />
          </>
        );
      }}
    </TodayCard>
  );
}

export function ContractEndingsCard({ refreshKey, className }: CardProps) {
  const { t } = useTodayTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const { state, reload } = useApiLoad(() => todayApi.contracts(client), [client, refreshKey]);
  return (
    <TodayCard
      id="contracts"
      title={t('contracts.title')}
      icon={CalendarClockIcon}
      state={state}
      onRetry={reload}
      className={className}
      summary={(d) => <CountChip tone={d.items.length ? 'warning' : 'muted'}>{t('card.count', { n: d.items.length })}</CountChip>}
      controls={<p className="text-xs text-muted-foreground">{t('contracts.subtitle', { n: CONTRACT_WINDOW_DAYS })}</p>}
      isEmpty={(d) => d.items.length === 0}
      emptyText={t('contracts.empty', { n: CONTRACT_WINDOW_DAYS })}
      viewAll={{ href: PEOPLE_PATHS.employees }}
    >
      {(d) => {
        const { shown, more } = firstRows(d.items);
        return (
          <>
            <CardList label={t('contracts.title')}>
              {shown.map((row) => (
                <CardRow key={`${row.contract_id}-${row.kind}`} aside={<DaysLeft days={row.days_left} />}>
                  <EmployeeName employee={row.employee} />
                  <span className="text-xs text-muted-foreground">
                    {t('contracts.endsOn', { kind: t(`contracts.kind.${row.kind}`), date: dates.civil(row.date) })}
                  </span>
                </CardRow>
              ))}
            </CardList>
            <MoreRows n={more} />
          </>
        );
      }}
    </TodayCard>
  );
}

/**
 * Counts only (the API gives `pending_for_me` / `overdue_for_me` in `/v1/today/summary`); the list
 * itself is the approvals inbox, one click away.
 */
export function ApprovalsCard({ refreshKey, className }: CardProps) {
  const { t } = useTodayTranslation();
  const client = useApiClient();
  const { state, reload } = useApiLoad(() => todayApi.summary(client), [client, refreshKey]);
  return (
    <TodayCard
      id="approvals"
      title={t('approvals.title')}
      icon={InboxIcon}
      state={state}
      onRetry={reload}
      className={className}
      asOf={(d) => d.as_of}
      summary={(d) => (
        <>
          <CountChip>{t('approvals.pending', { n: d.approvals.pending_for_me })}</CountChip>
          {d.approvals.overdue_for_me > 0 ? (
            <CountChip tone="danger">{t('approvals.overdue', { n: d.approvals.overdue_for_me })}</CountChip>
          ) : null}
        </>
      )}
      isEmpty={(d) => d.approvals.pending_for_me === 0}
      emptyText={t('approvals.empty')}
      viewAll={{ href: APPROVALS_PATHS.inbox, label: t('approvals.open') }}
    >
      {(d) => (
        <p className="text-sm">
          {d.approvals.overdue_for_me > 0
            ? t('approvals.waitingOverdue', { n: d.approvals.pending_for_me, overdue: d.approvals.overdue_for_me })
            : t('approvals.waitingCount', { n: d.approvals.pending_for_me })}
        </p>
      )}
    </TodayCard>
  );
}

function AbsenceRows({ rows, heading, none }: { rows: TodayAbsence[]; heading: string; none: string }) {
  const { t } = useTodayTranslation();
  const dates = useDateFormatters();
  const leaveTypes = useLeaveTypes();
  return (
    <div className="flex flex-col gap-2">
      <h3 className="text-sm font-semibold text-muted-foreground">{heading}</h3>
      {rows.length === 0 ? (
        <p className="text-sm text-muted-foreground">{none}</p>
      ) : (
        <CardList label={heading}>
          {rows.map((row) => (
            <CardRow key={row.leave_request_id}>
              <EmployeeName employee={row.employee} />
              <span className="text-xs text-muted-foreground">
                {t('leave.range', {
                  type: leaveTypes.name(row.leave_type_code),
                  from: dates.civil(row.start_date),
                  to: dates.civil(row.end_date),
                })}
              </span>
            </CardRow>
          ))}
        </CardList>
      )}
    </div>
  );
}

export function OnLeaveCard({ refreshKey, className }: CardProps) {
  const { t } = useTodayTranslation();
  const client = useApiClient();
  const { state, reload } = useApiLoad(() => todayApi.absences(client), [client, refreshKey]);
  /** `this_week` includes today's leave; the second list is the rest of the week. */
  const restOfWeek = (d: { today: TodayAbsence[]; this_week: TodayAbsence[] }) => {
    const todayIds = new Set(d.today.map((row) => row.leave_request_id));
    return d.this_week.filter((row) => !todayIds.has(row.leave_request_id));
  };
  return (
    <TodayCard
      id="leave"
      title={t('leave.title')}
      icon={CalendarOffIcon}
      state={state}
      onRetry={reload}
      className={className}
      asOf={(d) => d.as_of}
      summary={(d) => (
        <>
          <CountChip>{t('leave.today', { n: d.today.length })}</CountChip>
          <CountChip>{t('leave.laterThisWeek', { n: restOfWeek(d).length })}</CountChip>
        </>
      )}
      isEmpty={(d) => d.this_week.length === 0 && d.today.length === 0}
      emptyText={t('leave.empty')}
    >
      {(d) => (
        <>
          <AbsenceRows rows={d.today} heading={t('leave.todayHeading')} none={t('leave.noneToday')} />
          <AbsenceRows rows={restOfWeek(d)} heading={t('leave.weekHeading')} none={t('leave.noneWeek')} />
        </>
      )}
    </TodayCard>
  );
}

/** New hires of this week and, when the company enabled them, this week's birthdays. */
export function PeopleEventsCard({ refreshKey, className }: CardProps) {
  const { t } = useTodayTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const { state, reload } = useApiLoad(() => todayApi.peopleEvents(client), [client, refreshKey]);
  return (
    <TodayCard
      id="hires"
      title={t('hires.title')}
      icon={UserPlusIcon}
      state={state}
      onRetry={reload}
      className={className}
      summary={(d) => (
        <>
          <CountChip>{t('hires.count', { n: d.new_hires.length })}</CountChip>
          {d.birthdays_enabled ? <CountChip>{t('hires.birthdaysCount', { n: d.birthdays.length })}</CountChip> : null}
        </>
      )}
      isEmpty={(d) => d.new_hires.length === 0 && d.birthdays.length === 0}
      emptyText={t('hires.empty')}
      viewAll={{ href: PEOPLE_PATHS.employees }}
    >
      {(d) => (
        <>
          <div className="flex flex-col gap-2">
            <h3 className="text-sm font-semibold text-muted-foreground">{t('hires.newHiresHeading')}</h3>
            {d.new_hires.length === 0 ? (
              <p className="text-sm text-muted-foreground">{t('hires.noneHires')}</p>
            ) : (
              <CardList label={t('hires.newHiresHeading')}>
                {d.new_hires.map((row) => (
                  <CardRow key={row.employee.id}>
                    <EmployeeName employee={row.employee} />
                    <span className="text-xs text-muted-foreground">{t('hires.joined', { date: dates.civil(row.date) })}</span>
                  </CardRow>
                ))}
              </CardList>
            )}
          </div>
          {d.birthdays_enabled ? (
            <div className="flex flex-col gap-2">
              <h3 className="flex items-center gap-1.5 text-sm font-semibold text-muted-foreground">
                <CakeIcon aria-hidden="true" className="size-4" />
                {t('hires.birthdaysHeading')}
              </h3>
              {d.birthdays.length === 0 ? (
                <p className="text-sm text-muted-foreground">{t('hires.noneBirthdays')}</p>
              ) : (
                <CardList label={t('hires.birthdaysHeading')}>
                  {d.birthdays.map((row) => (
                    <CardRow key={row.employee.id}>
                      <EmployeeName employee={row.employee} />
                      <span className="text-xs text-muted-foreground">{dates.civil(row.date)}</span>
                    </CardRow>
                  ))}
                </CardList>
              )}
            </div>
          ) : null}
        </>
      )}
    </TodayCard>
  );
}

type HeadcountGrouping = 'entity' | 'unit';

export function HeadcountCard({ refreshKey, className }: CardProps) {
  const { t } = useTodayTranslation();
  const client = useApiClient();
  const { pick } = useBilingual();
  const [grouping, setGrouping] = useState<HeadcountGrouping>('entity');
  const { state, reload } = useApiLoad(() => todayApi.headcount(client), [client, refreshKey]);
  const groupLabel = grouping === 'entity' ? t('headcount.byEntity') : t('headcount.byUnit');
  return (
    <TodayCard
      id="headcount"
      title={t('headcount.title')}
      icon={BarChart3Icon}
      state={state}
      onRetry={reload}
      className={className}
      summary={(d) => <CountChip>{t('headcount.total', { n: d.total })}</CountChip>}
      controls={
        <Segmented
          label={t('headcount.groupBy')}
          value={grouping}
          onChange={setGrouping}
          options={[
            { value: 'entity', label: t('headcount.byEntity') },
            { value: 'unit', label: t('headcount.byUnit') },
          ]}
        />
      }
      isEmpty={(d) => d.total === 0}
      emptyText={t('headcount.empty')}
      viewAll={{ href: PEOPLE_PATHS.org }}
    >
      {(d) => {
        const groups =
          grouping === 'entity'
            ? d.by_legal_entity.map((g) => ({ id: g.legal_entity_id, label: pick(g.name_ar, g.name_en), value: g.count }))
            : d.by_org_unit.map((g) => ({
                id: g.org_unit_id ?? 'none',
                label: g.name_ar !== null && g.name_en !== null ? pick(g.name_ar, g.name_en) : t('headcount.noUnit'),
                value: g.count,
              }));
        return (
          <BarList
            label={t('headcount.chartLabel', { group: groupLabel })}
            data={[...groups].sort((a, b) => b.value - a.value)}
            rowText={(row) => t('headcount.row', { name: row.label, n: row.value })}
          />
        );
      }}
    </TodayCard>
  );
}
