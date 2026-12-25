import {
  BadgeCheckIcon,
  CalendarCheckIcon,
  FileBadgeIcon,
  FileTextIcon,
  GavelIcon,
  PackageCheckIcon,
  RefreshCwIcon,
  TreePalmIcon,
  UserXIcon,
  WalletIcon,
} from 'lucide-react';
import { useState } from 'react';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState, SaveFailureMessage, StaleNotice } from '@/components/states';
import { Button } from '@/components/ui/button';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useTodayCivilDate } from '@/lib/date';
import { Ltr, Notice, usePick } from '@/modules/approvals/approvalsUi';
import { ReceiptDialog } from '@/modules/custody/ReceiptDialog';
import { custodyApi } from '@/modules/custody/custodyApi';
import { stageOf } from '@/modules/custody/custodyModel';
import type { Assignment } from '@/modules/custody/custodyTypes';
import { dayWords, formatDaysX100 } from '@/modules/leave/leaveModel';
import { useLeaveTypes } from '@/modules/leave/leaveUi';
import { DownloadButton, LetterStatusBadge, useLetterDownload } from '@/modules/letters/lettersUi';
import { useLettersTranslation } from '@/modules/letters/useLettersTranslation';
import { Sar } from '@/modules/payroll/payrollUi';
import { Clock, useMonthLabel } from '@/modules/time/timeUi';
import { meApi } from './meApi';
import { CardEmpty, CountChip, MeCard, PayslipDownloadButton, usePayslipDownload } from './meUi';
import type { AttendanceToday, BalanceList, Letter, MyPayslipItem, MySummary } from './meTypes';
import { MyLoanQuestions } from './MyLoanQuestions';
import { MyScheduleCard } from './MySchedulePage';
import { PunchCard } from './punch/PunchCard';
import { SalaryAnswer } from './SalaryAnswer';
import { ME_PATHS } from './paths';
import { useMeTranslation } from './useMeTranslation';

/** Links to the full "my …" screens that already exist. */
const SELF_LINKS = {
  leave: '/leave/mine',
  attendance: '/time/attendance',
  requests: '/requests',
  letters: '/letters/mine',
  custody: '/custody/mine',
} as const;

/** The summary is for a civil day (Asia/Riyadh); left open past midnight → stale (never silently). */
export function isStaleDay(asOf: string, today: string): boolean {
  return /^\d{4}-\d{2}-\d{2}$/.test(asOf) && asOf !== today;
}

/**
 * `/me` (and `/` for a self-service-only user) — the employee's home, phone first: leave balance,
 * today's punches, pending requests, latest payslip, letters, custody to confirm, open violations.
 * One `GET /v1/me/summary`; a section the server returns as `null` (no read on that module) is not shown.
 */
export function MyHomePage() {
  const { t } = useMeTranslation();
  const client = useApiClient();
  const pick = usePick();
  const today = useTodayCivilDate();
  const summary = useApiLoad(() => meApi.summary(client), [client]);

  if (summary.state.status === 'loading') return <LoadingState lines={8} />;
  if (summary.state.status === 'failed') return <ApiFailureState failure={summary.state.failure} onRetry={summary.reload} />;
  const data = summary.state.data;

  if (!data.employee_id) {
    return (
      <>
        <PageHeader title={t('home.title')} />
        <EmptyState icon={UserXIcon} title={t('home.notLinkedTitle')} description={t('home.notLinked')} />
      </>
    );
  }

  const name = pick(data.full_name_ar ?? '', data.full_name_en ?? '');
  return (
    <>
      <PageHeader
        title={name ? t('home.greeting', { name }) : t('home.title')}
        subtitle={t('home.subtitle')}
        actions={
          <Button variant="outline" onClick={summary.reload}>
            <RefreshCwIcon aria-hidden="true" />
            {t('home.refresh')}
          </Button>
        }
      />
      {isStaleDay(data.as_of, today) ? (
        <div className="mb-4">
          <StaleNotice asOf={`${data.as_of}T00:00:00+03:00`} onRefresh={summary.reload} />
        </div>
      ) : null}
      <MyLoanQuestions employeeId={data.employee_id} />
      <div className="grid grid-cols-1 gap-4 md:grid-cols-2 xl:grid-cols-3">
        {/* T-0242 W2: first, the only time-bound action here; it hides itself when self-punch is off for him. */}
        <PunchCard />
        {data.attendance_today ? <MyScheduleCard /> : null}
        {data.attendance_today ? <AttendanceCard today={data.attendance_today} /> : null}
        {data.leave_balances ? <LeaveCard balances={data.leave_balances} /> : null}
        {data.pending_requests !== null ? <RequestsCard count={data.pending_requests} /> : null}
        {data.custody_open !== null ? <CustodyCard summary={data} /> : null}
        <PayslipCard latest={data.latest_payslip} />
        {data.recent_letters ? <LettersCard letters={data.recent_letters} /> : null}
        {data.open_violations !== null ? <ViolationsCard count={data.open_violations} /> : null}
      </div>
    </>
  );
}

function AttendanceCard({ today }: { today: AttendanceToday }) {
  const { t } = useMeTranslation();
  return (
    <MeCard
      id="attendance"
      title={t('attendance.title')}
      icon={CalendarCheckIcon}
      aside={today.punch_count > 0 ? <CountChip>{t('attendance.punches', { n: today.punch_count })}</CountChip> : null}
      footer={{ href: SELF_LINKS.attendance, label: t('attendance.open') }}
    >
      {today.punch_count === 0 ? (
        <CardEmpty>{t('attendance.none')}</CardEmpty>
      ) : (
        <dl className="grid grid-cols-2 gap-3">
          <div className="rounded-input bg-muted p-3">
            <dt className="text-xs text-muted-foreground">{t('attendance.in')}</dt>
            <dd className="text-xl font-semibold tabular-nums">
              <Clock instant={today.first_in} />
            </dd>
          </div>
          <div className="rounded-input bg-muted p-3">
            <dt className="text-xs text-muted-foreground">{t('attendance.out')}</dt>
            <dd className="text-xl font-semibold tabular-nums">
              <Clock instant={today.last_out} />
            </dd>
          </div>
        </dl>
      )}
      <p className="text-xs text-muted-foreground">{t('attendance.note')}</p>
    </MeCard>
  );
}

function LeaveCard({ balances }: { balances: BalanceList }) {
  const { t } = useMeTranslation();
  const types = useLeaveTypes();
  return (
    <MeCard id="leave" title={t('leave.title')} icon={TreePalmIcon} footer={{ href: SELF_LINKS.leave, label: t('leave.request') }}>
      {balances.items.length === 0 ? (
        <CardEmpty>{t('leave.empty')}</CardEmpty>
      ) : (
        <ul aria-label={t('leave.caption')} className="flex flex-col divide-y divide-border">
          {balances.items.map((balance) => (
            <li key={balance.leave_type_code} className="flex items-baseline justify-between gap-3 py-2 first:pt-0 last:pb-0">
              <span className="min-w-0 truncate text-sm">{types.name(balance.leave_type_code)}</span>
              <span className="whitespace-nowrap text-lg font-semibold tabular-nums">
                {t('leave.days', { ...dayWords(formatDaysX100(balance.available_x100)) })}
              </span>
            </li>
          ))}
        </ul>
      )}
    </MeCard>
  );
}

function RequestsCard({ count }: { count: number }) {
  const { t } = useMeTranslation();
  return (
    <MeCard id="requests" title={t('requests.title')} icon={FileTextIcon} footer={{ href: SELF_LINKS.requests, label: t('requests.open') }}>
      {count === 0 ? (
        <CardEmpty>{t('requests.none')}</CardEmpty>
      ) : (
        <p className="text-lg font-semibold">{t('requests.count', { n: count })}</p>
      )}
    </MeCard>
  );
}

function PayslipCard({ latest }: { latest: MyPayslipItem | null }) {
  const { t } = useMeTranslation();
  const monthLabel = useMonthLabel();
  const downloads = usePayslipDownload();
  return (
    <MeCard id="payslips" title={t('payslips.title')} icon={WalletIcon} footer={{ href: ME_PATHS.payslips, label: t('card.viewAll') }}>
      {latest === null ? (
        <CardEmpty>{t('payslips.empty')}</CardEmpty>
      ) : (
        <>
          <p className="text-sm text-muted-foreground">{t('payslips.latest', { month: monthLabel(latest.month) })}</p>
          <div className="flex flex-wrap items-baseline justify-between gap-2">
            <span className="text-sm">{t('payslips.net')}</span>
            <span className="text-2xl font-bold">
              <Sar halalas={latest.net_amount} unit />
            </span>
          </div>
          <SalaryAnswer key={latest.run_id} slip={latest} />
          <div>
            <PayslipDownloadButton
              monthLabel={monthLabel(latest.month)}
              busy={downloads.busy === latest.run_id}
              onClick={() => void downloads.download(latest)}
            />
          </div>
          {downloads.failed ? <SaveFailureMessage failure={downloads.failed.failure} /> : null}
        </>
      )}
    </MeCard>
  );
}

function LettersCard({ letters }: { letters: readonly Letter[] }) {
  const { t } = useMeTranslation();
  const { t: tl } = useLettersTranslation();
  const downloads = useLetterDownload();
  return (
    <MeCard id="letters" title={t('letters.title')} icon={FileBadgeIcon} footer={{ href: SELF_LINKS.letters, label: t('letters.open') }}>
      {letters.length === 0 ? (
        <CardEmpty>{t('letters.empty')}</CardEmpty>
      ) : (
        <ul aria-label={t('letters.caption')} className="flex flex-col divide-y divide-border">
          {letters.map((letter) => (
            <li key={letter.id} className="flex flex-wrap items-center justify-between gap-2 py-2 first:pt-0 last:pb-0">
              <span className="flex min-w-0 flex-col">
                <span className="text-sm font-medium">{tl(`type.${letter.letter_type}`)}</span>
                <span className="text-xs text-muted-foreground">
                  <Ltr>{letter.reference}</Ltr>
                </span>
              </span>
              <span className="flex flex-wrap items-center gap-2">
                <LetterStatusBadge status={letter.status} />
                <DownloadButton letter={letter} busy={downloads.busy === letter.id} onClick={() => void downloads.download(letter)} />
              </span>
              {downloads.failed?.id === letter.id ? (
                <div className="w-full">
                  <SaveFailureMessage failure={downloads.failed.failure} />
                </div>
              ) : null}
            </li>
          ))}
        </ul>
      )}
    </MeCard>
  );
}

/** Items handed to me; the ones I have not confirmed yet get "I received it" right here. */
function CustodyCard({ summary }: { summary: MySummary }) {
  const { t } = useMeTranslation();
  const open = summary.custody_open ?? 0;
  const waiting = summary.custody_unacknowledged ?? 0;
  return (
    <MeCard
      id="custody"
      title={t('custody.title')}
      icon={PackageCheckIcon}
      aside={
        <>
          {open > 0 ? <CountChip>{t('custody.count', { n: open })}</CountChip> : null}
          {waiting > 0 ? <CountChip tone="warning">{t('custody.pending', { n: waiting })}</CountChip> : null}
        </>
      }
      footer={{ href: SELF_LINKS.custody, label: t('custody.open') }}
    >
      {open === 0 ? (
        <CardEmpty>{t('custody.empty')}</CardEmpty>
      ) : waiting > 0 && summary.employee_id ? (
        <UnacknowledgedCustody employeeId={summary.employee_id} />
      ) : null}
    </MeCard>
  );
}

function UnacknowledgedCustody({ employeeId }: { employeeId: string }) {
  const { t } = useMeTranslation();
  const client = useApiClient();
  const list = useApiLoad(() => custodyApi.listAssignments(client, { employee_id: employeeId, status: 'OPEN' }), [client, employeeId]);
  const [done, setDone] = useState<Record<string, Assignment>>({});
  /** He reads what he confirms (and the undertaking) first, as on "My custody". */
  const [reading, setReading] = useState<Assignment | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  if (list.state.status === 'loading') return <LoadingState lines={2} />;
  if (list.state.status === 'failed') return <ApiFailureState failure={list.state.failure} onRetry={list.reload} headingLevel={3} />;
  const items = list.state.data.items.filter((item) => !item.acknowledged || done[item.id]);
  return (
    <>
      <Notice text={notice} />
      <ul aria-label={t('custody.caption')} className="flex flex-col divide-y divide-border">
        {items.map((read) => {
          const item = done[read.id] ?? read;
          return (
            <li key={item.id} className="flex flex-wrap items-center justify-between gap-2 py-2 first:pt-0 last:pb-0">
              <span className="flex min-w-0 flex-col">
                <span className="text-sm font-medium">{item.asset_name}</span>
                <span className="text-xs text-muted-foreground">
                  <Ltr>{item.asset_code}</Ltr>
                </span>
              </span>
              {item.acknowledged ? (
                <span className="inline-flex items-center gap-1 text-xs text-success-fg">
                  <BadgeCheckIcon aria-hidden="true" className="size-4" />
                  {t('custody.acknowledged')}
                </span>
              ) : stageOf(item) === 'DISPUTED' ? (
                <span className="text-xs text-muted-foreground">{t('custody.disputed')}</span>
              ) : (
                <Button type="button" size="sm" className="max-sm:h-11" onClick={() => setReading(item)}>
                  <BadgeCheckIcon aria-hidden="true" />
                  {t('custody.review')} <span className="sr-only">{item.asset_name}</span>
                </Button>
              )}
            </li>
          );
        })}
      </ul>
      {reading ? (
        <ReceiptDialog
          assignment={reading}
          onClose={(stale) => {
            setReading(null);
            if (stale) list.reload();
          }}
          onSaved={(saved) => {
            setReading(null);
            setDone((prev) => ({ ...prev, [saved.id]: saved }));
            setNotice(t(saved.acknowledged ? 'custody.done' : 'custody.objected', { name: saved.asset_name }));
          }}
        />
      ) : null}
    </>
  );
}

function ViolationsCard({ count }: { count: number }) {
  const { t } = useMeTranslation();
  return (
    <MeCard
      id="violations"
      title={t('violations.title')}
      icon={GavelIcon}
      footer={{ href: ME_PATHS.violations, label: t('violations.open') }}
    >
      {count === 0 ? <CardEmpty>{t('violations.none')}</CardEmpty> : <p className="text-lg font-semibold">{t('violations.count', { n: count })}</p>}
    </MeCard>
  );
}
