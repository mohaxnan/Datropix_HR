import { ArrowLeftIcon, ArrowRightIcon, ChevronDownIcon, EyeIcon, EyeOffIcon, PrinterIcon, SearchXIcon } from 'lucide-react';
import { type ReactNode, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { currentLocale } from '@/app/i18n';
import { Link, useLocationSearch, usePathname } from '@/app/router';
import { Attachments } from '@/components/attachments';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FilterTabs, Ltr, usePersonLabel, usePick } from '@/modules/approvals/approvalsUi';
import { NotFoundPage } from '@/modules/home/NotFoundPage';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { PAYROLL_PATHS } from '@/modules/payroll/paths';
import { formatSar } from '@/modules/payroll/payrollModel';
import { useEmployeeDirectory, useMonthLabel, useMyEmployee } from '@/modules/time/timeUi';
import { AnswerObjectionDialog, CancelViolationDialog } from './CaseDialogs';
import { caseStage, decisionDueOn, exemptedMoney, isLifted, isUntold, moneyState, objectionStep, type Stage, tellBy } from './caseModel';
import { CaseStepper, CaseTimeline, Countdown, MoneyChip, OverdueChip, StageBadge } from './caseUi';
import { useCategories } from './categories';
import { disciplineApi } from './disciplineApi';
import { isDismissal, takesMoney } from './disciplineModel';
import { type Objection, VIOLATION_FILES, type Violation, type ViolationExemption, type ViolationLogDetail, type ViolationTimeline } from './disciplineTypes';
import { ExemptDialog } from './ExemptDialog';
import { Money, SeverityBadge, WarningsList, useOccurrenceLabel, usePenaltyLabel, useTypeName } from './disciplineUi';
import { type LogFilters, logEntryHref, logHref, logQuery, readLogFilters } from './logModel';
import { DISCIPLINE_PATHS, readViolationPath } from './paths';
import { useSeverities } from './severities';
import { TellDialog } from './TellDialog';
import { useDisciplineTranslation } from './useDisciplineTranslation';

/** `/discipline/violations/<id>` reads the id from the path. */
export function ViolationRoutePage() {
  const id = readViolationPath(usePathname());
  return id ? <ViolationPage id={id} /> : <NotFoundPage />;
}

/** Back to the list as it was: with its filters. */
function Back() {
  const { t } = useDisciplineTranslation();
  const filters = readLogFilters(useLocationSearch());
  return (
    <Link href={logHref(filters)} className="mb-4 inline-flex items-center gap-1 text-sm text-primary underline-offset-4 hover:underline print:hidden">
      <ArrowRightIcon className="size-4 ltr:rotate-180" aria-hidden="true" />
      {t('detail.back')}
    </Link>
  );
}

/** "3 of 25" with the way to the one before and the one after, in the list this violation was opened from. */
function PlaceInList({ detail, filters }: { detail: ViolationLogDetail; filters: LogFilters }) {
  const { t } = useDisciplineTranslation();
  const { position } = detail;
  if (!position) return <p className="text-sm text-muted-foreground">{t('detail.notInList')}</p>;
  const step = (id: string | null, label: string, Icon: typeof ArrowLeftIcon) =>
    id ? (
      <Button asChild variant="outline" size="icon">
        <Link href={logEntryHref(id, filters)} aria-label={label}>
          <Icon className="ltr:rotate-180" aria-hidden="true" />
        </Link>
      </Button>
    ) : (
      <Button type="button" variant="outline" size="icon" disabled aria-label={label}>
        <Icon className="ltr:rotate-180" aria-hidden="true" />
      </Button>
    );
  return (
    <div className="flex items-center gap-2">
      {step(position.previous_id, t('detail.previous'), ArrowRightIcon)}
      <span className="text-sm tabular-nums">{t('detail.place', { n: position.number, total: position.total })}</span>
      {step(position.next_id, t('detail.next'), ArrowLeftIcon)}
    </div>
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
  const search = useLocationSearch();
  const isNew = new URLSearchParams(search).get('new') === '1';
  const { i18n } = useTranslation();
  const filters = readLogFilters(search);
  const query = logQuery(filters, currentLocale(i18n));
  const log = useApiLoad(() => disciplineApi.logEntry(client, id, query), [client, id, JSON.stringify(query)]);
  const reloadAll = () => {
    reload();
    timeline.reload();
    log.reload();
  };
  const view = (violation: Violation) => <CaseView violation={violation} timeline={timeline} log={log} filters={filters} isNew={isNew} onChanged={reloadAll} />;

  // A reload after an action keeps the page (and its message) on screen instead of the skeleton.
  const last = useRef<Violation | null>(null);
  if (state.status === 'ready') last.current = state.data;
  if (state.status === 'loading' && last.current) return view(last.current);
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
  return view(state.data);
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

type CaseTab = 'case' | 'events';
/** Links to the objection and the statement (notifications, the queue of objections) open the part they stand in. */
const EVENT_ANCHORS: readonly string[] = ['#objection', '#statement', '#timeline'];

function CaseView({
  violation,
  timeline,
  log,
  filters,
  isNew,
  onChanged,
}: {
  violation: Violation;
  timeline: ReturnType<typeof useApiLoad<ViolationTimeline>>;
  log: ReturnType<typeof useApiLoad<ViolationLogDetail>>;
  filters: LogFilters;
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
  const { name: categoryName } = useCategories();
  const severities = useSeverities();
  const me = useMyEmployee();
  const person = usePersonLabel();
  const pick = usePick();
  // While it is read again after an action the last answer stays.
  const lastLog = useRef<ViolationLogDetail | null>(null);
  if (log.state.status === 'ready') lastLog.current = log.state.data;
  const detail = log.state.status === 'failed' ? null : lastLog.current;
  const entry = detail?.entry ?? null;
  const v = violation;
  const monthLabel = useMonthLabel();
  const [tab, setTab] = useState<CaseTab>(() => (EVENT_ANCHORS.includes(window.location.hash) ? 'events' : 'case'));
  const objectionId = v.objection_id;
  const objection = useApiLoad<Objection | null>(
    () => (objectionId ? disciplineApi.getObjection(client, objectionId) : Promise.resolve({ data: null, response: new Response(null, { status: 200 }) })),
    [client, objectionId],
  );
  const [dialog, setDialog] = useState<'answer' | 'cancel' | 'exempt' | 'tell' | null>(null);
  const [showNotes, setShowNotes] = useState(false);
  const [notice, setNotice] = useState<{ tone: 'success' | 'danger'; text: string; runId?: string | null } | null>(null);

  const stage = caseStage(v, today);
  const obj: Objection | null = objection.state.status === 'ready' ? objection.state.data : null;
  const exemption = detail?.exemption ?? null;
  const lifted = isLifted(v);
  const objectionNow = objectionStep(v, today, exemption?.taken_money === 'KEEP');
  // What became of money that was taken is known from the exemption and the answered objection only: nothing is said before both are read.
  const moneyUnknown = !!v.exempted_at && v.deducted_amount > 0 && (!exemption || (!!v.objection_id && !obj));
  const money = moneyUnknown ? null : exemption && takesMoney(v.penalty.kind) ? exemptedMoney(exemption, obj) : moneyState(v, obj?.refund_due);
  const employee = entry?.employee ?? directory.byId.get(v.employee_id);
  const employeeName = employee ? pick(employee.full_name_ar, employee.full_name_en) : t('common.unknownEmployee');
  const decisionDue = decisionDueOn(v);

  const mayRecord = can(PERMISSION.disciplineRecord);
  // Null notes are his own record, which never shows them, or a violation that was recorded without words.
  const own = me.state.status === 'ready' ? me.state.data.employee_id === v.employee_id : null;
  const untold = isUntold(v);
  const tellable = today <= tellBy(v);
  // Only who may record it is asked to tell him, and nobody once the last day for it is over.
  const tellingWords = !tellable ? 'telling.tooLate' : entry?.telling === 'NOBODY_TO_TELL' ? 'telling.nobody' : detail?.can_tell ? 'telling.waiting' : 'telling.waitingForHr';
  // The server takes no file from him on his own record either.
  const mayAddFiles = mayRecord && (v.investigation_notes !== null || own === false) && !v.exempted_at && (v.status === 'PENDING_APPROVAL' || v.status === 'APPROVED');
  const actions: Array<{ key: string; label: string; run: () => void; href?: string }> = [];
  const pending = stage === 'S0' || stage === 'S1' || stage === 'S2';
  if (pending && v.approval_request_id)
    actions.push({ key: 'request', label: t('case.openRequest'), run: () => undefined, href: `/requests/${v.approval_request_id}` });
  if (objectionNow === 'submitted' && obj && can(PERMISSION.disciplineObjectionDecide)) actions.push({ key: 'answer', label: t('obj.answer'), run: () => setDialog('answer') });
  if (pending && mayRecord && v.approval_request_id) actions.push({ key: 'cancel', label: t('cancel.action'), run: () => setDialog('cancel') });
  // The paper of an exempted case says whether he may still object: that stands in the exemption (q1184-11).
  // One that ended before he was told is never told: there is no paper of it for him.
  const mayPrint = (!v.exempted_at || exemption !== null) && (!untold || pending);
  if (mayPrint) actions.push({ key: 'print', label: t('case.print'), run: () => window.print() });

  const clock = clockLine(stage, objectionNow, v, decisionDue, obj);
  const occurredAt = entry?.occurred_time;
  const facts: Array<[string, ReactNode]> = [
    ...(entry ? [[t('detail.number'), <Ltr key="n">{entry.number}</Ltr>] as [string, ReactNode]] : []),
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
    ...(entry && (entry.job_title_ar || entry.job_title_en) ? [[t('detail.job'), pick(entry.job_title_ar ?? '', entry.job_title_en ?? '')] as [string, ReactNode]] : []),
    ...(entry?.category ? [[t('detail.category'), categoryName(entry.category)] as [string, ReactNode]] : []),
    ...(entry ? [[t('severity.label'), <SeverityBadge key="s" severity={entry.severity} severities={severities} />] as [string, ReactNode]] : []),
    [t('detail.occurredOn'), dates.civil(v.occurred_on)],
    ...(occurredAt ? [[t('detail.time'), <Ltr key="t">{occurredAt}</Ltr>] as [string, ReactNode]] : []),
    [t('detail.discoveredOn'), dates.civil(v.discovered_on)],
    [t('detail.occurrence'), `${occurrenceLabel(v.prior_count + 1)} — ${v.prior_count === 0 ? t('record.noPrior') : t('record.prior', { count: v.prior_count })}`],
    ...(entry ? [[t('detail.reporter'), entry.reporter ? person(entry.reporter) : t('log.noReporter')] as [string, ReactNode]] : []),
    [t('detail.recordedAt'), dates.instant(v.created_at)],
    ...(detail?.report_id
      ? [
          [
            t('detail.report'),
            <Link key="r" href={DISCIPLINE_PATHS.report(detail.report_id)} className="text-primary underline-offset-4 hover:underline">
              {t('detail.openReport')}
            </Link>,
          ] as [string, ReactNode],
        ]
      : []),
  ];
  if (v.told_at) facts.push([t('telling.toldAt'), dates.instant(v.told_at)]);
  if (v.decided_at) facts.push([t('detail.decidedAt'), dates.instant(v.decided_at)]);
  if (v.notified_at) facts.push([t('case.notifiedAt'), dates.instant(v.notified_at)]);
  if (v.acknowledged_at) facts.push([t('case.acknowledgedAt'), dates.instant(v.acknowledged_at)]);

  if (v.expires_on) facts.push([t('detail.expiresOn'), t(v.expires_on < today ? 'detail.expired' : 'detail.counts', { date: dates.civil(v.expires_on) })]);

  const moneyRows: Array<[string, ReactNode]> = [[t('detail.penalty'), penaltyLabel(v.penalty)]];
  if (takesMoney(v.penalty.kind)) {
    moneyRows.push([t('detail.amount'), <Money key="m" halalas={v.deduction_amount} unit />]);
    if (!v.exempted_at && v.effective_amount !== v.deduction_amount) moneyRows.push([t('case.effective'), <Money key="ef" halalas={v.effective_amount} unit />]);
    moneyRows.push([t('detail.dailyWage'), <Money key="w" halalas={v.daily_wage} unit />]);
    if (v.monthly_base !== null && v.monthly_base !== undefined) moneyRows.push([t('detail.monthlyBase'), <Money key="mb" halalas={v.monthly_base} unit />]);
    if (v.deducted_amount > 0) moneyRows.push([t('case.deducted'), <Money key="dd" halalas={v.deducted_amount} unit />]);
    // Exempted before anything was taken: there is no month any more.
    if (v.deduct_month && !(v.exempted_at && v.deducted_amount === 0)) moneyRows.push([t('detail.deductMonth'), monthLabel(v.deduct_month)]);
  }
  if (money) moneyRows.push([t('col.money'), <MoneyChip key="chip" money={money} />]);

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
        {detail ? (
          <div className="mb-3">
            <PlaceInList detail={detail} filters={filters} />
          </div>
        ) : null}
        <PageHeader title={`${employeeName} · ${typeName(v)}`} subtitle={<StageBadge stage={stage} overdue={!!obj?.overdue && obj.status === 'SUBMITTED'} />} />
      </div>
      <div className="flex flex-col gap-4 print:hidden">
        {/* Phone width: the actions button sticks to the bottom (spec 09 §3 mobile); wider: under the title. */}
        <div className="sticky bottom-0 z-10 order-last -mx-4 border-t border-border bg-background p-3 sm:static sm:order-none sm:mx-0 sm:border-0 sm:bg-transparent sm:p-0">
          <div className="flex flex-wrap gap-2">
            {detail?.can_tell && tellable ? (
              <Button type="button" className="w-full sm:w-auto" onClick={() => setDialog('tell')}>
                {t('telling.action')}
              </Button>
            ) : null}
            {detail?.can_exempt ? (
              <Button type="button" variant="outline" className="w-full sm:w-auto" onClick={() => setDialog('exempt')}>
                {t('exempt.action')}
              </Button>
            ) : null}
            {actions.length > 0 ? actionMenu : null}
          </div>
        </div>
        {isNew ? (
          <InlineMessage tone="success" role="status">
            {v.statement_due_on && !v.tell_by_task ? t('case.recorded', { date: dates.civil(v.statement_due_on) }) : t('detail.recorded')}
          </InlineMessage>
        ) : null}
        {notice ? (
          <InlineMessage tone={notice.tone} role={notice.tone === 'danger' ? 'alert' : 'status'}>
            {notice.text}{' '}
            {notice.runId && can(PERMISSION.payrollRunRead) ? (
              <Link href={PAYROLL_PATHS.run(notice.runId)} className="font-medium underline underline-offset-4">
                {t('exempt.openRun')}
              </Link>
            ) : null}
          </InlineMessage>
        ) : null}
        {log.state.status === 'failed' ? (
          <InlineMessage tone="warning" role="alert" className="flex flex-wrap items-center gap-3">
            <span className="flex-1">{t('detail.logFailed')}</span>
            <Button type="button" size="sm" variant="outline" onClick={log.reload}>
              {t('detail.retry')}
            </Button>
          </InlineMessage>
        ) : null}
        <CaseStepper stage={stage} />
        {stage === 'S0' ? (
          <InlineMessage tone="warning">
            <p className="font-medium">{t(tellingWords)}</p>
            {tellingWords === 'telling.nobody' ? <p className="mt-1">{t('telling.nobodyHow')}</p> : null}
            <p className="mt-1">{t('telling.until')}</p>
          </InlineMessage>
        ) : null}
        {untold && !pending ? <InlineMessage tone="info">{t('telling.never')}</InlineMessage> : null}
        {clock ? (
          <p className="flex flex-wrap items-center gap-x-2 text-sm">
            <span className="font-medium">{t(clock.key, { date: dates.civil(clock.date) })}</span>
            <Countdown today={today} due={clock.date} withDate={false} />
          </p>
        ) : null}
        {stage === 'S1' ? <InlineMessage tone="info">{t('inbox.windowOpen', { date: dates.civil(v.statement_due_on ?? today) })}</InlineMessage> : null}
        {stage === 'S2' && decisionDue ? <p className="text-xs text-muted-foreground">{t('case.decisionDueNote')}</p> : null}
        {v.status === 'APPROVED' && !lifted && isDismissal(v.penalty.kind) ? <InlineMessage tone="warning">{t('detail.dismissalNote')}</InlineMessage> : null}
        <WarningsList warnings={lifted ? v.warnings.filter((code) => code !== 'DISMISSAL_NEEDS_EOS') : v.warnings} />
        <FilterTabs<CaseTab>
          label={t('detail.tabs')}
          tabs={[
            { key: 'case', label: t('detail.tabCase') },
            { key: 'events', label: timeline.state.status === 'ready' ? t('detail.tabEvents', { n: timeline.state.data.events.length }) : t('detail.tabEventsPlain') },
          ]}
          value={tab}
          onChange={setTab}
        />
        <div hidden={tab !== 'case'} className="flex flex-col gap-4">
        {exemption ? <ExemptionSection exemption={exemption} /> : null}
        {v.statement_submitted_at ? (
          <InlineMessage tone="info" className="flex flex-wrap items-center gap-3">
            <span className="flex-1">{t('case.statementGiven', { date: dates.instant(v.statement_submitted_at) })}</span>
            <Button type="button" size="sm" variant="outline" onClick={() => setTab('events')}>
              {t('case.statementRead')}
            </Button>
          </InlineMessage>
        ) : null}
        <div className="grid gap-4 md:grid-cols-2">
          <Section id="penalty" title={t('case.penaltyMoney')}>
            <Facts rows={moneyRows} />
            {money ? <MoneyNotes money={money.key} refund={money.amount ?? 0} /> : null}
          </Section>
          <Section id="facts" title={t('case.facts')}>
            <Facts rows={facts} />
          </Section>
        </div>
        <Section
          id="notes"
          title={
            <>
              {t('detail.notes')}{' '}
              {detail ? <span className="font-normal text-muted-foreground">{t(detail.shared_with_employee ? 'case.notesShared' : 'case.notesHrOnly')}</span> : null}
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
              <p className="text-sm text-muted-foreground">{t(own ? 'detail.notesHidden' : own === false ? 'detail.notesNone' : me.state.status === 'loading' ? 'common.loading' : 'detail.notesNotShown')}</p>
            ) : showNotes ? (
              <p className="whitespace-pre-wrap break-words text-sm">{v.investigation_notes}</p>
            ) : (
              <p className="text-sm text-muted-foreground">{t('case.notesCollapsed')}</p>
            )}
          </div>
        </Section>
        {detail ? (
          <div className="rounded-card border border-border bg-card p-4">
            <Attachments
              ownerType={VIOLATION_FILES}
              ownerId={detail.entry.attachment_owner_id}
              title={t('detail.files')}
              help={t(detail.shared_with_employee ? 'detail.filesEmployee' : 'detail.filesHidden')}
              readOnly={!mayAddFiles}
              // Proof that the decision stood on is not taken away after it.
              removal={v.status === 'PENDING_APPROVAL' ? 'server' : 'none'}
            />
          </div>
        ) : null}
        <p className="text-xs text-muted-foreground">{t('detail.frozen')}</p>
        </div>
        <div hidden={tab !== 'events'} className="flex flex-col gap-4">
        <Section id="statement" title={t('case.statement')}>
          {v.statement && v.statement_submitted_at ? (
            <>
              <p className="mb-2 text-xs text-muted-foreground">{t('case.statementAt', { date: dates.instant(v.statement_submitted_at) })}</p>
              <p className="whitespace-pre-wrap break-words text-sm">{v.statement}</p>
            </>
          ) : (
            <p className="text-sm text-muted-foreground">
              {untold
                ? t(pending ? 'telling.noStatementYet' : 'telling.never')
                : v.statement_due_on === null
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
        </div>
      </div>
      {mayPrint ? <NoticeForm violation={v} stage={stage} mayObject={objectionNow === 'open'} employeeName={employeeName} /> : null}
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
      {dialog === 'exempt' && detail ? (
        <ExemptDialog
          violation={violation}
          employeeName={employeeName}
          takenAmount={detail.exempt_taken_amount}
          onClose={() => setDialog(null)}
          onDone={(done) => {
            setDialog(null);
            if ('refusal' in done) setNotice({ tone: 'danger', text: t(done.refusal) });
            else {
              const runId = done.exemption.run_to_recalculate_id;
              setNotice({ tone: 'success', text: t(runId ? 'exempt.doneRun' : 'exempt.done'), runId });
            }
            onChanged();
          }}
        />
      ) : null}
      {dialog === 'tell' ? (
        <TellDialog
          id={v.id}
          employeeName={employeeName}
          onClose={(refused) => {
            setDialog(null);
            if (refused) onChanged();
          }}
          onDone={(told) => {
            setDialog(null);
            setNotice({ tone: 'success', text: told.statement_due_on ? t('telling.doneUntil', { date: dates.civil(told.statement_due_on) }) : t('telling.done') });
            onChanged();
          }}
        />
      ) : null}
      {dialog === 'cancel' && v.approval_request_id ? (
        <CancelViolationDialog
          requestId={v.approval_request_id}
          untold={untold}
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
function clockLine(stage: Stage, objectionNow: ReturnType<typeof objectionStep>, v: Violation, decisionDue: string | null, objection: Objection | null): { key: string; date: string } | null {
  if (stage === 'S0') return { key: 'telling.by', date: tellBy(v) };
  if (stage === 'S1' && v.statement_due_on) return { key: 'case.statementDue', date: v.statement_due_on };
  if (stage === 'S2' && decisionDue) return { key: 'case.decisionDue', date: decisionDue };
  if (objectionNow === 'open' && v.objection_deadline) return { key: 'case.objectionDue', date: v.objection_deadline };
  if (objectionNow === 'submitted' && objection) return { key: 'case.answerDue', date: objection.answer_due_on };
  return null;
}

/** Who exempted him, when and why, and what became of the money. */
function ExemptionSection({ exemption }: { exemption: ViolationExemption }) {
  const { t } = useDisciplineTranslation();
  const dates = useDateFormatters();
  const person = usePersonLabel();
  const rows: Array<[string, ReactNode]> = [
    [t('exempt.at'), dates.instant(exemption.exempted_at)],
    [t('exempt.by'), exemption.exempted_by ? person(exemption.exempted_by) : t('exempt.byUnknown')],
  ];
  if (exemption.reason) rows.push([t('exempt.reason'), exemption.reason]);
  if (exemption.given_up_amount > 0) rows.push([t('exempt.givenUp'), <Money key="g" halalas={exemption.given_up_amount} unit />]);
  if (exemption.taken_amount > 0) rows.push([t('exempt.taken'), <Money key="t" halalas={exemption.taken_amount} unit />]);
  if (exemption.taken_money) rows.push([t('exempt.takenChoice'), t(`exempt.takenMoney.${exemption.taken_money}`)]);
  if (exemption.refund_due > 0) rows.push([t('exempt.refundDue'), <Money key="d" halalas={exemption.refund_due} unit />]);
  if (exemption.refunded_amount > 0) rows.push([t('exempt.refunded'), <Money key="r" halalas={exemption.refunded_amount} unit />]);
  return (
    <Section id="exemption" title={t('exempt.section')}>
      <Facts rows={rows} />
    </Section>
  );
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
function NoticeForm({ violation: v, stage, mayObject, employeeName }: { violation: Violation; stage: Stage; mayObject: boolean; employeeName: string }) {
  const { t } = useDisciplineTranslation();
  const dates = useDateFormatters();
  const typeName = useTypeName();
  const penaltyLabel = usePenaltyLabel();
  const decided = v.status === 'APPROVED';
  /** The penalty does not hold any more: the paper must not read as a decision to punish. */
  const fallen = v.exempted_at ? 'exempted' : isLifted(v) ? 'cancelled' : null;
  return (
    <article className="hidden text-sm print:block" aria-hidden="true">
      <h1 className="mb-4 text-lg font-semibold">{t(fallen ? `print.${fallen}Title` : decided ? 'print.decisionTitle' : 'print.chargeTitle')}</h1>
      <p className="mb-2">{t('print.to', { name: employeeName })}</p>
      <p className="mb-2">{t('print.charge', { type: typeName(v), date: dates.civil(v.occurred_on) })}</p>
      <p className="mb-2">{t(fallen ? 'print.penaltyBefore' : 'print.penalty', { penalty: penaltyLabel(v.penalty) })}</p>
      {v.exempted_at ? <p className="mb-2">{t('print.exempted', { date: dates.instant(v.exempted_at) })}</p> : fallen ? <p className="mb-2">{t('print.cancelled')}</p> : null}
      {!decided && v.statement_due_on ? <p className="mb-2">{t('print.statementUntil', { date: dates.civil(v.statement_due_on) })}</p> : null}
      {stage === 'S0' ? <p className="mb-2">{t('print.statementWhenTold')}</p> : null}
      {decided && v.objection_deadline && (!fallen || mayObject) ? <p className="mb-2">{t('print.objectionUntil', { date: dates.civil(v.objection_deadline) })}</p> : null}
      {/* The paper that tells him does not say that he was not told. */}
      <p className="mb-8 text-xs">{stage === 'S0' ? null : t(`stage.hr.${stage}`)}</p>
      <p>{t('print.received')}</p>
    </article>
  );
}
