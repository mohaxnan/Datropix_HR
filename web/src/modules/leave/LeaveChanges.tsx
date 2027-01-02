import { CalendarCheckIcon, CalendarClockIcon } from 'lucide-react';
import { type ReactNode, useId, useState } from 'react';
import { Link, useLocationSearch } from '@/app/router';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { LoadMore, Notice, TableRegion, usePersonLabel } from '@/modules/approvals/approvalsUi';
import { APPROVALS_PATHS } from '@/modules/approvals/paths';
import { usePaged } from '@/modules/approvals/usePaged';
import { useMyEmployee } from '@/modules/time/timeUi';
import { type ChangedLeave, LeaveChangeDialog } from './LeaveChangeDialog';
import { CHANGE_KINDS, changeOfRequest } from './leaveChangeModel';
import { dayWords, formatDaysX100 } from './leaveModel';
import { leaveApi } from './leaveApi';
import { LEAVE_STATUSES, type LeaveChange, type LeaveChangeKind, type LeaveRequest, type LeaveStatus } from './leaveTypes';
import { LeaveStatusBadge, leaveTdClasses, leaveThClasses, useLeaveTypes } from './leaveUi';
import { useLeaveTranslation } from './useLeaveTranslation';

interface Asked {
  leave: ChangedLeave;
  kind: LeaveChangeKind;
  own: boolean;
  employeeId: string;
  employeeName?: string;
}

/** One change dialog for a page: `open` it from a button, put `dialog` at the end of the page. */
export function useLeaveChange({ typeName, onSent, onStale }: { typeName: (code: string) => string; onSent: (message: string) => void; onStale: () => void }) {
  const [asked, setAsked] = useState<Asked | null>(null);
  const dialog = asked ? (
    <LeaveChangeDialog
      key={`${asked.leave.id}-${asked.kind}`}
      {...asked}
      typeName={typeName(asked.leave.leave_type_code)}
      onClose={(stale) => {
        setAsked(null);
        if (stale) onStale();
      }}
      onSent={(message) => {
        setAsked(null);
        onSent(message);
      }}
    />
  ) : null;
  return { open: setAsked, isOpen: asked !== null, dialog };
}

/** The changes the server takes from this reader now (`follow_ups`): nothing is worked out here. */
export function LeaveChangeButtons({ request, name, onOpen }: { request: LeaveRequest; name: string; onOpen: (kind: LeaveChangeKind) => void }) {
  const { t } = useLeaveTranslation();
  const open = CHANGE_KINDS.filter((kind) => request.follow_ups?.includes(kind));
  if (open.length === 0) return null;
  return (
    <div className="mt-2 flex flex-wrap gap-2">
      {open.map((kind) => (
        <Button
          key={kind}
          type="button"
          size="sm"
          variant={kind === 'CONFIRM_RETURN' ? 'default' : 'outline'}
          className="max-sm:h-11"
          aria-label={`${t(`change.action.${kind}`)}: ${name}`}
          onClick={() => onOpen(kind)}
        >
          {t(`change.action.${kind}`)}
        </Button>
      ))}
    </div>
  );
}

/** Under the status of a leave: a change that waits, or the day he was back. */
export function LeaveChangeState({ request }: { request: LeaveRequest }) {
  const { t } = useLeaveTranslation();
  const dates = useDateFormatters();
  return (
    <>
      {request.open_change ? (
        <span className="mt-1 block text-xs text-muted-foreground">{t('change.waiting', { change: t(`change.action.${request.open_change.kind}`) })}</span>
      ) : null}
      {request.returned_on ? <span className="mt-1 block text-xs text-muted-foreground">{t('change.returnedOn', { date: dates.civil(request.returned_on) })}</span> : null}
    </>
  );
}

/** The days a change adds or takes off, in words. */
function DaysChange({ x100 }: { x100: number }) {
  const { t } = useLeaveTranslation();
  if (x100 === 0) return <>{t('change.sameDays')}</>;
  return <>{t(x100 > 0 ? 'change.moreDays' : 'change.fewerDays', { days: t('common.days', { ...dayWords(formatDaysX100(Math.abs(x100))) }) })}</>;
}

/** Requests to change a leave, newest first. `showEmployee`: lists of more than one person. */
function LeaveChangeTable({
  changes,
  typeName,
  caption,
  showEmployee = false,
}: {
  changes: readonly LeaveChange[];
  typeName: (code: string) => string;
  caption: string;
  showEmployee?: boolean;
}) {
  const { t } = useLeaveTranslation();
  const dates = useDateFormatters();
  const person = usePersonLabel();
  const me = useMyEmployee();
  const asked = (change: LeaveChange): string | null => {
    if (change.return_date) return t('change.asked.back', { date: dates.civil(change.return_date) });
    return change.kind === 'EXTEND' && change.end_date_after ? t('change.asked.until', { date: dates.civil(change.end_date_after) }) : null;
  };
  return (
    <TableRegion label={caption}>
      <table className="stack-table w-full text-sm">
        <caption className="sr-only">{caption}</caption>
        <thead className="bg-muted text-muted-foreground">
          <tr>
            {showEmployee ? <th scope="col" className={leaveThClasses}>{t('col.employee')}</th> : null}
            <th scope="col" className={leaveThClasses}>{t('change.col.change')}</th>
            <th scope="col" className={leaveThClasses}>{t('change.col.leave')}</th>
            <th scope="col" className={leaveThClasses}>{t('change.col.days')}</th>
            <th scope="col" className={leaveThClasses}>{t('change.col.sentAt')}</th>
            <th scope="col" className={leaveThClasses}>{t('col.status')}</th>
            <th scope="col" className={leaveThClasses}>{t('col.approval')}</th>
          </tr>
        </thead>
        <tbody>
          {changes.map((change) => (
            <tr key={change.id} className="border-t border-border">
              {showEmployee ? <td data-label={t('col.employee')} className={leaveTdClasses}>{person(change.employee)}</td> : null}
              <th scope="row" className={leaveThClasses}>
                {t(`change.action.${change.kind}`)}
                <span className="block text-xs font-normal text-muted-foreground">{asked(change)}</span>
                {change.reason ? <span className="block text-xs font-normal text-muted-foreground wrap-anywhere">{change.reason}</span> : null}
              </th>
              <td data-label={t('change.col.leave')} className={leaveTdClasses}>
                {typeName(change.leave_type_code)}
                <span className="block text-xs text-muted-foreground">
                  {t('takeBack.period', { from: dates.civil(change.start_date), to: dates.civil(change.end_date_before) })}
                </span>
              </td>
              <td data-label={t('change.col.days')} className={leaveTdClasses}>
                <DaysChange x100={change.days_change_x100} />
              </td>
              <td data-label={t('change.col.sentAt')} className={leaveTdClasses}>
                {dates.instant(change.created_at)}
                {change.opened_by_punch ? <span className="block text-xs text-muted-foreground">{t('change.byPunch')}</span> : null}
              </td>
              <td data-label={t('col.status')} className={leaveTdClasses}>
                <LeaveStatusBadge status={change.status} />
                {change.not_applied && me.state.status === 'ready' ? (
                  <span className="mt-1 block text-xs text-muted-foreground">
                    {t(`change.notApplied.${change.employee_id === me.state.data.employee_id ? 'mine' : 'hr'}.${change.not_applied}`)}
                  </span>
                ) : null}
              </td>
              <td data-label={t('col.approval')} className={leaveTdClasses}>
                <Link
                  href={APPROVALS_PATHS.request(change.approval_request_id)}
                  className="text-primary underline-offset-4 hover:underline"
                  aria-label={t('change.approvalLink', { change: t(`change.action.${change.kind}`), from: dates.civil(change.start_date) })}
                >
                  {t('col.approvalView')}
                </Link>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </TableRegion>
  );
}

/** The requests to change my own leave, on my leave page. `version` counts up when one was sent. */
export function MyLeaveChanges({ employeeId, typeName, version }: { employeeId: string; typeName: (code: string) => string; version: number }) {
  const { t } = useLeaveTranslation();
  const client = useApiClient();
  const list = usePaged((cursor) => leaveApi.listChanges(client, { employee_id: employeeId, cursor }), [client, employeeId, version]);
  return (
    <>
      <h2 className="mb-4 mt-8 text-base font-semibold">{t('change.listMine')}</h2>
      {list.state.status === 'loading' ? (
        <LoadingState lines={2} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : list.items.length === 0 && !list.hasMore ? (
        <p className="text-sm text-muted-foreground">{t('change.noneMine')}</p>
      ) : (
        <>
          <LeaveChangeTable changes={list.items} typeName={typeName} caption={t('change.listMine')} />
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
        </>
      )}
    </>
  );
}

/** HR and managers: every request to change a leave within the reader's reach. */
export function LeaveChangesPanel({ typeName }: { typeName: (code: string) => string }) {
  const { t } = useLeaveTranslation();
  const client = useApiClient();
  const search = useLocationSearch();
  // A link may open the list on one status (`?status=`).
  const [status, setStatus] = useState<LeaveStatus | ''>(() => LEAVE_STATUSES.find((value) => value === new URLSearchParams(search).get('status')) ?? 'PENDING');
  const [kind, setKind] = useState<LeaveChangeKind | ''>('');
  const list = usePaged((cursor) => leaveApi.listChanges(client, { status: status || undefined, kind: kind || undefined, cursor }), [client, status, kind]);
  return (
    <>
      <div className="mb-4 grid max-w-xl grid-cols-1 gap-4 sm:grid-cols-2">
        <Field label={t('hr.filter.requestStatus')}>
          {(control) => (
            <Select {...control} name="status" value={status} onChange={(event) => setStatus(event.target.value as LeaveStatus | '')}>
              <option value="">{t('tab.all')}</option>
              {LEAVE_STATUSES.map((value) => (
                <option key={value} value={value}>
                  {t(`status.${value}`)}
                </option>
              ))}
            </Select>
          )}
        </Field>
        <Field label={t('change.col.change')}>
          {(control) => (
            <Select {...control} name="kind" value={kind} onChange={(event) => setKind(event.target.value as LeaveChangeKind | '')}>
              <option value="">{t('tab.all')}</option>
              {CHANGE_KINDS.map((value) => (
                <option key={value} value={value}>
                  {t(`change.action.${value}`)}
                </option>
              ))}
            </Select>
          )}
        </Field>
      </div>
      {list.state.status === 'loading' ? (
        <LoadingState lines={6} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : list.items.length === 0 && !list.hasMore ? (
        <EmptyState icon={CalendarClockIcon} title={t('change.noneTitle')} description={t('change.none')} />
      ) : (
        <>
          <LeaveChangeTable changes={list.items} typeName={typeName} caption={t('change.list')} showEmployee />
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
        </>
      )}
    </>
  );
}

/**
 * HR and managers: whose leave ended and who has not confirmed the return. A list, never an absence. `me`: the reader's employee,
 * null = none, undefined = not known yet, and then nothing is offered.
 */
export function LeaveNotBackPanel({ typeName, me }: { typeName: (code: string) => string; me: string | null | undefined }) {
  const { t } = useLeaveTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const person = usePersonLabel();
  const { can } = usePermissions();
  const list = usePaged((cursor) => leaveApi.listNotBack(client, { cursor }), [client]);
  const [notice, setNotice] = useState<string | null>(null);
  const change = useLeaveChange({
    typeName,
    onSent: (message) => {
      setNotice(message);
      list.reload();
    },
    onStale: list.reload,
  });
  return (
    <>
      <Notice text={notice} />
      <p className="mb-4 text-sm text-muted-foreground">{t('change.notBack.intro')}</p>
      {list.state.status === 'loading' ? (
        <LoadingState lines={6} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : list.items.length === 0 && !list.hasMore ? (
        <EmptyState icon={CalendarCheckIcon} title={t('change.notBack.noneTitle')} description={t('change.notBack.none')} />
      ) : (
        <>
          <TableRegion label={t('change.notBack.title')}>
            <table className="stack-table w-full text-sm">
              <caption className="sr-only">{t('change.notBack.title')}</caption>
              <thead className="bg-muted text-muted-foreground">
                <tr>
                  <th scope="col" className={leaveThClasses}>{t('col.employee')}</th>
                  <th scope="col" className={leaveThClasses}>{t('change.col.leave')}</th>
                  <th scope="col" className={leaveThClasses}>{t('change.notBack.expected')}</th>
                  <th scope="col" className={leaveThClasses}>{t('change.notBack.punch')}</th>
                  <th scope="col" className={leaveThClasses}>{t('hr.col.actions')}</th>
                </tr>
              </thead>
              <tbody>
                {list.items.map((row) => {
                  const name = person(row.employee);
                  const own = row.employee_id === me;
                  return (
                    <tr key={row.leave_request_id} className="border-t border-border">
                      <th scope="row" className={leaveThClasses}>{name}</th>
                      <td data-label={t('change.col.leave')} className={leaveTdClasses}>
                        {typeName(row.leave_type_code)}
                        <span className="block text-xs text-muted-foreground">
                          {t('takeBack.period', { from: dates.civil(row.start_date), to: dates.civil(row.end_date) })}
                        </span>
                      </td>
                      <td data-label={t('change.notBack.expected')} className={leaveTdClasses}>{dates.civil(row.expected_return_date)}</td>
                      <td data-label={t('change.notBack.punch')} className={leaveTdClasses}>
                        {row.first_punch_on ? dates.civil(row.first_punch_on) : <span className="text-muted-foreground">{t('change.notBack.noPunch')}</span>}
                      </td>
                      <td data-label={t('hr.col.actions')} className={leaveTdClasses}>
                        {row.open_change ? (
                          <span className="text-muted-foreground">{t('change.waiting', { change: t(`change.action.${row.open_change.kind}`) })}</span>
                        ) : me !== undefined && can(own ? PERMISSION.leaveSubmit : PERMISSION.leaveSubmitOnBehalf) ? (
                          <Button
                            type="button"
                            size="sm"
                            variant="outline"
                            className="max-sm:h-11"
                            aria-label={`${t('change.action.CONFIRM_RETURN')}: ${name}`}
                            onClick={() =>
                              change.open({
                                leave: { id: row.leave_request_id, leave_type_code: row.leave_type_code, start_date: row.start_date, end_date: row.end_date },
                                kind: 'CONFIRM_RETURN',
                                own,
                                employeeId: row.employee_id,
                                employeeName: name,
                              })
                            }
                          >
                            {t('change.action.CONFIRM_RETURN')}
                          </Button>
                        ) : (
                          <span className="text-muted-foreground">—</span>
                        )}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </TableRegion>
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
        </>
      )}
      {change.dialog}
    </>
  );
}

/** On the page of a leave request: the changes asked for this leave. Nothing when there was none. */
export function ChangesOfLeave({ leaveId, typeName, version }: { leaveId: string; typeName: (code: string) => string; version: number }) {
  const { t } = useLeaveTranslation();
  const client = useApiClient();
  const { state, reload } = useApiLoad(() => leaveApi.changesOf(client, leaveId), [client, leaveId, version]);
  if (state.status === 'loading') return null;
  if (state.status === 'failed') {
    return (
      <p className="mt-4 text-sm text-muted-foreground">
        {t('change.unread')}{' '}
        <Button type="button" size="sm" variant="outline" onClick={reload}>
          {t('calendar.reload')}
        </Button>
      </p>
    );
  }
  if (state.data.items.length === 0) return null;
  return (
    <div className="mt-6">
      <h3 className="mb-3 text-sm font-semibold">{t('change.list')}</h3>
      <LeaveChangeTable changes={state.data.items} typeName={typeName} caption={t('change.list')} />
    </div>
  );
}

/**
 * The page of an approvals request about a change (`leave_change`): the leave, what is asked and why. `fallback`: the facts
 * of the request, for a reader who cannot read the leave.
 */
export function LeaveChangeApprovalDetails({
  requestId,
  leaveId,
  requestStatus,
  payMayDiffer,
  fallback,
}: {
  requestId: string;
  leaveId: string | null;
  /** Read again when the request was decided. */
  requestStatus: string;
  /** The request says that a changed day was in a locked pay run when it was sent. */
  payMayDiffer: boolean;
  fallback: ReactNode;
}) {
  const { t } = useLeaveTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const person = usePersonLabel();
  const leaveTypes = useLeaveTypes();
  const me = useMyEmployee();
  const headingId = useId();
  const sheet = useApiLoad(() => leaveApi.changesOf(client, leaveId ?? ''), [client, leaveId, requestStatus]);
  const change = sheet.state.status === 'ready' ? changeOfRequest(sheet.state.data.items, requestId) : null;
  let body: ReactNode;
  if (sheet.state.status === 'loading') body = <LoadingState lines={3} />;
  else if (!change) {
    body = (
      <>
        <InlineMessage tone="warning" className="mb-4">
          {t('approval.unavailable')}
        </InlineMessage>
        {fallback}
      </>
    );
  } else {
    const items: Array<{ label: string; value: ReactNode }> = [
      { label: t('col.employee'), value: person(change.employee) },
      { label: t('col.type'), value: leaveTypes.name(change.leave_type_code) },
      { label: t('change.col.change'), value: t(`change.action.${change.kind}`) },
      { label: t('change.leaveBefore'), value: t('takeBack.period', { from: dates.civil(change.start_date), to: dates.civil(change.end_date_before) }) },
      ...(change.end_date_after && change.end_date_after !== change.end_date_before
        ? [{ label: t('change.newLastDay'), value: dates.civil(change.end_date_after) }]
        : []),
      ...(change.return_date ? [{ label: t('change.returnDate'), value: dates.civil(change.return_date) }] : []),
      { label: t('change.col.days'), value: <DaysChange x100={change.days_change_x100} /> },
      { label: t('change.reason'), value: change.reason ?? t('change.noReason') },
    ];
    body = (
      <>
        <dl className="grid grid-cols-1 gap-x-8 gap-y-4 sm:grid-cols-2">
          {items.map(({ label, value }) => (
            <div key={label} className="flex flex-col gap-1">
              <dt className="text-xs font-medium text-muted-foreground">{label}</dt>
              <dd className="text-sm wrap-anywhere">{value}</dd>
            </div>
          ))}
        </dl>
        {change.opened_by_punch ? <p className="mt-4 text-sm text-muted-foreground">{t('change.byPunch')}</p> : null}
        {payMayDiffer && change.status === 'PENDING' ? (
          <InlineMessage tone="warning" className="mt-4">
            {t('change.payMayDiffer.request')}
          </InlineMessage>
        ) : null}
        {change.not_applied && me.state.status === 'ready' ? (
          <InlineMessage tone="warning" className="mt-4">
            {t(`change.notApplied.${change.employee_id === me.state.data.employee_id ? 'mine' : 'hr'}.${change.not_applied}`)}
          </InlineMessage>
        ) : null}
        {change.status === 'PENDING' ? <p className="mt-4 text-sm text-muted-foreground">{t(requestStatus === 'APPROVED' ? 'change.applying' : 'change.untilApproved')}</p> : null}
      </>
    );
  }
  return (
    <section aria-labelledby={headingId} className="mb-6 rounded-card border border-border bg-card p-4 sm:p-6">
      <h2 id={headingId} className="mb-4 text-base font-semibold">
        {t('change.approvalTitle')}
      </h2>
      {body}
    </section>
  );
}
