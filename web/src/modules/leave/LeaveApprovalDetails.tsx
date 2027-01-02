import { createContext, type ReactNode, useContext, useId, useState } from 'react';
import { LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import type { EmployeeRef } from '@/modules/approvals/approvalsTypes';
import { Notice, NotSet, usePersonLabel, usePick } from '@/modules/approvals/approvalsUi';
import { peopleApi } from '@/modules/people/peopleApi';
import { useMyEmployee } from '@/modules/time/timeUi';
import { CancelLeaveDialog, useMayCancelLeave } from './CancelLeaveDialog';
import { ChangesOfLeave, LeaveChangeButtons, LeaveChangeState, useLeaveChange } from './LeaveChanges';
import { useHalfDayText } from './HalfDayUi';
import { LeavePaperCell } from './LeavePapers';
import { requestX100 } from './halfDayModel';
import { dayWords, eventKind, formatDaysX100, isMaskedLeave, leaveFacts, leaveTypeLabel, payPercent } from './leaveModel';
import { leaveApi } from './leaveApi';
import { LEAVE_APPROVAL_TYPE_CODE, type LeaveRequest } from './leaveTypes';
import { CancellationNote, LeaveStatusBadge, useLeaveTypes } from './leaveUi';
import { useLeaveTranslation } from './useLeaveTranslation';

/** True for an approvals request that a leave request created. */
export function isLeaveApproval(request: { request_type_code: string }): boolean {
  return request.request_type_code === LEAVE_APPROVAL_TYPE_CODE;
}

/** Null outside a `LeaveTypeNamesProvider`: the line then knows only the masked code's word (T-0247). */
const LeaveTypeNames = createContext<((code: string) => string) | null>(null);

/** Loads the leave type names once for a list (render it only when the list holds leave requests). */
export function LeaveTypeNamesProvider({ children }: { children: ReactNode }) {
  const { name } = useLeaveTypes();
  return <LeaveTypeNames.Provider value={name}>{children}</LeaveTypeNames.Provider>;
}

/** Inbox line under a leave request: "Annual leave · 5 days" (from the request's facts). */
export function LeaveFactsLine({ facts }: { facts: unknown }) {
  const { t } = useLeaveTranslation();
  const names = useContext(LeaveTypeNames);
  const name = names ?? ((code: string) => leaveTypeLabel(code, [], (ar) => ar, t('common.privateType')));
  const { leaveTypeCode, days, dayPart } = leaveFacts(facts);
  if (!leaveTypeCode) return null;
  return (
    <span className="block text-xs font-normal text-muted-foreground">
      {name(leaveTypeCode)}
      {dayPart ? ` · ${t('half.fact', { part: t(`half.part.${dayPart}`) })}` : days !== null ? ` · ${t('common.days', { ...dayWords(days) })}` : ''}
    </span>
  );
}

/**
 * The employee's name: from the approvals request when it carries him (T-0140, every reader of the
 * request), else from the employee record when the reader may see it (else "—").
 */
function EmployeeName({ id, known }: { id: string; known?: EmployeeRef | null }) {
  const person = usePersonLabel();
  if (known) return <>{person(known)}</>;
  return <EmployeeRecordName id={id} />;
}

function EmployeeRecordName({ id }: { id: string }) {
  const client = useApiClient();
  const pick = usePick();
  const { state } = useApiLoad(() => peopleApi.getEmployee(client, id), [client, id]);
  if (state.status !== 'ready') return <NotSet />;
  return <>{pick(state.data.full_name_ar, state.data.full_name_en)}</>;
}

/**
 * Request detail: the leave behind an approvals request — employee, type, dates in both calendars,
 * counted days, pay, note. Shown to the requester, the approvers and HR. HR can take an approved one back
 * here (T-0221); the approval itself stays approved, so the note says what became of the leave.
 */
export function LeaveApprovalDetails({ leaveRequestId, employee }: { leaveRequestId: string; employee?: EmployeeRef | null }) {
  const { t } = useLeaveTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const leaveTypes = useLeaveTypes();
  const headingId = useId();
  const person = usePersonLabel();
  const mayCancel = useMayCancelLeave();
  const me = useMyEmployee();
  // Until the server says who the reader is, no change is offered: his own leave and somebody else's have other rules.
  const myId = me.state.status === 'ready' ? (me.state.data.employee_id ?? null) : undefined;
  const halfText = useHalfDayText();
  const [cancelling, setCancelling] = useState<LeaveRequest | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const { state, reload, setData } = useApiLoad(() => leaveApi.getRequest(client, leaveRequestId), [client, leaveRequestId]);
  const [changesSent, setChangesSent] = useState(0);
  const change = useLeaveChange({
    typeName: leaveTypes.name,
    onSent: (message) => {
      setNotice(message);
      setChangesSent((n) => n + 1);
      reload();
    },
    onStale: reload,
  });

  let body: ReactNode;
  if (state.status === 'loading') body = <LoadingState lines={3} />;
  else if (state.status === 'failed') body = <InlineMessage tone="warning">{t('approval.unavailable')}</InlineMessage>;
  else {
    const request = state.data;
    const name = <EmployeeName id={request.employee_id} known={employee} />;
    const pay = request.pay_breakdown
      // A half day keeps `days` 1 (the counted date) in its pay line too: said as what it takes, half a day.
      .map((tier) =>
        t('approval.payTier', {
          days: t('common.days', { ...dayWords(request.half_day ? formatDaysX100(requestX100(request)) : tier.days) }),
          pay: payPercent(tier.pay_bp),
        }),
      )
      .join(' · ');
    const items: Array<{ label: string; value: ReactNode }> = [
      { label: t('col.employee'), value: name },
      { label: t('col.type'), value: leaveTypes.name(request.leave_type_code) },
      // A masked request (T-0247) carries no event date and opens nothing of its type.
      ...(request.event_date && !isMaskedLeave(request)
        ? [{ label: t(`request.event.${eventKind(request.leave_type_code)}`), value: dates.civil(request.event_date) }]
        : []),
      { label: t('col.from'), value: dates.civil(request.start_date) },
      { label: t('col.to'), value: dates.civil(request.end_date) },
      { label: t('col.days'), value: t('common.days', { ...dayWords(formatDaysX100(requestX100(request))) }) },
      ...(request.half_day ? [{ label: t('half.label'), value: halfText(request.half_day) }] : []),
      { label: t('approval.pay'), value: pay || null },
      { label: t('col.status'), value: <><LeaveStatusBadge status={request.status} /><LeaveChangeState request={request} /></> },
      { label: t('request.field.note'), value: request.note },
    ];
    body = (
      <>
        {request.cancellation ? (
          <InlineMessage tone="warning" className="mb-4">
            <CancellationNote cancellation={request.cancellation} />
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
        <div className="mt-4 empty:hidden">
          <LeavePaperCell
            request={request}
            name={t('paper.of', { type: leaveTypes.name(request.leave_type_code), from: dates.civil(request.start_date) })}
            me={me.state.status === 'ready' ? me.state.data.employee_id : null}
            onChanged={setData}
          />
        </div>
        {myId === undefined ? null : (
          <LeaveChangeButtons
            request={request}
            name={t('paper.of', { type: leaveTypes.name(request.leave_type_code), from: dates.civil(request.start_date) })}
            onOpen={(kind) =>
              change.open({
                leave: request,
                kind,
                own: myId === request.employee_id,
                employeeId: request.employee_id,
                employeeName: employee ? person(employee) : undefined,
              })
            }
          />
        )}
        {mayCancel(request) ? (
          <Button type="button" variant="outline" className="mt-4" onClick={() => setCancelling(request)}>
            {t('takeBack.action')}
          </Button>
        ) : null}
        {request.status === 'APPROVED' || request.status === 'CANCELLED' ? (
          <ChangesOfLeave leaveId={request.id} typeName={leaveTypes.name} version={changesSent} />
        ) : null}
      </>
    );
  }

  return (
    <section aria-labelledby={headingId} className="mb-6 rounded-card border border-border bg-card p-4 sm:p-6">
      <h2 id={headingId} className="mb-4 text-base font-semibold">
        {t('approval.title')}
      </h2>
      <Notice text={notice} />
      {body}
      {change.dialog}
      {cancelling ? (
        <CancelLeaveDialog
          request={cancelling}
          employeeName={employee ? person(employee) : undefined}
          leaveTypes={leaveTypes}
          onClose={(stale) => {
            setCancelling(null);
            if (stale) reload();
          }}
          onCancelled={(message) => {
            setCancelling(null);
            setNotice(message);
            reload();
          }}
        />
      ) : null}
    </section>
  );
}
