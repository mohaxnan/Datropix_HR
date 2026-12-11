import { type ReactNode, useId } from 'react';
import { Link } from '@/app/router';
import { LoadingState } from '@/components/states';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { NotSet, usePick } from '@/modules/approvals/approvalsUi';
import { peopleApi } from '@/modules/people/peopleApi';
import { TIME_PATHS } from './paths';
import { timeApi } from './timeApi';
import { CORRECTION_APPROVAL_TYPE_CODE } from './timeTypes';
import { Clock, CorrectionStatusBadge, DayStatusBadge, Minutes } from './timeUi';
import { useTimeTranslation } from './useTimeTranslation';

/** True for an approvals request that an attendance correction created. */
export function isCorrectionApproval(request: { request_type_code: string }): boolean {
  return request.request_type_code === CORRECTION_APPROVAL_TYPE_CODE;
}

/** Inbox line under a correction: "Attendance correction · 10 Dec 2026" (from the request's facts). */
export function CorrectionFactsLine({ facts }: { facts: unknown }) {
  const { t } = useTimeTranslation();
  const dates = useDateFormatters();
  const workDate =
    facts && typeof facts === 'object' && typeof (facts as { work_date?: unknown }).work_date === 'string'
      ? (facts as { work_date: string }).work_date
      : null;
  if (!workDate) return null;
  return (
    <span className="block text-xs font-normal text-muted-foreground">
      {t('approval.factsLine', { date: dates.civil(workDate) })}
    </span>
  );
}

function EmployeeName({ id }: { id: string }) {
  const client = useApiClient();
  const pick = usePick();
  const { state } = useApiLoad(() => peopleApi.getEmployee(client, id), [client, id]);
  if (state.status !== 'ready') return <NotSet />;
  return <>{pick(state.data.full_name_ar, state.data.full_name_en)}</>;
}

/** What the day looks like now (before the correction is applied), so the approver can compare. */
function RecordedDay({ employeeId, date }: { employeeId: string; date: string }) {
  const { t } = useTimeTranslation();
  const client = useApiClient();
  const { state } = useApiLoad(() => timeApi.employeeAttendance(client, employeeId, date, date), [client, employeeId, date]);
  if (state.status === 'loading') return <span className="text-muted-foreground">{t('approval.loadingDay')}</span>;
  const day = state.status === 'ready' ? state.data.days[0] : undefined;
  if (!day) return <NotSet />;
  return (
    <span className="inline-flex flex-wrap items-center gap-2">
      <DayStatusBadge day={day} />
      <span>
        <Clock instant={day.check_in} /> – <Clock instant={day.check_out} />
      </span>
      {day.late_minutes > 0 ? <Minutes value={day.late_minutes} /> : null}
    </span>
  );
}

/**
 * Request detail: the correction behind an approvals request — employee, day, the recorded day,
 * the requested check-in / check-out (Saudi time), the reason. Shown to requester, approvers, HR.
 */
export function CorrectionApprovalDetails({ correctionId }: { correctionId: string }) {
  const { t } = useTimeTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const headingId = useId();
  const { state } = useApiLoad(() => timeApi.getCorrection(client, correctionId), [client, correctionId]);

  let body: ReactNode;
  if (state.status === 'loading') body = <LoadingState lines={3} />;
  else if (state.status === 'failed') body = <InlineMessage tone="warning">{t('approval.unavailable')}</InlineMessage>;
  else {
    const correction = state.data;
    const items: Array<{ label: string; value: ReactNode }> = [
      { label: t('col.employee'), value: <EmployeeName id={correction.employee_id} /> },
      { label: t('correction.field.work_date'), value: dates.civil(correction.work_date) },
      { label: t('approval.recorded'), value: <RecordedDay employeeId={correction.employee_id} date={correction.work_date} /> },
      { label: t('approval.requestedIn'), value: correction.check_in_at ? <Clock instant={correction.check_in_at} /> : null },
      { label: t('approval.requestedOut'), value: correction.check_out_at ? <Clock instant={correction.check_out_at} /> : null },
      { label: t('col.status'), value: <CorrectionStatusBadge status={correction.status} /> },
      { label: t('correction.field.reason'), value: correction.reason },
    ];
    body = (
      <>
        <dl className="grid grid-cols-1 gap-x-8 gap-y-4 sm:grid-cols-2">
          {items.map(({ label, value }) => (
            <div key={label} className="flex flex-col gap-1">
              <dt className="text-xs font-medium text-muted-foreground">{label}</dt>
              <dd className="text-sm">{value ?? <NotSet />}</dd>
            </div>
          ))}
        </dl>
        <p className="mt-4 text-sm">
          <Link
            href={TIME_PATHS.employeeMonth(correction.employee_id, correction.work_date.slice(0, 7))}
            className="text-primary underline-offset-4 hover:underline"
          >
            {t('approval.openMonth')}
          </Link>
        </p>
      </>
    );
  }

  return (
    <section aria-labelledby={headingId} className="mb-6 rounded-card border border-border bg-card p-4 sm:p-6">
      <h2 id={headingId} className="mb-4 text-base font-semibold">
        {t('approval.title')}
      </h2>
      {body}
    </section>
  );
}
