import {
  BarChart3Icon,
  CalendarClockIcon,
  CalendarOffIcon,
  FileWarningIcon,
  InboxIcon,
  TriangleAlertIcon,
  UserPlusIcon,
} from 'lucide-react';
import { useState } from 'react';
import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { cn } from '@/lib/utils';
import { APPROVALS_PATHS } from '@/modules/approvals/paths';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { Badge, ExpiryBadge, useBilingual } from '@/modules/people/peopleUi';
import { usePeopleTranslation } from '@/modules/people/usePeopleTranslation';
import { CONTRACT_ENDING_WINDOW_DAYS, NEW_HIRE_WINDOW_DAYS, todayApi } from './todayApi';
import { EXPIRY_WINDOWS, type ExpiryWindow, type TodayAbsence } from './todayContract';
import { BarList, CardList, CardRow, CountChip, EmployeeName, TodayCard, linkClasses } from './todayUi';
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
  const { state, reload } = useApiLoad(() => todayApi.expiringDocuments(client, windowDays), [client, windowDays, refreshKey]);
  return (
    <TodayCard
      id="documents"
      title={t('documents.title')}
      icon={FileWarningIcon}
      state={state}
      onRetry={reload}
      className={className}
      asOf={(d) => d.as_of}
      summary={(d) => (
        <>
          {d.counts.expired > 0 ? <CountChip tone="danger">{t('documents.expired', { n: d.counts.expired })}</CountChip> : null}
          <CountChip tone="warning">{t('card.count', { n: d.counts[`within_${windowDays}`] })}</CountChip>
        </>
      )}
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
      {(d) => (
        <CardList label={t('documents.caption', { n: windowDays })}>
          {d.items.map((row) => (
            <CardRow key={row.document_id} aside={<ExpiryBadge daysLeft={row.days_left} />}>
              <EmployeeName employee={row} />
              <span className="text-xs text-muted-foreground">
                {tp(`docType.${row.document_type}`)} · {dates.civil(row.expiry_date)}
              </span>
            </CardRow>
          ))}
        </CardList>
      )}
    </TodayCard>
  );
}

function DaysLeft({ days }: { days: number }) {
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

export function ContractEndingsCard({ refreshKey, className }: CardProps) {
  const { t } = useTodayTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const { state, reload } = useApiLoad(() => todayApi.contractEndings(client), [client, refreshKey]);
  return (
    <TodayCard
      id="contracts"
      title={t('contracts.title')}
      icon={CalendarClockIcon}
      state={state}
      onRetry={reload}
      className={className}
      asOf={(d) => d.as_of}
      summary={(d) => <CountChip tone={d.items.length ? 'warning' : 'muted'}>{t('card.count', { n: d.items.length })}</CountChip>}
      isEmpty={(d) => d.items.length === 0}
      emptyText={t('contracts.empty', { n: CONTRACT_ENDING_WINDOW_DAYS })}
      viewAll={{ href: PEOPLE_PATHS.employees }}
    >
      {(d) => (
        <CardList label={t('contracts.title')}>
          {d.items.map((row) => (
            <CardRow key={`${row.contract_id}-${row.kind}`} aside={<DaysLeft days={row.days_left} />}>
              <EmployeeName employee={row} />
              <span className="text-xs text-muted-foreground">
                {t('contracts.endsOn', { kind: t(`contracts.kind.${row.kind}`), date: dates.civil(row.end_date) })}
              </span>
            </CardRow>
          ))}
        </CardList>
      )}
    </TodayCard>
  );
}

export function ApprovalsCard({ refreshKey, className }: CardProps) {
  const { t } = useTodayTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const { pick } = useBilingual();
  const { state, reload } = useApiLoad(() => todayApi.approvals(client), [client, refreshKey]);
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
          <CountChip>{t('approvals.pending', { n: d.pending_count })}</CountChip>
          {d.overdue_count > 0 ? <CountChip tone="danger">{t('approvals.overdue', { n: d.overdue_count })}</CountChip> : null}
        </>
      )}
      isEmpty={(d) => d.items.length === 0}
      emptyText={t('approvals.empty')}
      viewAll={{ href: APPROVALS_PATHS.inbox, label: t('approvals.open') }}
    >
      {(d) => (
        <CardList label={t('approvals.title')}>
          {d.items.map((row) => (
            <CardRow
              key={row.request_id}
              aside={
                row.overdue ? (
                  <Badge tone="danger" icon={TriangleAlertIcon}>
                    {t('approvals.overdueBadge')}
                  </Badge>
                ) : null
              }
            >
              <Link href={APPROVALS_PATHS.request(row.request_id)} className={cn(linkClasses, 'font-medium')}>
                {pick(row.request_type_name_ar, row.request_type_name_en)}
              </Link>
              <span className="text-xs text-muted-foreground">
                {t('approvals.from', { name: pick(row.requester_name_ar, row.requester_name_en) })} ·{' '}
                {t('approvals.waiting', { time: dates.instant(row.waiting_since) })}
              </span>
            </CardRow>
          ))}
        </CardList>
      )}
    </TodayCard>
  );
}

function AbsenceRows({ rows, heading, none }: { rows: TodayAbsence[]; heading: string; none: string }) {
  const { t } = useTodayTranslation();
  const dates = useDateFormatters();
  const { pick } = useBilingual();
  return (
    <div className="flex flex-col gap-2">
      <h3 className="text-sm font-semibold text-muted-foreground">{heading}</h3>
      {rows.length === 0 ? (
        <p className="text-sm text-muted-foreground">{none}</p>
      ) : (
        <CardList label={heading}>
          {rows.map((row) => (
            <CardRow key={row.leave_request_id}>
              <EmployeeName employee={row} />
              <span className="text-xs text-muted-foreground">
                {t('leave.range', {
                  type: pick(row.leave_type_name_ar, row.leave_type_name_en),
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
  const { state, reload } = useApiLoad(() => todayApi.onLeave(client), [client, refreshKey]);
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
          <CountChip>{t('leave.laterThisWeek', { n: d.later_this_week.length })}</CountChip>
        </>
      )}
      isEmpty={(d) => d.today.length === 0 && d.later_this_week.length === 0}
      emptyText={t('leave.empty')}
    >
      {(d) => (
        <>
          <AbsenceRows rows={d.today} heading={t('leave.todayHeading')} none={t('leave.noneToday')} />
          <AbsenceRows rows={d.later_this_week} heading={t('leave.weekHeading')} none={t('leave.noneWeek')} />
        </>
      )}
    </TodayCard>
  );
}

export function NewHiresCard({ refreshKey, className }: CardProps) {
  const { t } = useTodayTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const { pick } = useBilingual();
  const { state, reload } = useApiLoad(() => todayApi.newHires(client), [client, refreshKey]);
  return (
    <TodayCard
      id="hires"
      title={t('hires.title')}
      icon={UserPlusIcon}
      state={state}
      onRetry={reload}
      className={className}
      asOf={(d) => d.as_of}
      summary={(d) => <CountChip>{t('card.count', { n: d.items.length })}</CountChip>}
      controls={<p className="text-xs text-muted-foreground">{t('hires.subtitle', { n: NEW_HIRE_WINDOW_DAYS })}</p>}
      isEmpty={(d) => d.items.length === 0}
      emptyText={t('hires.empty', { n: NEW_HIRE_WINDOW_DAYS })}
      viewAll={{ href: PEOPLE_PATHS.employees }}
    >
      {(d) => (
        <CardList label={t('hires.title')}>
          {d.items.map((row) => (
            <CardRow key={row.employee_id}>
              <EmployeeName employee={row} />
              <span className="text-xs text-muted-foreground">
                {t('hires.joined', { date: dates.civil(row.hire_date) })}
                {row.org_unit_name_ar && row.org_unit_name_en ? ` · ${pick(row.org_unit_name_ar, row.org_unit_name_en)}` : ''}
              </span>
            </CardRow>
          ))}
        </CardList>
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
      asOf={(d) => d.as_of}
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
        const groups = grouping === 'entity' ? d.by_legal_entity : d.by_org_unit;
        const data = [...groups]
          .sort((a, b) => b.count - a.count)
          .map((g) => ({ id: g.id, label: pick(g.name_ar, g.name_en), value: g.count }));
        return (
          <BarList
            label={t('headcount.chartLabel', { group: groupLabel })}
            data={data}
            rowText={(row) => t('headcount.row', { name: row.label, n: row.value })}
          />
        );
      }}
    </TodayCard>
  );
}
