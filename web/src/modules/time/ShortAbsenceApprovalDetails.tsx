import { type ReactNode, useId, useState } from 'react';
import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ClientResult, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { Ltr, NotSet, Notice } from '@/modules/approvals/approvalsUi';
import type { ApprovalRequest } from '@/modules/approvals/approvalsTypes';
import { RecordedDay } from './CorrectionApprovalDetails';
import { DayEffectFigures, ShortAbsenceStatusBadge, ShortAbsenceTime, WithdrawShortAbsenceDialog, WithdrawalNote, useMayWithdraw } from './ShortAbsenceParts';
import { TIME_PATHS } from './paths';
import { isWholeDay, readShortAbsenceFacts } from './shortAbsenceModel';
import { timeApi } from './timeApi';
import { SHORT_ABSENCE_TYPE_CODE, type ShortAbsence } from './timeTypes';
import { useDuration, useMonthLabel, useMyEmployee } from './timeUi';
import { useTimeTranslation } from './useTimeTranslation';

/** True for an approvals request that a short absence created. */
export function isShortAbsenceApproval(request: { request_type_code: string }): boolean {
  return request.request_type_code === SHORT_ABSENCE_TYPE_CODE;
}

const NO_RECORD: ClientResult<null> = { data: null, response: new Response() };

/**
 * Request detail: who wants to be away, which day, from when to when, how many minutes and how many in that
 * month (T-0207). Those come from the request, so every approver sees them; the reason, the punches and his
 * other requests come from the attendance record, for who may read it. So do the kind of reason and the minutes
 * of the day before and after an approval (T-0237 slice 2): counted now while the request waits, as kept with the
 * decision afterwards. The requester reads the same card on his request.
 */
export function ShortAbsenceApprovalDetails({ request, employeeName }: { request: ApprovalRequest; employeeName: string }) {
  const { t } = useTimeTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const duration = useDuration();
  const monthLabel = useMonthLabel();
  const today = useTodayCivilDate();
  const mayWithdraw = useMayWithdraw();
  const me = useMyEmployee();
  const headingId = useId();
  const [withdrawing, setWithdrawing] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const id = request.entity_ref;
  // A decision changes the record too, so it is read again with the state of the request.
  const record = useApiLoad<ShortAbsence | null>(
    () => (id ? timeApi.getShortAbsence(client, id) : Promise.resolve(NO_RECORD)),
    [client, id, request.status],
  );
  const absence = record.state.status === 'ready' ? record.state.data : null;
  const facts = readShortAbsenceFacts(request.facts);
  const { work_date, month_minutes, limit_minutes } = facts;
  const over = month_minutes !== null && limit_minutes !== null && month_minutes > limit_minutes;
  const month = work_date?.slice(0, 7) ?? null;
  const waits = absence?.status === 'PENDING' && request.status === 'APPROVED';

  const items: Array<{ label: string; value: ReactNode }> = [
    { label: t('col.employee'), value: employeeName },
    { label: t('short.form.work_date'), value: work_date ? dates.civil(work_date) : null },
    {
      label: t('short.detail.hours'),
      value:
        absence && isWholeDay(absence) ? (
          t('short.kind.FULL_DAY')
        ) : facts.from && facts.to ? (
          <>
            <Ltr>{facts.from}</Ltr> – <Ltr>{facts.to}</Ltr>
          </>
        ) : null,
    },
    { label: t('short.detail.minutes'), value: facts.minutes === null ? null : duration(facts.minutes) },
    {
      label: month ? t('short.detail.month', { month: monthLabel(month) }) : t('short.detail.monthPlain'),
      value:
        month_minutes === null
          ? null
          : limit_minutes === null
            ? t('short.detail.noLimit', { total: duration(month_minutes) })
            : t('short.detail.ofLimit', { total: duration(month_minutes), limit: duration(limit_minutes) }),
    },
    ...(absence
      ? [
          ...(absence.work_date < today
            ? [{ label: t('approval.recorded'), value: <RecordedDay employeeId={absence.employee_id} date={absence.work_date} /> }]
            : []),
          ...(absence.kind && !isWholeDay(absence) ? [{ label: t('short.detail.kind'), value: t(`short.kind.${absence.kind}`) }] : []),
          ...(absence.reason_kind ? [{ label: t('short.detail.reasonKind'), value: t(`short.reasonKind.${absence.reason_kind}`) }] : []),
          { label: t('short.form.reason'), value: <span className="break-words">{absence.reason}</span> },
          // Until the decision has reached the record, its old state would contradict the request.
          ...(waits ? [] : [{ label: t('col.status'), value: <ShortAbsenceStatusBadge status={absence.status} /> }]),
        ]
      : []),
  ];

  return (
    <section aria-labelledby={headingId} className="mb-6 flex flex-col gap-4 rounded-card border border-border bg-card p-4 sm:p-6">
      <h2 id={headingId} className="text-base font-semibold">
        {t('short.detail.title')}
      </h2>
      <Notice text={notice} />
      {absence?.withdrawal ? (
        <InlineMessage tone="warning">
          <WithdrawalNote absence={absence} />
          <p className="mt-1">{t('short.withdrawn.effect')}</p>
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
      {over ? <InlineMessage tone="warning">{t('short.detail.over', { over: duration(month_minutes - limit_minutes) })}</InlineMessage> : null}
      {record.state.status === 'loading' ? <p className="text-sm text-muted-foreground">{t('approval.loadingDay')}</p> : null}
      {record.state.status === 'failed' ? (
        <InlineMessage tone="warning">
          <p>{t('short.detail.unavailable')}</p>
          {record.state.failure.kind === 'error' && record.state.failure.code !== 'NOT_FOUND' ? (
            <Button type="button" size="sm" variant="outline" className="mt-2 text-foreground" onClick={record.reload}>
              {t('common.retry')}
            </Button>
          ) : null}
        </InlineMessage>
      ) : null}
      {absence?.effect ? <DayEffectFigures effect={absence.effect} month={absence.work_date.slice(0, 7)} /> : null}
      {absence && month ? <OthersOfMonth absence={absence} month={month} /> : null}
      {waits ? <p className="text-sm text-muted-foreground">{t('short.detail.applying')}</p> : null}
      {request.status === 'IN_APPROVAL' ? (
        <p className="text-xs text-muted-foreground">{t(absence && isWholeDay(absence) ? 'short.detail.effectWhole' : 'short.detail.effect')}</p>
      ) : null}
      {absence ? (
        <div className="flex flex-wrap items-center gap-4 text-sm">
          <Link
            href={TIME_PATHS.shortAbsences({ employee: absence.employee_id })}
            className="inline-flex min-h-11 items-center text-primary underline-offset-4 hover:underline sm:min-h-0"
          >
            {t('short.detail.all')}
          </Link>
          {absence.work_date <= today ? (
            <Link
              href={TIME_PATHS.employeeMonth(absence.employee_id, absence.work_date.slice(0, 7))}
              className="inline-flex min-h-11 items-center text-primary underline-offset-4 hover:underline sm:min-h-0"
            >
              {t('approval.openMonth')}
            </Link>
          ) : null}
          {mayWithdraw(absence) ? (
            <Button type="button" size="sm" variant="outline" className="max-sm:h-11" onClick={() => setWithdrawing(true)}>
              {t('short.withdraw.action')}
            </Button>
          ) : null}
        </div>
      ) : null}
      {withdrawing && absence ? (
        <WithdrawShortAbsenceDialog
          absence={absence}
          own={me.state.status === 'ready' && me.state.data.employee_id === absence.employee_id}
          onClose={(stale) => {
            setWithdrawing(false);
            if (stale) record.reload();
          }}
          onWithdrawn={(withdrawn) => {
            setWithdrawing(false);
            record.setData(withdrawn);
            setNotice(t('short.withdraw.done'));
          }}
        />
      ) : null}
    </section>
  );
}

/** His other requests in the same month: how often, not only how many minutes. Left out when they cannot be read. */
function OthersOfMonth({ absence, month }: { absence: ShortAbsence; month: string }) {
  const { t } = useTimeTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const duration = useDuration();
  const { state } = useApiLoad(() => timeApi.listShortAbsences(client, { employee_id: absence.employee_id, limit: 200 }), [client, absence.employee_id]);
  if (state.status !== 'ready') return null;
  const others = state.data.items.filter(
    (other) => other.id !== absence.id && other.work_date.startsWith(month) && (other.status === 'PENDING' || other.status === 'APPROVED'),
  );
  if (others.length === 0) return <p className="text-sm">{t('short.detail.noOthers')}</p>;
  return (
    <div className="text-sm">
      <h3 className="mb-2 font-medium">{t('short.detail.others', { count: others.length })}</h3>
      <ul className="flex flex-col gap-2">
        {others.map((other) => (
          <li key={other.id} className="flex flex-wrap items-center gap-x-3 gap-y-1">
            <span>{dates.civil(other.work_date)}</span>
            <ShortAbsenceTime absence={other} />
            <span>{duration(other.minutes)}</span>
            <ShortAbsenceStatusBadge status={other.status} />
          </li>
        ))}
      </ul>
    </div>
  );
}
