import { PlusIcon, TimerIcon, UserRoundXIcon } from 'lucide-react';
import { useState } from 'react';
import { Link, navigate, useLocationSearch } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { CancelDialog } from '@/modules/approvals/RequestDialogs';
import { LoadMore, Notice, useMyMembershipId } from '@/modules/approvals/approvalsUi';
import { APPROVALS_PATHS } from '@/modules/approvals/paths';
import { usePaged } from '@/modules/approvals/usePaged';
import { EmployeePicker } from './EmployeePicker';
import { OvertimeRequestDialog } from './OvertimeRequestDialog';
import { WithdrawOvertimeDialog, useMayWithdrawOvertime } from './OvertimeRequestParts';
import { ShortAbsenceStatusBadge, WithdrawalNote } from './ShortAbsenceParts';
import { offerOf } from './overtimeRequestModel';
import { TIME_PATHS, readShortAbsencesQuery } from './paths';
import { timeApi } from './timeApi';
import { isoWeekday } from './timeModel';
import type { OvertimeRequest } from './timeTypes';
import { useDuration, useMyEmployee, usePersonName } from './timeUi';
import { useTimeTranslation } from './useTimeTranslation';

/**
 * `/time/overtime-requests` — overtime asked for (T-0207 slice 2): "ask", and every request with its state and
 * what the sheet will offer. HR and managers open somebody else's with `?employee=`; `?ask=1&date=` opens the form.
 */
export function OvertimeRequestsPage() {
  const { t } = useTimeTranslation();
  const query = readShortAbsencesQuery(useLocationSearch());
  const me = useMyEmployee();
  const myId = me.state.status === 'ready' ? me.state.data.employee_id : null;
  const employeeId = query.employee ?? myId;

  return (
    <>
      <PageHeader title={t('overtime.title')} subtitle={t('overtime.subtitle')} />
      <EmployeePicker
        value={query.employee ?? ''}
        myId={myId}
        myself={t('overtime.myself')}
        onChange={(id) => navigate(TIME_PATHS.overtimeRequests({ employee: id || undefined }), { replace: true })}
      />
      {/* Whose page it is decides what may be done: never shown before that is known. */}
      {me.state.status === 'loading' ? (
        <LoadingState lines={6} />
      ) : me.state.status === 'failed' && !query.employee ? (
        <ApiFailureState failure={me.state.failure} onRetry={me.reload} />
      ) : employeeId ? (
        <Requests key={employeeId} employeeId={employeeId} isMe={employeeId === myId} date={query.date} ask={query.ask} />
      ) : (
        <EmptyState icon={UserRoundXIcon} title={t('calendar.notLinkedTitle')} description={t('overtime.notLinked')} />
      )}
    </>
  );
}

function Requests({ employeeId, isMe, date, ask }: { employeeId: string; isMe: boolean; date: string | null; ask: boolean }) {
  const { t } = useTimeTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const person = usePersonName(employeeId, isMe);
  const maySubmit = can(isMe ? PERMISSION.timeCorrectionSubmit : PERMISSION.timeCorrectionSubmitOnBehalf);
  const list = usePaged((cursor) => timeApi.listOvertimeRequests(client, { employee_id: employeeId, cursor }), [client, employeeId]);
  const [notice, setNotice] = useState<string | null>(null);
  const [withdrawing, setWithdrawing] = useState<OvertimeRequest | null>(null);
  const [cancelling, setCancelling] = useState<OvertimeRequest | null>(null);

  const replace = (row: OvertimeRequest) => list.update((items) => items.map((item) => (item.id === row.id ? row : item)));
  const employee = isMe ? undefined : employeeId;
  const open = (asking: boolean) => navigate(TIME_PATHS.overtimeRequests({ employee, ask: asking }), { replace: true });

  return (
    <>
      <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
        <h2 className="text-base font-semibold">
          {isMe ? t('overtime.mine') : person.name ? t('overtime.of', { name: person.name }) : t('overtime.requests')}
        </h2>
        {maySubmit && (isMe || person.name) ? (
          <Button type="button" className="max-sm:w-full" onClick={() => open(true)}>
            <PlusIcon aria-hidden="true" />
            {t('overtime.ask')}
          </Button>
        ) : null}
      </div>
      <Notice text={notice} />
      {ask && !maySubmit ? (
        <InlineMessage tone="warning" role="alert" className="mb-4">
          {t(isMe ? 'overtime.notAllowed' : 'overtime.notAllowedFor')}
        </InlineMessage>
      ) : null}
      {person.failed ? (
        <InlineMessage tone="warning" className="mb-4">
          {t('short.noName')}
        </InlineMessage>
      ) : null}
      <p className="mb-4 text-sm text-muted-foreground">{t('overtime.howPaid')}</p>
      {list.state.status === 'loading' ? (
        <LoadingState lines={4} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : list.items.length === 0 ? (
        <EmptyState icon={TimerIcon} title={t('overtime.emptyTitle')} description={t(maySubmit ? 'overtime.empty' : 'overtime.emptyRead')} />
      ) : (
        <>
          <RequestList items={list.items} label={t('overtime.requests')} onWithdraw={setWithdrawing} onCancel={setCancelling} />
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
        </>
      )}
      {ask && maySubmit && (isMe || person.name) ? (
        <OvertimeRequestDialog
          date={date}
          employeeId={employee}
          employeeName={isMe ? undefined : person.name}
          onClose={() => open(false)}
          onSubmitted={(request) => {
            open(false);
            list.update((items) => [request, ...items]);
            setNotice(t('overtime.sent'));
          }}
        />
      ) : null}
      {withdrawing ? (
        <WithdrawOvertimeDialog
          request={withdrawing}
          own={isMe}
          onClose={(stale) => {
            setWithdrawing(null);
            if (stale) list.reload();
          }}
          onWithdrawn={(request) => {
            setWithdrawing(null);
            replace(request);
            setNotice(t('overtime.withdraw.done'));
          }}
        />
      ) : null}
      {cancelling?.approval_request_id ? (
        <CancelDialog
          request={{ id: cancelling.approval_request_id }}
          onClose={() => setCancelling(null)}
          onStale={() => {
            setCancelling(null);
            list.reload();
          }}
          onCancelled={() => {
            // The record follows its request a moment later (worker), so the row is changed here.
            replace({ ...cancelling, status: 'CANCELLED' });
            setCancelling(null);
            setNotice(t('overtime.cancelled'));
          }}
        />
      ) : null}
    </>
  );
}

/** A list, not a table: it reads the same on a phone and on a wide screen. */
function RequestList({
  items,
  label,
  onWithdraw,
  onCancel,
}: {
  items: readonly OvertimeRequest[];
  label: string;
  onWithdraw: (request: OvertimeRequest) => void;
  onCancel: (request: OvertimeRequest) => void;
}) {
  const { t } = useTimeTranslation();
  const dates = useDateFormatters();
  const duration = useDuration();
  const mayWithdraw = useMayWithdrawOvertime();
  const membership = useMyMembershipId();
  return (
    <ul aria-label={label} className="flex flex-col divide-y divide-border rounded-card border border-border bg-card">
      {items.map((request) => {
        const date = `${t(`weekday.${isoWeekday(request.work_date)}`)} ${dates.civil(request.work_date)}`;
        const approval = request.approval_request_id;
        const offer = request.status === 'APPROVED' ? offerOf(request.minutes, request.worked_minutes) : null;
        return (
          <li key={request.id} className="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-start sm:justify-between">
            <div className="flex min-w-0 flex-col gap-1 text-sm">
              <p className="flex flex-wrap items-center gap-x-3 gap-y-1">
                <span className="font-semibold">{date}</span>
                <ShortAbsenceStatusBadge status={request.status} />
              </p>
              <p>
                {t('overtime.row.asked', { value: duration(request.minutes) })}
                {request.worked_minutes === null ? null : ` · ${t('overtime.row.worked', { value: duration(request.worked_minutes) })}`}
              </p>
              {offer !== null && offer < request.minutes ? (
                <p className="text-xs text-muted-foreground">{t('overtime.row.offer', { value: duration(offer) })}</p>
              ) : null}
              <p className="break-words text-muted-foreground">{request.reason}</p>
              {request.withdrawal ? (
                <div className="text-xs text-muted-foreground">
                  <WithdrawalNote absence={request} words="overtime" />
                </div>
              ) : null}
            </div>
            <div className="flex shrink-0 flex-wrap items-center gap-2">
              {approval ? (
                <Link
                  href={APPROVALS_PATHS.request(approval)}
                  className="inline-flex min-h-11 items-center text-sm text-primary underline-offset-4 hover:underline sm:min-h-0"
                  aria-label={t('short.followOf', { date })}
                >
                  {t('short.follow')}
                </Link>
              ) : null}
              {request.status === 'PENDING' && approval && membership !== null && request.requested_by_membership_id === membership ? (
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  className="max-sm:h-11"
                  aria-label={t('short.cancelOf', { date })}
                  onClick={() => onCancel(request)}
                >
                  {t('short.cancel')}
                </Button>
              ) : null}
              {mayWithdraw(request) ? (
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  className="max-sm:h-11"
                  aria-label={t('overtime.withdraw.actionOf', { date })}
                  onClick={() => onWithdraw(request)}
                >
                  {t('overtime.withdraw.action')}
                </Button>
              ) : null}
            </div>
          </li>
        );
      })}
    </ul>
  );
}
