import { type ReactNode, useId } from 'react';
import { Link } from '@/app/router';
import { LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import type { ApprovalRequest } from '@/modules/approvals/approvalsTypes';
import { usePick } from '@/modules/approvals/approvalsUi';
import { type FactRow, readFacts } from '@/modules/approvals/requestFacts';
import { useMonthLabel } from '@/modules/time/timeUi';
import { PAYROLL_PATHS } from './paths';
import { payrollApi } from './payrollApi';
import { formatHours } from './payrollModel';
import type { PayrollRun } from './payrollTypes';
import type { PaidFigures } from './run/paidFigures';
import { Sar, useLegalEntities } from './payrollUi';
import { CarriedSalaries } from './payments/CarriedSalaries';
import { AllowedByCourt } from './sending/AllowedByCourt';
import { UnpaidRaisesOfRequest } from './unpaidRaises/UnpaidRaises';
import { usePayrollTranslation } from './usePayrollTranslation';
import { useGroupRights } from './groupRights';

/** True for an approvals request that a payroll run created ("send for approval"). */
export function isPayrollApproval(request: { request_type_code: string }): boolean {
  return request.request_type_code === 'payroll_run';
}

/** What the request itself says: it was true at the moment of sending, and every reader of the request has it. */
export function submittedFacts(request: ApprovalRequest) {
  const { rows } = readFacts(request.request_type_code, request.facts);
  const value = <K extends FactRow['value']['kind']>(key: string, kind: K) => {
    const found = rows.find((row) => row.key === key)?.value;
    return found?.kind === kind ? (found as Extract<FactRow['value'], { kind: K }>) : null;
  };
  return {
    entity: value('legal_entity_name_ar', 'name'),
    month: value('month', 'month')?.month ?? null,
    employees: value('employee_count', 'count')?.n ?? null,
    gross: value('gross_total', 'money')?.halalas ?? null,
    deductions: value('deduction_total', 'money')?.halalas ?? null,
    net: value('net_total', 'money')?.halalas ?? null,
    // As sent; null in a request of before T-0288 S2c, whose net is of the whole run.
    leftOut: value('left_out_people', 'count')?.n ?? null,
    paidNet: value('paid_net_total', 'money')?.halalas ?? null,
    /** Raises whose closed months are not paid on purpose (q1140-3). */
    unpaidRaises: value('raises_without_past_count', 'count')?.n ?? null,
    unconfirmedPeople: value('attendance_unconfirmed_people', 'count')?.n ?? null,
    unconfirmedSheets: value('attendance_unconfirmed_sheets', 'count')?.n ?? null,
    unconfirmedOvertime: value('attendance_unconfirmed_overtime_minutes', 'minutes')?.minutes ?? null,
    sheetOutPeople: value('attendance_left_out_people', 'count')?.n ?? null,
    sheetOutDays: value('attendance_left_out_days', 'count')?.n ?? null,
    aboveHalf: value('above_half_count', 'count')?.n ?? null,
    aboveHalfTotal: value('above_half_total', 'money')?.halalas ?? null,
    // Paid with this run and in none of its totals; only when there is something (T-0150 slice 3).
    earlierPeople: value('earlier_salary_people', 'count')?.n ?? null,
    earlierTotal: value('earlier_salary_total', 'money')?.halalas ?? null,
    // Additions to pay by hand outside the run, in none of its totals; only when there are any (T-0280 S3f).
    outsidePeople: value('outside_run_people', 'count')?.n ?? null,
    outsideTotal: value('outside_run_total', 'money')?.halalas ?? null,
    excessPeople: value('outside_run_excess_people', 'count')?.n ?? null,
    excessTotal: value('outside_run_excess', 'money')?.halalas ?? null,
  };
}

type Facts = ReturnType<typeof submittedFacts>;
type Item = { label: string; value: ReactNode; strong?: boolean };
type T = ReturnType<typeof usePayrollTranslation>['t'];

const count = (n: number) => <span className="tabular-nums">{n}</span>;

/** From whom more than half is taken by a court decision. */
export const courtItems = (facts: Facts, t: T): Item[] => [
  ...(facts.aboveHalf ? [{ label: t('allowed.count'), value: count(facts.aboveHalf), strong: true }] : []),
  ...(facts.aboveHalfTotal ? [{ label: t('allowed.total'), value: <Sar halalas={facts.aboveHalfTotal} unit /> }] : []),
];

/** Attendance that this run does not take into the pay: its sheet is not confirmed, or was left out. */
export const attendanceItems = (facts: Facts, t: T): Item[] => [
  ...(facts.unconfirmedPeople ? [{ label: t('approval.unconfirmedPeople'), value: count(facts.unconfirmedPeople), strong: true }] : []),
  ...(facts.unconfirmedSheets ? [{ label: t('approval.unconfirmedSheets'), value: count(facts.unconfirmedSheets) }] : []),
  ...(facts.unconfirmedOvertime ? [{ label: t('approval.unconfirmedOvertime'), value: <bdi dir="ltr">{formatHours(facts.unconfirmedOvertime)}</bdi> }] : []),
  ...(facts.sheetOutPeople ? [{ label: t('approval.sheetOutPeople'), value: count(facts.sheetOutPeople), strong: true }] : []),
  ...(facts.sheetOutDays ? [{ label: t('approval.sheetOutDays'), value: count(facts.sheetOutDays) }] : []),
];

/** Closed months of a raise that stay unpaid on purpose: also for who may not open the run. */
export const raiseItems = (facts: Facts, t: T): Item[] => (facts.unpaidRaises ? [{ label: t('approval.unpaidRaises'), value: count(facts.unpaidRaises), strong: true }] : []);

/** Whom the run pays, as the request says it; null = a request of before, which says it of the whole run only. */
export const paidAsSent = ({ employees, leftOut, paidNet }: Pick<Facts, 'employees' | 'leftOut' | 'paidNet'>): Extract<PaidFigures, { state: 'known' }> | null =>
  employees === null || leftOut === null ? null : { state: 'known', people: employees - leftOut, net: paidNet, leftOut };

/** After the net and apart from it: the approver sees that more money goes out than the net. */
export const besideNetItems = (facts: Facts, t: T): Item[] => [
  ...(facts.earlierPeople ? [{ label: t('approval.earlierPeople'), value: count(facts.earlierPeople) }] : []),
  ...(facts.earlierTotal ? [{ label: t('approval.earlierTotal'), value: <Sar halalas={facts.earlierTotal} unit /> }] : []),
  ...(facts.outsidePeople ? [{ label: t('approval.outsidePeople'), value: count(facts.outsidePeople) }] : []),
  ...(facts.outsideTotal || (facts.outsidePeople && facts.outsideTotal === 0) ? [{ label: t('approval.outsideTotal'), value: <Sar halalas={facts.outsideTotal} unit /> }] : []),
  ...(facts.excessPeople ? [{ label: t('approval.excessPeople'), value: count(facts.excessPeople) }] : []),
  ...(facts.excessTotal ? [{ label: t('approval.excessTotal'), value: <Sar halalas={facts.excessTotal} unit /> }] : []),
];

/** What the run may add to the request: only what is certain to be what was sent. */
type FromRun = Partial<Pick<PayrollRun, 'month' | 'employee_count' | 'gross_total' | 'deduction_total' | 'net_total'>>;

/** False when any figure the request carries differs from the run's. */
function agrees(facts: Facts, run: PayrollRun): boolean {
  const pairs = [
    [facts.month, run.month],
    [facts.employees, run.employee_count],
    [facts.gross, run.gross_total],
    [facts.deductions, run.deduction_total],
    [facts.net, run.net_total],
  ];
  return pairs.every(([sent, now]) => sent === null || sent === now);
}

/**
 * The server calculates only an open run, and every sending makes a new request. So a run that is not
 * open and still belongs to this request has the very figures that were sent. An open one (returned,
 * rejected, cancelled, refused lock) may have been calculated again, even with the same net.
 */
function isAsSent(request: ApprovalRequest, run: PayrollRun): boolean {
  return run.approval_request_id === request.id && (run.status === 'REVIEWED' || run.status === 'APPROVED' || run.status === 'LOCKED');
}

/**
 * Request detail: what the approver of a payroll run decides on — legal entity, month, employees,
 * earnings, deductions, net — and the way to the run (T-0184). All of it is in the request since T-0185;
 * an older one has only month, employees and net, and the run fills in the rest for those who may read it,
 * as long as its figures are certain to be the ones sent.
 */
export function PayrollApprovalDetails({ request }: { request: ApprovalRequest }) {
  const { t } = usePayrollTranslation();
  const headingId = useId();
  const permissions = usePermissions();
  // Which group the run is of is not in the request: the server opens it to a role in that group, and else there is no link.
  const { byRole } = useGroupRights();
  const facts = submittedFacts(request);
  const complete = facts.entity !== null && facts.gross !== null && facts.deductions !== null;
  return (
    <section aria-labelledby={headingId} className="mb-6 rounded-card border border-border bg-card p-4 sm:p-6">
      <h2 id={headingId} className="mb-4 text-base font-semibold">
        {t('approval.title')}
      </h2>
      {request.status === 'RETURNED' ? (
        <InlineMessage tone="warning" className="mb-4">
          {t('approval.returned')}
        </InlineMessage>
      ) : null}
      {request.entity_ref && (permissions.can(PERMISSION.payrollRunRead) || byRole) ? (
        <WithRun runId={request.entity_ref} request={request} facts={facts} complete={complete} />
      ) : (
        <>
          <Figures facts={facts} run={null} entity={null} />
          {complete ? null : (
            <InlineMessage tone="info" className="mt-4">
              {t('approval.noAccess')}
            </InlineMessage>
          )}
        </>
      )}
    </section>
  );
}

function WithRun({ runId, request, facts, complete }: { runId: string; request: ApprovalRequest; facts: Facts; complete: boolean }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const entities = useLegalEntities();
  const { state, reload } = useApiLoad(() => payrollApi.getRun(client, runId), [client, runId]);
  const entity = state.status === 'ready' && entities.list.some(({ id }) => id === state.data.legal_entity_id) ? entities.name(state.data.legal_entity_id) : null;
  if (state.status === 'loading') return <LoadingState lines={3} />;
  if (state.status === 'failed') {
    const hidden = state.failure.kind === 'denied' || state.failure.code === 'NOT_FOUND';
    return (
      <>
        <Figures facts={facts} run={null} entity={null} />
        {hidden && complete ? null : (
        <InlineMessage tone={hidden ? 'info' : 'warning'} role={hidden ? undefined : 'alert'} className="mt-4">
          <p>{t(hidden ? 'approval.noAccess' : 'approval.failed')}</p>
          {hidden ? null : (
            <Button type="button" size="sm" variant="outline" className="mt-2" onClick={reload}>
              {t('approval.retry')}
            </Button>
          )}
        </InlineMessage>
        )}
      </>
    );
  }
  const run = state.data;
  // A run that was rejected, corrected and sent again belongs to a newer request: its numbers are not these.
  const same = run.approval_request_id === request.id && agrees(facts, run);
  const asSent = same && isAsSent(request, run);
  return (
    <>
      <Figures facts={facts} run={asSent ? run : { month: run.month }} entity={entity} />
      {same ? null : (
        <InlineMessage tone="warning" className="mt-4">
          {t('approval.changed')}
        </InlineMessage>
      )}
      {same && !asSent && !complete ? (
        <InlineMessage tone="info" className="mt-4">
          {t('approval.notInRequest')}
        </InlineMessage>
      ) : null}
      {asSent ? <CourtNames runId={run.id} wanted={!!facts.aboveHalf} /> : null}
      {/* Who they are, for whoever may read the run: the request only counts them. */}
      {asSent && facts.earlierPeople ? <CarriedSalaries run={run} readOnly className="mt-4" /> : null}
      {asSent ? <UnpaidRaisesOfRequest run={run} /> : null}
      {asSent && run.warning_count > 0 ? (
        <InlineMessage tone="warning" className="mt-4">
          {t('run.keptWarnings', { count: run.warning_count })}
        </InlineMessage>
      ) : null}
      <p className="mt-4 text-sm">
        <Link
          href={PAYROLL_PATHS.run(run.id)}
          className="inline-flex min-h-11 items-center text-primary underline-offset-4 hover:underline sm:min-h-0"
        >
          {t('approval.open')}
        </Link>
      </p>
    </>
  );
}

/** Who they are: the request only counts them. */
export function CourtNames({ runId, wanted }: { runId: string; wanted: boolean }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const { state, reload } = useApiLoad(() => payrollApi.sendingStops(client, runId), [client, runId]);
  if (state.status === 'ready') return <AllowedByCourt items={state.data.allowed_by_court ?? []} />;
  if (state.status === 'loading' || !wanted) return null;
  return (
    <InlineMessage tone="warning" role="alert" className="mt-4">
      <p>{t('allowed.failed')}</p>
      <Button type="button" size="sm" variant="outline" className="mt-2" onClick={reload}>
        {t('approval.retry')}
      </Button>
    </InlineMessage>
  );
}

function Figures({ facts, run, entity: fromRun }: { facts: Facts; run: FromRun | null; entity: string | null }) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const entity = facts.entity ? pick(facts.entity.ar, facts.entity.en) : fromRun;
  const gross = facts.gross ?? run?.gross_total ?? null;
  const deductions = facts.deductions ?? run?.deduction_total ?? null;
  const monthLabel = useMonthLabel();
  const month = facts.month ?? run?.month ?? null;
  const employees = facts.employees ?? run?.employee_count ?? null;
  const net = facts.net ?? run?.net_total ?? null;
  const paid = paidAsSent(facts);
  // The earnings and the deductions are known for the whole run only.
  const about = paid ? (paid.leftOut > 0 && (gross !== null || deductions !== null) ? 'approval.wholeSums' : null) : net !== null ? 'approval.wholeNet' : null;
  const items: Item[] = [
    ...(entity ? [{ label: t('col.entity'), value: entity }] : []),
    ...(month ? [{ label: t('col.month'), value: monthLabel(month) }] : []),
    ...(paid ? [{ label: t('runPage.paid.people'), value: count(paid.people) }, { label: t('runPage.paid.leftOut'), value: count(paid.leftOut), strong: paid.leftOut > 0 }] : employees !== null ? [{ label: t('totals.employees'), value: <span className="tabular-nums">{employees}</span> }] : []),
    ...(gross !== null ? [{ label: t('totals.gross'), value: <Sar halalas={gross} unit /> }] : []),
    ...(deductions !== null ? [{ label: t('totals.deductions'), value: <Sar halalas={deductions} unit /> }] : []),
    ...courtItems(facts, t),
    ...(paid ? (paid.net === null ? [] : [{ label: t('totals.net'), value: <Sar halalas={paid.net} unit />, strong: true }]) : net !== null ? [{ label: t('approval.netWhole'), value: <Sar halalas={net} unit />, strong: true }] : []),
    ...attendanceItems(facts, t),
    ...raiseItems(facts, t),
    ...besideNetItems(facts, t),
  ];
  return (
    <>
      <dl className="grid grid-cols-1 gap-x-8 gap-y-4 sm:grid-cols-2 lg:grid-cols-3">
        {items.map(({ label, value, strong }) => (
          <div key={label} className="flex flex-col gap-1">
            <dt className="text-xs font-medium text-muted-foreground">{label}</dt>
            <dd className={strong ? 'text-lg font-semibold' : 'text-sm'}>{value}</dd>
          </div>
        ))}
      </dl>
      {about ? <p className="mt-4 text-sm text-muted-foreground">{t(about)}</p> : null}
    </>
  );
}
