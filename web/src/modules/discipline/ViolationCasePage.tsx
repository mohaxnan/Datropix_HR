import { ArrowRightIcon, ChevronDownIcon, EyeIcon, EyeOffIcon, PrinterIcon, SearchXIcon } from 'lucide-react';
import { type ReactNode, useRef, useState } from 'react';
import { Link, useLocationSearch, usePathname } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { Ltr } from '@/modules/approvals/approvalsUi';
import { NotFoundPage } from '@/modules/home/NotFoundPage';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { formatSar } from '@/modules/payroll/payrollModel';
import { useEmployeeDirectory } from '@/modules/time/timeUi';
import { AnswerObjectionDialog, CancelViolationDialog } from './CaseDialogs';
import { type Stage, caseStage, decisionDueOn, moneyState } from './caseModel';
import { CaseStepper, CaseTimeline, Countdown, MoneyChip, OverdueChip, StageBadge } from './caseUi';
import { disciplineApi } from './disciplineApi';
import { isDismissal, takesMoney } from './disciplineModel';
import type { Objection, Violation, ViolationTimeline } from './disciplineTypes';
import { Money, WarningsList, useOccurrenceLabel, usePenaltyLabel, useTypeName } from './disciplineUi';
import { DISCIPLINE_PATHS, readViolationPath } from './paths';
import { useDisciplineTranslation } from './useDisciplineTranslation';

/** `/discipline/violations/<id>` reads the id from the path. */
export function ViolationRoutePage() {
  const id = readViolationPath(usePathname());
  return id ? <ViolationPage id={id} /> : <NotFoundPage />;
}

function Back() {
  const { t } = useDisciplineTranslation();
  return (
    <Link href={DISCIPLINE_PATHS.violations} className="mb-4 inline-flex items-center gap-1 text-sm text-primary underline-offset-4 hover:underline print:hidden">
      <ArrowRightIcon className="size-4 ltr:rotate-180" aria-hidden="true" />
      {t('detail.back')}
    </Link>
  );
}

/** A titled card section of the case page. */
function Section({ id, title, children, aside }: { id: string; title: ReactNode; children: ReactNode; aside?: ReactNode }) {
  return (
    <section id={id} aria-labelledby={`${id}-title`} className="scroll-mt-20 rounded-card border border-border bg-card p-4">
      <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
        <h2 id={`${id}-title`} className="text-sm font-semibold">
          {title}
        </h2>
        {aside}
      </div>
      {children}
    </section>
  );
}

function Facts({ rows }: { rows: Array<[string, ReactNode]> }) {
  return (
    <dl className="grid grid-cols-1 gap-x-4 gap-y-1 text-sm sm:grid-cols-2">
      {rows.map(([label, value]) => (
        <div key={label} className="contents">
          <dt className="text-muted-foreground">{label}</dt>
          <dd className="min-w-0 break-words">{value}</dd>
        </div>
      ))}
    </dl>
  );
}

/**
 * One case (spec 09 §3): stepper, stage + legal clock, facts, penalty and money, investigation record
 * (hidden until shown), the employee's statement, the objection and the timeline. Actions by stage: open the
 * approval request (S1/S2), answer the objection (S4), cancel (S1/S2), print the notice form.
 */
export function ViolationPage({ id }: { id: string }) {
  const { t } = useDisciplineTranslation();
  const client = useApiClient();
  const { state, reload } = useApiLoad(() => disciplineApi.get(client, id), [client, id]);
  const timeline = useApiLoad(() => disciplineApi.timeline(client, id), [client, id]);
  const isNew = new URLSearchParams(useLocationSearch()).get('new') === '1';
  const reloadAll = () => {
    reload();
    timeline.reload();
  };

  // A reload after an action keeps the page (and its message) on screen instead of the skeleton.
  const last = useRef<Violation | null>(null);
  if (state.status === 'ready') last.current = state.data;
  if (state.status === 'loading' && last.current) return <CaseView violation={last.current} timeline={timeline} isNew={isNew} onChanged={reloadAll} />;
  if (state.status === 'loading') return <CaseSkeleton />;
  if (state.status === 'failed') {
    return (
      <>
        <Back />
        {state.failure.code === 'NOT_FOUND' ? (
          <EmptyState icon={SearchXIcon} title={t('detail.notFoundTitle')} description={t('detail.notFound')} />
        ) : (
          <ApiFailureState failure={state.failure} onRetry={reload} />
        )}
      </>
    );
  }
  return <CaseView violation={state.data} timeline={timeline} isNew={isNew} onChanged={reloadAll} />;
}

/** Loading: the two-column shape of the page. */
function CaseSkeleton() {
  return (
    <div className="grid gap-4 md:grid-cols-2">
      <LoadingState lines={5} />
      <LoadingState lines={5} />
    </div>
  );
}

function CaseView({
  violation: v,
  timeline,
  isNew,
  onChanged,
}: {
  violation: Violation;
  timeline: ReturnType<typeof useApiLoad<ViolationTimeline>>;
  isNew: boolean;
  onChanged: () => void;
}) {
  const { t } = useDisciplineTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const dates = useDateFormatters();
  const today = useTodayCivilDate();
  const directory = useEmployeeDirectory();
  const typeName = useTypeName();
  const penaltyLabel = usePenaltyLabel();
  const occurrenceLabel = useOccurrenceLabel();
  const objectionId = v.objection_id;
  const objection = useApiLoad<Objection | null>(
    () => (objectionId ? disciplineApi.getObjection(client, objectionId) : Promise.resolve({ data: null, response: new Response(null, { status: 200 }) })),
    [client, objectionId],
  );
  const [dialog, setDialog] = useState<'answer' | 'cancel' | null>(null);
  const [showNotes, setShowNotes] = useState(false);
  const [notice, setNotice] = useState<{ tone: 'success' | 'danger'; text: string } | null>(null);

  const stage = caseStage(v, today);
  const obj: Objection | null = objection.state.status === 'ready' ? objection.state.data : null;
  const money = moneyState(v, obj?.refund_due);
  const employeeName = directory.name(v.employee_id) || t('common.unknownEmployee');
  const employee = directory.byId.get(v.employee_id);
  const decisionDue = decisionDueOn(v);

  const mayRecord = can(PERMISSION.disciplineRecord);
  const actions: Array<{ key: string; label: string; run: () => void; href?: string }> = [];
  if ((stage === 'S1' || stage === 'S2') && v.approval_request_id)
    actions.push({ key: 'request', label: t('case.openRequest'), run: () => undefined, href: `/requests/${v.approval_request_id}` });
  if (stage === 'S4' && obj && can(PERMISSION.disciplineObjectionDecide)) actions.push({ key: 'answer', label: t('obj.answer'), run: () => setDialog('answer') });
  if ((stage === 'S1' || stage === 'S2') && mayRecord && v.approval_request_id) actions.push({ key: 'cancel', label: t('cancel.action'), run: () => setDialog('cancel') });
  actions.push({ key: 'print', label: t('case.print'), run: () => window.print() });

  const clock = clockLine(stage, v, decisionDue, obj);
  const facts: Array<[string, ReactNode]> = [
    [
      t('detail.employee'),
      <Link key="e" href={PEOPLE_PATHS.employee(v.employee_id)} className="text-primary underline-offset-4 hover:underline">
        {employeeName}
        {employee ? (
          <>
            {' · '}
            <Ltr>{employee.employee_code}</Ltr>
          </>
        ) : null}
      </Link>,
    ],
    [t('detail.occurredOn'), dates.civil(v.occurred_on)],
    [t('detail.discoveredOn'), dates.civil(v.discovered_on)],
    [t('detail.occurrence'), `${occurrenceLabel(v.occurrence)} — ${v.prior_count === 0 ? t('record.noPrior') : t('record.prior', { count: v.prior_count })}`],
    [t('detail.recordedAt'), dates.instant(v.created_at)],
  ];
  if (v.decided_at) facts.push([t('detail.decidedAt'), dates.instant(v.decided_at)]);
  if (v.notified_at) facts.push([t('case.notifiedAt'), dates.instant(v.notified_at)]);
  if (v.acknowledged_at) facts.push([t('case.acknowledgedAt'), dates.instant(v.acknowledged_at)]);

  const moneyRows: Array<[string, ReactNode]> = [[t('detail.penalty'), penaltyLabel(v.penalty)]];
  if (takesMoney(v.penalty.kind)) {
    moneyRows.push([t('detail.amount'), <Money key="m" halalas={v.deduction_amount} unit />]);
    if (v.effective_amount !== v.deduction_amount) moneyRows.push([t('case.effective'), <Money key="ef" halalas={v.effective_amount} unit />]);
    moneyRows.push([t('detail.dailyWage'), <Money key="w" halalas={v.daily_wage} unit />]);
    if (v.deducted_amount > 0) moneyRows.push([t('case.deducted'), <Money key="dd" halalas={v.deducted_amount} unit />]);
    if (v.deduct_month) moneyRows.push([t('detail.deductMonth'), <Ltr key="dm">{v.deduct_month}</Ltr>]);
  }
  moneyRows.push([t('col.money'), <MoneyChip key="chip" money={money} />]);

  const actionMenu = (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button type="button" className="w-full sm:w-auto">
          {t('case.actions')}
          <ChevronDownIcon aria-hidden="true" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">
        {actions.map((action) =>
          action.href ? (
            <DropdownMenuItem key={action.key} asChild>
              <Link href={action.href}>{action.label}</Link>
            </DropdownMenuItem>
          ) : (
            <DropdownMenuItem key={action.key} onSelect={action.run}>
              {action.key === 'print' ? <PrinterIcon className="size-4" aria-hidden="true" /> : null}
              {action.label}
            </DropdownMenuItem>
          ),
        )}
      </DropdownMenuContent>
    </DropdownMenu>
  );

  return (
    <>
      <Back />
      <div className="print:hidden">
        <PageHeader title={`${employeeName} · ${typeName(v)}`} subtitle={<StageBadge stage={stage} overdue={!!obj?.overdue && obj.status === 'SUBMITTED'} />} />
      </div>
      <div className="flex flex-col gap-4 print:hidden">
        {/* Phone width: the actions button sticks to the bottom (spec 09 §3 mobile); wider: under the title. */}
        <div className="sticky bottom-0 z-10 order-last -mx-4 border-t border-border bg-background p-3 sm:static sm:order-none sm:mx-0 sm:border-0 sm:bg-transparent sm:p-0">
          {actionMenu}
        </div>
        {isNew ? (
          <InlineMessage tone="success" role="status">
            {v.statement_due_on ? t('case.recorded', { date: dates.civil(v.statement_due_on) }) : t('detail.recorded')}
          </InlineMessage>
        ) : null}
        {notice ? (
          <InlineMessage tone={notice.tone} role={notice.tone === 'danger' ? 'alert' : 'status'}>
            {notice.text}
          </InlineMessage>
        ) : null}
        <CaseStepper stage={stage} />
        {clock ? (
          <p className="flex flex-wrap items-center gap-x-2 text-sm">
            <span className="font-medium">{t(clock.key, { date: dates.civil(clock.date) })}</span>
            <Countdown today={today} due={clock.date} withDate={false} />
          </p>
        ) : null}
        {stage === 'S1' ? <InlineMessage tone="info">{t('inbox.windowOpen', { date: dates.civil(v.statement_due_on ?? today) })}</InlineMessage> : null}
        {stage === 'S2' && decisionDue ? <p className="text-xs text-muted-foreground">{t('case.decisionDueNote')}</p> : null}
        {v.status === 'APPROVED' && isDismissal(v.penalty.kind) ? <InlineMessage tone="warning">{t('detail.dismissalNote')}</InlineMessage> : null}
        <WarningsList warnings={v.warnings} />
        <div className="grid gap-4 md:grid-cols-2">
          <Section id="penalty" title={t('case.penaltyMoney')}>
            <Facts rows={moneyRows} />
            <MoneyNotes money={money.key} refund={money.amount ?? 0} />
          </Section>
          <Section id="facts" title={t('case.facts')}>
            <Facts rows={facts} />
          </Section>
        </div>
        <Section
          id="notes"
          title={
            <>
              {t('detail.notes')} <span className="font-normal text-muted-foreground">{t('case.notesHrOnly')}</span>
            </>
          }
          aside={
            v.investigation_notes !== null ? (
              <Button type="button" size="sm" variant="outline" aria-expanded={showNotes} aria-controls="notes-body" onClick={() => setShowNotes((open) => !open)}>
                {showNotes ? <EyeOffIcon aria-hidden="true" /> : <EyeIcon aria-hidden="true" />}
                {showNotes ? t('case.notesHide') : t('case.notesReveal')}
              </Button>
            ) : null
          }
        >
          <div id="notes-body">
            {v.investigation_notes === null ? (
              <p className="text-sm text-muted-foreground">{t('detail.notesHidden')}</p>
            ) : showNotes ? (
              <p className="whitespace-pre-wrap break-words text-sm">{v.investigation_notes}</p>
            ) : (
              <p className="text-sm text-muted-foreground">{t('case.notesCollapsed')}</p>
            )}
          </div>
        </Section>
        <Section id="statement" title={t('case.statement')}>
          {v.statement && v.statement_submitted_at ? (
            <>
              <p className="mb-2 text-xs text-muted-foreground">{t('case.statementAt', { date: dates.instant(v.statement_submitted_at) })}</p>
              <p className="whitespace-pre-wrap break-words text-sm">{v.statement}</p>
            </>
          ) : (
            <p className="text-sm text-muted-foreground">
              {v.statement_due_on === null
                ? t('case.statementLegacy')
                : today <= v.statement_due_on
                  ? t('case.statementWaiting', { date: dates.civil(v.statement_due_on) })
                  : t('case.statementMissed', { date: dates.civil(v.statement_due_on) })}
            </p>
          )}
        </Section>
        <Section id="objection" title={t('case.objection')}>
          <ObjectionBody violation={v} objection={objection} />
        </Section>
        <Section id="timeline" title={t('timeline.title')}>
          {timeline.state.status === 'loading' ? (
            <LoadingState lines={3} />
          ) : timeline.state.status === 'failed' ? (
            <ApiFailureState failure={timeline.state.failure} onRetry={timeline.reload} />
          ) : (
            <CaseTimeline events={timeline.state.data.events} />
          )}
        </Section>
        <p className="text-xs text-muted-foreground">{t('detail.frozen')}</p>
      </div>
      <NoticeForm violation={v} stage={stage} employeeName={employeeName} />
      {dialog === 'answer' && obj ? (
        <AnswerObjectionDialog
          objection={obj}
          employeeName={employeeName}
          canAmend={takesMoney(v.penalty.kind)}
          onClose={() => setDialog(null)}
          onDone={(reload) => {
            setDialog(null);
            setNotice(reload ? { tone: 'danger', text: t('obj.err.decided') } : { tone: 'success', text: t('obj.answered') });
            objection.reload();
            onChanged();
          }}
        />
      ) : null}
      {dialog === 'cancel' && v.approval_request_id ? (
        <CancelViolationDialog
          requestId={v.approval_request_id}
          onClose={() => setDialog(null)}
          onDone={() => {
            setDialog(null);
            setNotice({ tone: 'success', text: t('cancel.done') });
            onChanged();
          }}
        />
      ) : null}
    </>
  );
}

/** The legal clock of the current stage ("Last date to impose the penalty: …"). */
function clockLine(stage: Stage, v: Violation, decisionDue: string | null, objection: Objection | null): { key: string; date: string } | null {
  if (stage === 'S1' && v.statement_due_on) return { key: 'case.statementDue', date: v.statement_due_on };
  if (stage === 'S2' && decisionDue) return { key: 'case.decisionDue', date: decisionDue };
  if (stage === 'S3' && v.objection_deadline) return { key: 'case.objectionDue', date: v.objection_deadline };
  if (stage === 'S4' && objection) return { key: 'case.answerDue', date: objection.answer_due_on };
  return null;
}

function MoneyNotes({ money, refund }: { money: string; refund: number }) {
  const { t } = useDisciplineTranslation();
  if (money === 'on_hold') return <p className="mt-3 text-xs text-muted-foreground">{t('money.onHoldNote')}</p>;
  if (money === 'refund') return <p className="mt-3 text-xs text-muted-foreground">{t('money.refundNote', { amount: formatSar(refund) })}</p>;
  return null;
}


function ObjectionBody({ violation, objection }: { violation: Violation; objection: ReturnType<typeof useApiLoad<Objection | null>> }) {
  const { t } = useDisciplineTranslation();
  const dates = useDateFormatters();
  if (!violation.objection_id) return <p className="text-sm text-muted-foreground">{t('case.objectionNone')}</p>;
  if (objection.state.status === 'loading') return <LoadingState lines={2} />;
  if (objection.state.status === 'failed') return <ApiFailureState failure={objection.state.failure} onRetry={objection.reload} />;
  const o = objection.state.data;
  if (!o) return null;
  const rows: Array<[string, ReactNode]> = [
    [t('obj.col.status'), <span key="s" className="inline-flex flex-wrap gap-1.5">{t(`obj.status.${o.status}`)}{o.overdue && o.status === 'SUBMITTED' ? <OverdueChip /> : null}</span>],
    [t('obj.col.submitted'), dates.instant(o.submitted_at)],
    [t('obj.col.answerDue'), dates.civil(o.answer_due_on)],
  ];
  if (o.decided_at) rows.push([t('obj.decidedAt'), dates.instant(o.decided_at)]);
  if (o.withdrawn_at) rows.push([t('obj.withdrawnAt'), dates.instant(o.withdrawn_at)]);
  if (o.amended_amount !== null) rows.push([t('obj.amendedTo'), <Money key="a" halalas={o.amended_amount} unit />]);
  if (o.refund_due > 0) rows.push([t('obj.refundDue'), <Money key="r" halalas={o.refund_due} unit />]);
  if (o.refunded_amount > 0) rows.push([t('obj.refunded'), <Money key="rf" halalas={o.refunded_amount} unit />]);
  return (
    <div className="flex flex-col gap-3">
      <Facts rows={rows} />
      <div>
        <h3 className="mb-1 text-xs font-medium text-muted-foreground">{t('obj.text')}</h3>
        <p className="whitespace-pre-wrap break-words text-sm">{o.text}</p>
      </div>
      {o.decision_reason ? (
        <div>
          <h3 className="mb-1 text-xs font-medium text-muted-foreground">{t('obj.reasonShown')}</h3>
          <p className="whitespace-pre-wrap break-words text-sm">{o.decision_reason}</p>
        </div>
      ) : null}
    </div>
  );
}

/**
 * The printable notice (A4, for the registered-mail path — R-DP-06, spec 09 §3 [A3]): only on paper. No
 * investigation notes; the charge before a decision, the decision and objection rights after it.
 */
function NoticeForm({ violation: v, stage, employeeName }: { violation: Violation; stage: Stage; employeeName: string }) {
  const { t } = useDisciplineTranslation();
  const dates = useDateFormatters();
  const typeName = useTypeName();
  const penaltyLabel = usePenaltyLabel();
  const decided = v.status === 'APPROVED';
  return (
    <article className="hidden text-sm print:block" aria-hidden="true">
      <h1 className="mb-4 text-lg font-semibold">{decided ? t('print.decisionTitle') : t('print.chargeTitle')}</h1>
      <p className="mb-2">{t('print.to', { name: employeeName })}</p>
      <p className="mb-2">{t('print.charge', { type: typeName(v), date: dates.civil(v.occurred_on) })}</p>
      <p className="mb-2">{t('print.penalty', { penalty: penaltyLabel(v.penalty) })}</p>
      {!decided && v.statement_due_on ? <p className="mb-2">{t('print.statementUntil', { date: dates.civil(v.statement_due_on) })}</p> : null}
      {decided && v.objection_deadline ? <p className="mb-2">{t('print.objectionUntil', { date: dates.civil(v.objection_deadline) })}</p> : null}
      <p className="mb-8 text-xs">{t(`stage.hr.${stage}`)}</p>
      <p>{t('print.received')}</p>
    </article>
  );
}
