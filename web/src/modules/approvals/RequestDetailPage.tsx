import { ArrowRightIcon, CheckIcon, CircleDotIcon, CircleIcon, CircleMinusIcon } from 'lucide-react';
import { type ReactNode, useId, useState } from 'react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, ErrorState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { cn } from '@/lib/utils';
import { LeaveChangeApprovalDetails } from '@/modules/leave/LeaveChanges';
import { isLeaveChangeApproval, leaveIdOf, payMayDifferOf } from '@/modules/leave/leaveChangeModel';
import { LeaveApprovalDetails, isLeaveApproval } from '@/modules/leave/LeaveApprovalDetails';
import { CorrectionApprovalDetails, isCorrectionApproval } from '@/modules/time/CorrectionApprovalDetails';
import { OvertimeRequestApprovalDetails, isOvertimeRequestApproval } from '@/modules/time/OvertimeRequestApprovalDetails';
import { ShortAbsenceApprovalDetails, isShortAbsenceApproval } from '@/modules/time/ShortAbsenceApprovalDetails';
import { TicketApprovalDetails } from '@/modules/tickets/TicketApprovalDetails';
import { TICKET_TYPE_CODE } from '@/modules/tickets/ticketTypes';
import { TripApprovalDetails } from '@/modules/trips/TripApprovalDetails';
import { TRIP_TYPE_CODE } from '@/modules/trips/tripTypes';
import { RequestTasks } from '@/modules/tasks/RequestTasks';
import { UpcomingTasks } from '@/modules/tasks/company/UpcomingTasks';
import { ReportApprovalDetails } from '@/modules/discipline/ReportApprovalDetails';
import { PayrollApprovalDetails, isPayrollApproval } from '@/modules/payroll/PayrollApprovalDetails';
import { listOfOpened } from './allRequests';
import { AwayApprover } from './AwayApprover';
import { shortRef } from './approvalsForms';
import { approvalsApi } from './approvalsApi';
import type { ApprovalRequest, Decision, RequestDetail, StepSpec } from './approvalsTypes';
import {
  Notice,
  NotSet,
  OverdueBadge,
  StatusBadge,
  isOverdue,
  useMemberLabel,
  usePersonLabel,
  usePick,
  useRoleName,
  useRoleNamesFor,
  useStepActorLabel,
} from './approvalsUi';
import { ApproveRefused } from './ApproveRefused';
import { APPROVALS_PATHS } from './paths';
import { AnswersSection } from './designer/AnswersSection';
import { PrintRequest } from './PrintRequest';
import { RemindControl, type ReminderState } from './RemindControl';
import { CancelDialog, DecisionDialog, ResubmitDialog } from './RequestDialogs';
import { useIsAboutMe } from './forWhom';
import { isBuiltInType } from './requestFacts';
import { factsSource, hasSomethingToEdit } from './resubmitFacts';
import { RequestFactsList } from './requestFactsUi';
import { StepRecord, linesOfStep, useHistoryLine } from './stepRecord';
import { useApprovalsTranslation } from './useApprovalsTranslation';

type Dialog = { kind: 'decide'; decision: Decision } | { kind: 'cancel' } | { kind: 'resubmit' } | null;

function Section({ title, children, className }: { title: string; children: ReactNode; className?: string }) {
  const id = useId();
  return (
    <section aria-labelledby={id} className={cn('rounded-card border border-border bg-card p-4 sm:p-6', className)}>
      <h2 id={id} className="mb-4 text-base font-semibold">
        {title}
      </h2>
      {children}
    </section>
  );
}

/** The leave itself was taken back while its change waited: the server closes the request, nobody decides it any more (T-0290). */
const closedWithLeave = ({ request, history }: RequestDetail) => request.status === 'CANCELLED' && history.some(({ event, reason }) => event === 'CANCEL' && reason === 'leave_taken_back');

/** `/requests/<id>` — one request for its requester, approvers and HR: details, path, history, actions. */
export function RequestDetailPage({ id }: { id: string }) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const pick = usePick();
  const person = usePersonLabel();
  const { state, reload, setData } = useApiLoad(() => approvalsApi.getRequest(client, id), [client, id]);
  // Opened from the list of all requests: the way back keeps its filters (T-0206).
  const [fromAll] = useState(() => listOfOpened(id));
  const types = useApiLoad(() => approvalsApi.listRequestTypes(client), [client]);
  const [dialog, setDialog] = useState<Dialog>(null);
  const [notice, setNotice] = useState<string | null>(null);

  if (state.status === 'loading') return <LoadingState lines={8} />;
  if (state.status === 'failed') {
    // Not found and not allowed look the same (do not reveal whether the request exists).
    if (state.failure.code === 'NOT_FOUND' || state.failure.kind === 'denied') {
      return <ErrorState code="NOT_FOUND" title={t('detail.notFound')} />;
    }
    return <ApiFailureState failure={state.failure} onRetry={reload} />;
  }

  const { request } = state.data;
  const isTrip = request.request_type_code === TRIP_TYPE_CODE;
  const isTicket = request.request_type_code === TICKET_TYPE_CODE;
  const number = shortRef(request.id);
  const type = types.state.status === 'ready' ? types.state.data.items.find((c) => c.id === request.request_type_id) : undefined;
  const typeName = type ? pick(type.name_ar, type.name_en) : t('detail.otherType');
  const total = state.data.steps.length;

  const away = state.data.can_act_for ? <AwayApprover detail={state.data} onDone={done} onStale={reload} /> : null;

  // The request has moved on and the person was told: the page shows its present state.
  function stale() {
    setDialog(null);
    setNotice(null);
    reload();
  }

  // The button is gone at once; the line in the record comes with the request as it stands now. A refusal that says it
  // waits no more keeps its message and its «refresh».
  function reminded(before: RequestDetail, next: ReminderState) {
    setData({ ...before, ...next });
    if (next.last_reminded_at === before.last_reminded_at) return;
    void callApi(() => approvalsApi.getRequest(client, id)).then((outcome) => {
      if (outcome.ok) setData(outcome.data);
    });
  }

  function done(text: string) {
    setDialog(null);
    setNotice(text);
    reload();
  }

  return (
    <>
      <Link href={fromAll ?? APPROVALS_PATHS.myRequests} className="mb-2 inline-flex items-center gap-1 text-sm text-primary underline-offset-4 hover:underline">
        <ArrowRightIcon className="size-4 ltr:rotate-180" aria-hidden="true" />
        {t(fromAll ? 'detail.backToAll' : 'detail.back')}
      </Link>
      <PageHeader
        title={`${typeName} · ${number}`}
        subtitle={
          request.status === 'IN_APPROVAL' && request.current_step
            ? t('detail.statusLine', { current: request.current_step, total })
            : undefined
        }
        actions={
          <>
            <StatusBadge status={request.status} takenBack={request.taken_back_at} />
            <PrintRequest id={request.id} />
          </>
        }
      />
      <Notice text={notice} />
      {closedWithLeave(state.data) ? <InlineMessage tone="info" className="mb-4">{t('detail.leaveTakenBack')}</InlineMessage> : null}
      {isLeaveApproval(request) && request.entity_ref ? <LeaveApprovalDetails leaveRequestId={request.entity_ref} employee={request.subject} /> : null}
      {isLeaveChangeApproval(request) ? (
        <LeaveChangeApprovalDetails
          requestId={request.id}
          leaveId={leaveIdOf(request.facts)}
          requestStatus={request.status}
          payMayDiffer={payMayDifferOf(request.facts)}
          fallback={<RequestFactsList request={request} withheld={state.data.facts_withheld === true} />}
        />
      ) : null}
      {isCorrectionApproval(request) && request.entity_ref ? (
        <CorrectionApprovalDetails
          correctionId={request.entity_ref}
          employeeName={request.subject ? person(request.subject) : t('fact.noName')}
        />
      ) : null}
      {isShortAbsenceApproval(request) ? (
        <ShortAbsenceApprovalDetails request={request} employeeName={request.subject ? person(request.subject) : t('fact.noName')} />
      ) : null}
      {isOvertimeRequestApproval(request) ? (
        <OvertimeRequestApprovalDetails request={request} employeeName={request.subject ? person(request.subject) : t('fact.noName')} />
      ) : null}
      {isTrip ? <TripApprovalDetails request={request} employeeName={request.subject ? person(request.subject) : t('fact.noName')} /> : null}
      {isTicket ? <TicketApprovalDetails request={request} employeeName={request.subject ? person(request.subject) : t('fact.noName')} /> : null}
      {isPayrollApproval(request) ? <PayrollApprovalDetails request={request} /> : null}
      {request.request_type_code === 'violation_report' && request.entity_ref ? <ReportApprovalDetails request={request} /> : null}
      <AnswersSection
        fields={state.data.form_fields}
        answers={state.data.answers as Record<string, unknown> | null}
        version={state.data.form_version}
        requestId={request.id}
      />
      <div className="grid grid-cols-1 gap-6 lg:grid-cols-2">
        <DetailsSection
          request={request}
          typeName={typeName}
          withheld={state.data.facts_withheld === true}
          // A form's answers are shown above and its facts are copies of them; the payroll run, the short absence, the
          // overtime request, the business trip, the flight tickets and the reported violation have their own cards.
          showFacts={
            !isPayrollApproval(request) &&
            !isShortAbsenceApproval(request) &&
            !isLeaveChangeApproval(request) &&
            !isOvertimeRequestApproval(request) &&
            request.request_type_code !== 'violation_report' &&
            !isTrip &&
            !isTicket &&
            (isBuiltInType(request.request_type_code) || state.data.form_fields.length === 0)
          }
        />
        <PathSection detail={state.data} onReminder={(next) => reminded(state.data, next)} onStale={stale} />
      </div>
      {request.status === 'IN_APPROVAL' ? <UpcomingTasks request={request} /> : null}
      {(request.status === 'APPROVED' || request.status === 'CANCELLED') && types.state.status !== 'loading' ? (
        <RequestTasks request={request} module={type?.module ?? null} />
      ) : null}
      {/* Beside the step it is about; but after the buttons of a decision that is the reader's own. */}
      {away && !state.data.can_decide ? away : null}
      <HistorySection detail={state.data} className="mt-6" />
      <Actions detail={state.data} canEdit={hasSomethingToEdit(request, type)} onDialog={setDialog} />
      {state.data.can_decide ? away : null}
      {dialog?.kind === 'decide' ? (
        <DecisionDialog
          request={request}
          decision={dialog.decision}
          label={number}
          onClose={() => setDialog(null)}
          onStale={stale}
          onDecided={() => done(t(`decide.decided_${dialog.decision}`))}
        />
      ) : null}
      {dialog?.kind === 'cancel' ? (
        <CancelDialog request={request} onStale={stale} onClose={() => setDialog(null)} onCancelled={() => done(t('detail.cancelled'))} />
      ) : null}
      {dialog?.kind === 'resubmit' ? (
        <ResubmitDialog
          request={request}
          facts={factsSource(type, state.data.form_fields.length > 0, types.state.status === 'loading')}
          mayCancel={state.data.can_cancel === true}
          onRetryType={types.reload}
          formFields={state.data.form_fields}
          answers={state.data.answers as Record<string, unknown> | null}
          onClose={() => setDialog(null)}
          onStale={stale}
          onResubmitted={() => done(t('detail.resubmitted'))}
        />
      ) : null}
    </>
  );
}

function DetailsSection({
  request,
  typeName,
  showFacts,
  withheld,
}: {
  request: ApprovalRequest;
  typeName: string;
  showFacts: boolean;
  /** Amounts were left out for this reader. */
  withheld: boolean;
}) {
  const { t } = useApprovalsTranslation();
  const dates = useDateFormatters();
  const member = useMemberLabel();
  const items = [
    { label: t('detail.type'), value: typeName },
    { label: t('detail.requester'), value: member(request.requester_membership_id, request.requester) },
    ...(request.subject_ref !== request.requester_membership_id
      ? [{ label: t('detail.subject'), value: member(request.subject_ref, request.subject) }]
      : []),
    { label: t('detail.submittedAt'), value: dates.instant(request.submitted_at) },
    { label: t('detail.decidedAt'), value: request.decided_at ? dates.instant(request.decided_at) : null },
    { label: t('detail.round'), value: request.round },
  ];
  return (
    <Section title={t('detail.details')}>
      <dl className="grid grid-cols-1 gap-x-8 gap-y-4 sm:grid-cols-2">
        {items.map(({ label, value }) => (
          <div key={label} className="flex flex-col gap-1">
            <dt className="text-xs font-medium text-muted-foreground">{label}</dt>
            <dd className="text-sm">{value ?? <NotSet />}</dd>
          </div>
        ))}
      </dl>
      {showFacts ? (
        <>
          <h3 className="mt-6 mb-2 text-sm font-semibold">{t('detail.facts')}</h3>
          <RequestFactsList request={request} withheld={withheld} />
        </>
      ) : null}
    </Section>
  );
}

function PathSection({
  detail,
  onReminder,
  onStale,
}: {
  detail: RequestDetail;
  onReminder: (next: ReminderState) => void;
  onStale: () => void;
}) {
  const { t } = useApprovalsTranslation();
  const dates = useDateFormatters();
  const member = useMemberLabel();
  const { request, steps } = detail;
  const roles = useRoleNamesFor([request.assignee_role_code, ...steps.map((step) => step.role_code)]);
  const actor = useStepActorLabel(roles);
  const roleName = useRoleName(roles);
  const line = useHistoryLine(detail);
  // Passed over in this round: nobody decided the step, so it must not look approved.
  const skipped = new Set(detail.history.filter((entry) => entry.event === 'SKIP' && entry.round === request.round).map((entry) => entry.step));
  const stateOf = (n: number): 'done' | 'skipped' | 'current' | 'upcoming' | 'none' => {
    if (skipped.has(n)) return 'skipped';
    if (request.status === 'APPROVED') return 'done';
    if (request.current_step && n < request.current_step) return 'done';
    if (request.status === 'IN_APPROVAL' && n === request.current_step) return 'current';
    return request.status === 'IN_APPROVAL' ? 'upcoming' : 'none';
  };
  return (
    <Section title={t('detail.chain')}>
      <ol className="flex flex-col gap-4">
        {steps.map((step: StepSpec, index) => {
          const n = index + 1;
          const s = stateOf(n);
          const lines = linesOfStep(detail, n);
          const Icon = s === 'done' ? CheckIcon : s === 'skipped' ? CircleMinusIcon : s === 'current' ? CircleDotIcon : CircleIcon;
          const assignee =
            s === 'current'
              ? request.assignee_membership_id
                ? member(request.assignee_membership_id, request.assignee)
                : roleName(request.assignee_role_code)
              : null;
          return (
            <li key={n} aria-current={s === 'current' ? 'step' : undefined} className="flex gap-3">
              <Icon
                className={cn('mt-0.5 size-5 shrink-0', s === 'done' ? 'text-success-fg' : s === 'current' ? 'text-primary' : 'text-muted-foreground')}
                aria-hidden="true"
              />
              <div className="flex min-w-0 flex-col gap-1">
                <p className="text-sm font-medium">
                  {t('detail.stepLabel', { n })} — {actor(step)}
                  {s !== 'none' ? (
                    <span className="text-muted-foreground">
                      {' · '}
                      {s === 'done' ? t('detail.stepDone') : s === 'skipped' ? t('detail.stepSkipped') : s === 'current' ? t('detail.stepWaiting') : t('detail.stepUpcoming')}
                    </span>
                  ) : null}
                </p>
                <p className="text-xs text-muted-foreground">
                  {step.sla_days > 0 ? t('detail.stepSla', { count: step.sla_days }) : t('detail.stepNoSla')}
                </p>
                {s === 'current' ? (
                  <div className="flex flex-wrap items-center gap-2 text-xs">
                    {assignee ? <span>{t('detail.assignedTo', { actor: assignee })}</span> : null}
                    {request.step_due_at ? <span>{t('detail.stepDue', { date: dates.instant(request.step_due_at) })}</span> : null}
                    {isOverdue(request.step_due_at) ? <OverdueBadge /> : null}
                  </div>
                ) : null}
                <StepRecord lines={lines} line={line} />
                {s === 'current' ? (
                  <RemindControl
                    id={request.id}
                    who={assignee ?? ''}
                    reminder={detail}
                    lastShown={lines.some((entry) => entry.event === 'REMIND')}
                    onChange={onReminder}
                    onStale={onStale}
                  />
                ) : null}
              </div>
            </li>
          );
        })}
      </ol>
    </Section>
  );
}

function HistorySection({ detail, className }: { detail: RequestDetail; className?: string }) {
  const { t } = useApprovalsTranslation();
  const dates = useDateFormatters();
  const line = useHistoryLine(detail);
  // Newest first (the API gives oldest first).
  const rows = [...detail.history].reverse();
  return (
    <Section title={t('detail.history')} className={className}>
      <ol className="flex flex-col divide-y divide-border">
        {rows.map((entry) => (
          <li key={entry.id} className="flex flex-col gap-1 py-3 first:pt-0 last:pb-0 sm:flex-row sm:gap-4">
            <time dateTime={entry.occurred_at} className="shrink-0 text-xs text-muted-foreground sm:w-48">
              {dates.instant(entry.occurred_at)}
            </time>
            <div className="flex min-w-0 flex-col gap-1 text-sm">
              <p>{line(entry)}</p>
              <p className="text-xs text-muted-foreground">
                {entry.step ? `${t('history.step', { n: entry.step })} · ` : ''}
                {t('history.round', { n: entry.round })}
              </p>
              {entry.comment ? <blockquote className="border-s-2 border-border ps-3 text-sm">{entry.comment}</blockquote> : null}
            </div>
          </li>
        ))}
      </ol>
    </Section>
  );
}

/** What the reader may do now: what the server says in the answer (T-0236 slice 6 A3), no rule of its own. */
function Actions({
  detail,
  canEdit,
  onDialog,
}: {
  detail: RequestDetail;
  /** Something can be changed before sending again (T-0186). */
  canEdit: boolean;
  onDialog: (dialog: Dialog) => void;
}) {
  const { t } = useApprovalsTranslation();
  const { request } = detail;
  const aboutMe = useIsAboutMe(request);
  return (
    <div className="mt-6 flex flex-wrap items-center gap-2 empty:hidden">
      {detail.can_decide && !detail.can_approve && request.approve_refusal ? (
        <div className="basis-full">
          <ApproveRefused request={request} mayReturn={detail.can_return === true} />
        </div>
      ) : null}
      {aboutMe && request.status === 'IN_APPROVAL' ? <p className="text-sm text-muted-foreground">{t('detail.aboutYou')}</p> : null}
      {detail.can_decide || detail.can_return ? (
        <div role="group" aria-label={t('detail.yourDecision')} className="flex flex-wrap gap-2">
          {detail.can_approve ? (
            <Button type="button" onClick={() => onDialog({ kind: 'decide', decision: 'APPROVE' })}>
              {t('decide.approve')}
            </Button>
          ) : null}
          {detail.can_return ? (
            <Button type="button" variant="outline" onClick={() => onDialog({ kind: 'decide', decision: 'RETURN' })}>
              {t('decide.return')}
            </Button>
          ) : null}
          {detail.can_decide ? (
            <Button type="button" variant="destructive" onClick={() => onDialog({ kind: 'decide', decision: 'REJECT' })}>
              {t('decide.reject')}
            </Button>
          ) : null}
        </div>
      ) : null}
      {detail.can_resubmit ? (
        <Button type="button" onClick={() => onDialog({ kind: 'resubmit' })}>
          {t(canEdit ? 'requests.resubmit' : 'resubmit.action')}
        </Button>
      ) : null}
      {detail.can_cancel ? (
        <Button type="button" variant="outline" onClick={() => onDialog({ kind: 'cancel' })}>
          {t('detail.cancel')}
        </Button>
      ) : null}
    </div>
  );
}
