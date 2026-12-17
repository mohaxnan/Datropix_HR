import { instantToCivilDate } from '@datropix/date-utils';
import type { ReactNode } from 'react';
import { Link } from '@/app/router';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { daysWaiting, rememberOpened, waitsFor } from './allRequests';
import { shortRef } from './approvalsForms';
import type { EmployeeRef, RequestOverviewItem } from './approvalsTypes';
import { Ltr, NotSet, OverdueBadge, StatusBadge, TableRegion, tdClasses, thClasses, useMyMembershipId, usePick, useRoleName } from './approvalsUi';
import { useNarrow } from './designer/designerUi';
import { APPROVALS_PATHS } from './paths';
import { RemindControl, type ReminderState } from './RemindControl';
import { useApprovalsTranslation } from './useApprovalsTranslation';

/** The requests: a table, or cards on a phone. Whom each one waits for is the strongest text of its row. */
export function AllRequestsTable({
  items,
  href,
  search,
  onReminder,
  onStale,
}: {
  items: readonly RequestOverviewItem[];
  /** The address of this list, for the way back from a request. */
  href: string;
  /** What was searched for: it goes along in memory, not in the address. */
  search: string;
  onReminder: (id: string, next: ReminderState) => void;
  onStale: () => void;
}) {
  const { t } = useApprovalsTranslation();
  const narrow = useNarrow();
  const pick = usePick();
  const dates = useDateFormatters();
  const waiting = useWaiting();

  const person = (item: RequestOverviewItem): ReactNode => {
    // Named only when somebody else sent it: for his own request one name is enough.
    const sender = item.requester && item.requester.id !== item.subject?.id ? item.requester : null;
    return (
      <>
        {item.subject ? (
          <PersonName person={item.subject} />
        ) : (
          <span className="font-normal text-muted-foreground">{t(item.request_type_code === 'payroll_run' ? 'all.noPerson' : 'all.unnamed')}</span>
        )}
        {sender ? (
          <span className="block text-xs font-normal text-muted-foreground">{t('all.sentBy', { name: pick(sender.full_name_ar, sender.full_name_en) })}</span>
        ) : null}
      </>
    );
  };
  const request = (item: RequestOverviewItem) => (
    <>
      <Link
        href={APPROVALS_PATHS.request(item.id)}
        data-request-link={item.id}
        onClick={() => rememberOpened(item.id, href, search)}
        className="font-medium text-primary underline-offset-4 hover:underline max-sm:inline-flex max-sm:min-h-11 max-sm:items-center"
      >
        {pick(item.request_type_name_ar, item.request_type_name_en)}
      </Link>
      <span className="flex flex-wrap gap-x-2 text-xs text-muted-foreground">
        <Ltr>{shortRef(item.id)}</Ltr>
        <span>{t('all.sentOn', { date: dates.civil(instantToCivilDate(item.submitted_at)) })}</span>
      </span>
    </>
  );
  const state = (item: RequestOverviewItem) => (
    <div className="flex flex-col items-start gap-1">
      <StatusBadge status={item.status} takenBack={item.taken_back_at} />
      {item.status === 'APPROVED' && item.taken_back_at ? (
        <span className="text-xs text-muted-foreground">{dates.civil(instantToCivilDate(item.taken_back_at))}</span>
      ) : null}
      {item.status === 'IN_APPROVAL' && item.current_step && item.step_count > 1 ? (
        <span className="text-xs text-muted-foreground">{t('all.step', { current: item.current_step, total: item.step_count })}</span>
      ) : null}
    </div>
  );
  const remind = (item: RequestOverviewItem) =>
    item.status === 'IN_APPROVAL' ? (
      <RemindControl id={item.id} who={waiting.name(item)} reminder={item} onChange={(next) => onReminder(item.id, next)} onStale={onStale} />
    ) : null;

  if (narrow) {
    return (
      <ul aria-label={t('all.title')} className="flex flex-col gap-3">
        {items.map((item) => (
          <li key={item.id} className="flex flex-col gap-2 rounded-card border border-border bg-card p-4 text-sm">
            <div className="flex items-start justify-between gap-3">
              <div className="min-w-0 font-medium break-words">{person(item)}</div>
              {state(item)}
            </div>
            <div>{request(item)}</div>
            {item.status === 'IN_APPROVAL' || item.status === 'RETURNED' ? (
              <div className="rounded-input bg-muted p-3">
                <p className="text-xs text-muted-foreground">{t('all.col.waiting')}</p>
                {waiting.cell(item)}
              </div>
            ) : (
              waiting.cell(item)
            )}
            {remind(item)}
          </li>
        ))}
      </ul>
    );
  }
  return (
    <TableRegion label={t('all.title')}>
      <table className="w-full text-sm">
        <caption className="sr-only">{t('all.title')}</caption>
        <thead className="bg-muted text-muted-foreground">
          <tr>
            <th scope="col" className={`${thClasses} min-w-36`}>{t('all.col.person')}</th>
            <th scope="col" className={thClasses}>{t('all.col.request')}</th>
            <th scope="col" className={`${thClasses} min-w-64`}>{t('all.col.waiting')}</th>
            <th scope="col" className={thClasses}>{t('all.col.status')}</th>
            <th scope="col" className={thClasses}>{t('all.col.remind')}</th>
          </tr>
        </thead>
        <tbody>
          {items.map((item) => (
            <tr key={item.id} className="border-t border-border">
              <th scope="row" className={`${thClasses} align-top`}>{person(item)}</th>
              <td className={tdClasses}>{request(item)}</td>
              <td className={tdClasses}>{waiting.cell(item)}</td>
              <td className={tdClasses}>{state(item)}</td>
              <td className={tdClasses}>{remind(item)}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </TableRegion>
  );
}

function PersonName({ person }: { person: EmployeeRef }) {
  const pick = usePick();
  return (
    <>
      {pick(person.full_name_ar, person.full_name_en)}
      <span className="block text-xs font-normal whitespace-nowrap text-muted-foreground">
        <Ltr>{person.employee_code}</Ltr>
      </span>
    </>
  );
}

/** Whom a request waits for, since when and until when; of an ended one, when it ended. */
function useWaiting() {
  const { t } = useApprovalsTranslation();
  const pick = usePick();
  const dates = useDateFormatters();
  const today = useTodayCivilDate();
  const me = useMyMembershipId();
  const defaultRole = useRoleName();
  const day = (instant: string) => dates.civil(instantToCivilDate(instant));

  const name = (item: RequestOverviewItem): string => {
    switch (waitsFor(item, me)) {
      case 'ME':
        return t('all.waiting.me');
      case 'PERSON':
        return pick(item.assignee!.full_name_ar, item.assignee!.full_name_en);
      case 'ROLE':
        return pick(item.assignee_role_name_ar ?? '', item.assignee_role_name_en ?? '') || defaultRole(item.assignee_role_code);
      case 'MEMBER':
        return t('all.waiting.unnamed');
      case 'REQUESTER':
        return item.requester ? pick(item.requester.full_name_ar, item.requester.full_name_en) : t('all.waiting.requester');
      default:
        return t('all.waiting.nobody');
    }
  };

  const cell = (item: RequestOverviewItem): ReactNode => {
    const kind = waitsFor(item, me);
    if (kind === 'ENDED') {
      return item.decided_at ? <span className="text-muted-foreground">{t('all.waiting.ended', { date: day(item.decided_at) })}</span> : <NotSet />;
    }
    const days = item.waiting_since ? daysWaiting(item.waiting_since, today) : null;
    return (
      <div className="flex flex-col items-start gap-1">
        <span className="font-semibold">{name(item)}</span>
        {kind === 'ROLE' ? <span className="text-xs text-muted-foreground">{t('all.waiting.role')}</span> : null}
        {kind === 'REQUESTER' ? <span className="text-xs text-muted-foreground">{t('all.waiting.returned')}</span> : null}
        {days !== null ? (
          <time dateTime={item.waiting_since!} title={dates.instant(item.waiting_since!)}>
            {days === 0 ? t('all.sinceToday') : t('all.since', { count: days })}
          </time>
        ) : null}
        {item.overdue ? <OverdueBadge /> : null}
        {item.step_due_at ? (
          <span className="text-xs text-muted-foreground">{t(item.overdue ? 'all.wasDue' : 'all.due', { date: day(item.step_due_at) })}</span>
        ) : null}
      </div>
    );
  };
  return { name, cell };
}
