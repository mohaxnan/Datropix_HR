import { type ReactNode, useId, useState } from 'react';
import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ClientResult, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { NotSet, Notice } from '@/modules/approvals/approvalsUi';
import type { ApprovalRequest } from '@/modules/approvals/approvalsTypes';
import { RecordedDay } from './CorrectionApprovalDetails';
import { WithdrawOvertimeDialog, useMayWithdrawOvertime } from './OvertimeRequestParts';
import { ShortAbsenceStatusBadge, WithdrawalNote } from './ShortAbsenceParts';
import { offerOf, readOvertimeFacts } from './overtimeRequestModel';
import { TIME_PATHS } from './paths';
import { timeApi } from './timeApi';
import { OVERTIME_REQUEST_TYPE_CODE, type OvertimeRequest } from './timeTypes';
import { useDuration, useMyEmployee } from './timeUi';
import { useTimeTranslation } from './useTimeTranslation';

/** True for an approvals request that an overtime request created. */
export function isOvertimeRequestApproval(request: { request_type_code: string }): boolean {
  return request.request_type_code === OVERTIME_REQUEST_TYPE_CODE;
}

const NO_RECORD: ClientResult<null> = { data: null, response: new Response() };

/**
 * Request detail of an overtime request (T-0207 slice 2): who, which day, how much, and what attendance had
 * counted when it was asked. Those come from the request, so whoever decides sees them; the reason, the punches
 * and the state of the record come from attendance, for who may read it. Approving it pays nothing by itself.
 */
export function OvertimeRequestApprovalDetails({ request, employeeName }: { request: ApprovalRequest; employeeName: string }) {
  const { t } = useTimeTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const duration = useDuration();
  const today = useTodayCivilDate();
  const mayWithdraw = useMayWithdrawOvertime();
  const me = useMyEmployee();
  const headingId = useId();
  const [withdrawing, setWithdrawing] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const id = request.entity_ref;
  // A decision changes the record too, so it is read again with the state of the request.
  const record = useApiLoad<OvertimeRequest | null>(
    () => (id ? timeApi.getOvertimeRequest(client, id) : Promise.resolve(NO_RECORD)),
    [client, id, request.status],
  );
  const overtime = record.state.status === 'ready' ? record.state.data : null;
  const facts = readOvertimeFacts(request.facts);
  const { work_date, minutes, worked_minutes } = facts;
  const offer = minutes === null ? null : offerOf(minutes, worked_minutes);
  const waits = overtime?.status === 'PENDING' && request.status === 'APPROVED';

  const items: Array<{ label: string; value: ReactNode }> = [
    { label: t('col.employee'), value: employeeName },
    { label: t('overtime.form.work_date'), value: work_date ? dates.civil(work_date) : null },
    { label: t('overtime.detail.asked'), value: minutes === null ? null : duration(minutes) },
    {
      label: t('overtime.detail.worked'),
      value: worked_minutes === null ? (work_date ? t('overtime.detail.notOver') : null) : duration(worked_minutes),
    },
    ...(overtime
      ? [
          ...(overtime.work_date < today
            ? [{ label: t('approval.recorded'), value: <RecordedDay employeeId={overtime.employee_id} date={overtime.work_date} /> }]
            : []),
          { label: t('overtime.form.reason'), value: <span className="break-words">{overtime.reason}</span> },
          // Until the decision has reached the record, its old state would contradict the request.
          ...(waits ? [] : [{ label: t('col.status'), value: <ShortAbsenceStatusBadge status={overtime.status} /> }]),
        ]
      : []),
  ];

  return (
    <section aria-labelledby={headingId} className="mb-6 flex flex-col gap-4 rounded-card border border-border bg-card p-4 sm:p-6">
      <h2 id={headingId} className="text-base font-semibold">
        {t('overtime.detail.title')}
      </h2>
      <Notice text={notice} />
      {overtime?.withdrawal ? (
        <InlineMessage tone="warning">
          <WithdrawalNote absence={overtime} words="overtime" />
          <p className="mt-1">{t('overtime.withdrawn.effect')}</p>
        </InlineMessage>
      ) : null}
      <dl className="grid grid-cols-1 gap-x-8 gap-y-4 sm:grid-cols-2">
        {items.map(({ label, value }) => (
          <div key={label} className="flex flex-col gap-1">
            <dt className="text-xs font-medium text-muted-foreground">{label}</dt>
            <dd className="text-sm">{value ?? <NotSet />}</dd>
          </div>
        ))}
      </dl>
      {minutes !== null && offer !== null && offer < minutes ? (
        <p className="text-sm">{t('overtime.detail.offerLess', { offer: duration(offer), asked: duration(minutes) })}</p>
      ) : null}
      {record.state.status === 'loading' ? <p className="text-sm text-muted-foreground">{t('approval.loadingDay')}</p> : null}
      {record.state.status === 'failed' ? (
        <InlineMessage tone="warning">
          <p>{t('overtime.detail.unavailable')}</p>
          {record.state.failure.kind === 'error' && record.state.failure.code !== 'NOT_FOUND' ? (
            <Button type="button" size="sm" variant="outline" className="mt-2 text-foreground" onClick={record.reload}>
              {t('common.retry')}
            </Button>
          ) : null}
        </InlineMessage>
      ) : null}
      {waits ? <p className="text-sm text-muted-foreground">{t('short.detail.applying')}</p> : null}
      {request.status === 'IN_APPROVAL' ? <p className="text-xs text-muted-foreground">{t('overtime.detail.effect')}</p> : null}
      {overtime ? (
        <div className="flex flex-wrap items-center gap-4 text-sm">
          <Link
            href={TIME_PATHS.overtimeRequests({ employee: overtime.employee_id })}
            className="inline-flex min-h-11 items-center text-primary underline-offset-4 hover:underline sm:min-h-0"
          >
            {t('overtime.detail.all')}
          </Link>
          {overtime.work_date <= today ? (
            <Link
              href={TIME_PATHS.employeeMonth(overtime.employee_id, overtime.work_date.slice(0, 7))}
              className="inline-flex min-h-11 items-center text-primary underline-offset-4 hover:underline sm:min-h-0"
            >
              {t('approval.openMonth')}
            </Link>
          ) : null}
          {mayWithdraw(overtime) ? (
            <Button type="button" size="sm" variant="outline" className="max-sm:h-11" onClick={() => setWithdrawing(true)}>
              {t('overtime.withdraw.action')}
            </Button>
          ) : null}
        </div>
      ) : null}
      {withdrawing && overtime ? (
        <WithdrawOvertimeDialog
          request={overtime}
          own={me.state.status === 'ready' && me.state.data.employee_id === overtime.employee_id}
          onClose={(stale) => {
            setWithdrawing(false);
            if (stale) record.reload();
          }}
          onWithdrawn={(withdrawn) => {
            setWithdrawing(false);
            record.setData(withdrawn);
            setNotice(t('overtime.withdraw.done'));
          }}
        />
      ) : null}
    </section>
  );
}
