import { BadgeCheckIcon, CircleXIcon } from 'lucide-react';
import { Link } from '@/app/router';
import { InlineMessage } from '@/components/ui/field';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { TIME_PATHS } from './paths';
import { requestsOutcome, splitAffected } from './rosterToolsModel';
import type { RosterAffectedRequest } from './scheduleTypes';
import { useScheduleTranslation } from './useScheduleTranslation';

/**
 * The overtime requests and short absences on days whose published shift a publish removes or replaces (T-0262 S3), in
 * «مراجعة ونشر الجدول»: the waiting ones it closes, and the approved ones it leaves for HR. Each line opens the employee's
 * own list of that kind in a new tab (the review stays open); the server lists only people whose attendance the reader sees.
 */
export function AffectedRequests({
  requests,
  employeeName,
}: {
  requests: readonly RosterAffectedRequest[] | undefined;
  employeeName: (id: string) => string;
}) {
  const { t } = useScheduleTranslation();
  const { can } = usePermissions();
  const { closing, approved } = splitAffected(requests);
  return (
    <>
      {can(PERMISSION.timeAttendanceRead) ? null : <InlineMessage tone="warning">{t('publish.affected.hidden')}</InlineMessage>}
      {closing.length > 0 ? (
        <InlineMessage tone="warning">
          <p className="flex items-center gap-2 font-medium">
            <CircleXIcon className="size-4 shrink-0" aria-hidden="true" />
            {t('publish.affected.closing', { count: closing.length })}
          </p>
          <RequestLines requests={closing} label={t('publish.affected.closing', { count: closing.length })} employeeName={employeeName} />
          <p className="mt-1 text-xs">{t('publish.affected.closingNote')}</p>
        </InlineMessage>
      ) : null}
      {approved.length > 0 ? (
        <InlineMessage>
          <p className="flex items-center gap-2 font-medium">
            <BadgeCheckIcon className="size-4 shrink-0" aria-hidden="true" />
            {t('publish.affected.approved', { count: approved.length })}
          </p>
          <RequestLines requests={approved} label={t('publish.affected.approved', { count: approved.length })} employeeName={employeeName} />
          <p className="mt-1 text-xs">{t('publish.affected.approvedNote')}</p>
        </InlineMessage>
      ) : null}
    </>
  );
}

function RequestLines({
  requests,
  label,
  employeeName,
}: {
  requests: readonly RosterAffectedRequest[];
  label: string;
  employeeName: (id: string) => string;
}) {
  const { t } = useScheduleTranslation();
  const dates = useDateFormatters();
  return (
    <ul aria-label={label} className="mt-1 max-h-48 list-disc overflow-y-auto ps-5">
      {requests.map((request) => {
        const line = t('publish.affected.line', {
          name: employeeName(request.employee_id),
          date: dates.civil(request.work_date),
          kind: t(`publish.affected.${request.kind}`),
        });
        const employee = { employee: request.employee_id };
        return (
          <li key={request.request_id}>
            {line}{' '}
            <Link
              href={request.kind === 'OVERTIME' ? TIME_PATHS.overtimeRequests(employee) : TIME_PATHS.shortAbsences(employee)}
              target="_blank"
              rel="noopener"
              className="inline-flex min-h-11 items-center underline underline-offset-4 sm:min-h-0"
              aria-label={t('publish.affected.openOf', { line })}
            >
              {t('publish.affected.open')}
            </Link>
          </li>
        );
      })}
    </ul>
  );
}

/** The sentences after a publish or an unpublish: how many requests it closed, how many approved ones wait for HR. */
export function useRequestsOutcomeText() {
  const { t } = useScheduleTranslation();
  return (result: Parameters<typeof requestsOutcome>[0]): string[] => {
    const { closed, approvedLeft } = requestsOutcome(result);
    return [
      ...(closed > 0 ? [t('publish.closed', { count: closed })] : []),
      ...(approvedLeft > 0 ? [t('publish.approvedLeft', { count: approvedLeft })] : []),
    ];
  };
}
