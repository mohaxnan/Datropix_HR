import { ArrowRightIcon, CircleCheckIcon, CircleMinusIcon, CircleXIcon, ClockIcon, FileWarningIcon, type LucideIcon, PlusIcon, SearchXIcon, Undo2Icon } from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { Link, navigate, useLocationSearch, usePathname } from '@/app/router';
import { Attachments } from '@/components/attachments';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage, focusRingClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import { Badge, CheckboxField, FilterTabs, LoadMore, Ltr, TableRegion, usePersonLabel, usePick } from '@/modules/approvals/approvalsUi';
import { usePaged } from '@/modules/approvals/usePaged';
import { NotFoundPage } from '@/modules/home/NotFoundPage';
import { useMyEmployee } from '@/modules/time/timeUi';
import { useCategories } from './categories';
import { disciplineApi } from './disciplineApi';
import { DisciplineTabs } from './DisciplineTabs';
import { VIOLATION_FILES, type ViolationReport, type ViolationReportStatus } from './disciplineTypes';
import { SeverityBadge, tdClasses, thClasses, useTypeName } from './disciplineUi';
import { DISCIPLINE_PATHS, readReportPath } from './paths';
import { CorrectReportDialog, ReportDialog } from './ReportDialogs';
import { REPORT_STATUSES, reportState } from './reportModel';
import { useSeverities } from './severities';
import { useDisciplineTranslation } from './useDisciplineTranslation';

const STATE_LOOK: Record<ReturnType<typeof reportState>, { tone: 'success' | 'warning' | 'danger' | 'muted' | 'info'; icon: LucideIcon }> = {
  PENDING: { tone: 'info', icon: ClockIcon },
  RETURNED: { tone: 'warning', icon: Undo2Icon },
  APPROVED: { tone: 'success', icon: CircleCheckIcon },
  REJECTED: { tone: 'danger', icon: CircleXIcon },
  CANCELLED: { tone: 'muted', icon: CircleMinusIcon },
};

export function ReportStateBadge({ report }: { report: ViolationReport }) {
  const { t } = useDisciplineTranslation();
  const state = reportState(report);
  return (
    <Badge tone={STATE_LOOK[state].tone} icon={STATE_LOOK[state].icon}>
      {t(`report.state.${state}`)}
    </Badge>
  );
}

const linkClasses = cn('rounded-input text-primary underline-offset-4 hover:underline', focusRingClasses);

/** `/discipline/reports`: the reports the reader sent and those of the people he may record violations of (T-0299). */
export function ReportsPage() {
  const { t } = useDisciplineTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const mayReport = can(PERMISSION.disciplineReport);
  const search = useLocationSearch();
  const [status, setStatus] = useState<ViolationReportStatus | 'ALL'>('ALL');
  const [mine, setMine] = useState(false);
  // `?new=1` opens the form (the list of request types sends here).
  const [open, setOpen] = useState(() => new URLSearchParams(search).get('new') === '1');
  const list = usePaged((cursor) => disciplineApi.listReports(client, { status: status === 'ALL' ? undefined : status, mine: mine || undefined, cursor }), [client, status, mine]);
  const filtered = status !== 'ALL' || mine;
  const start = (
    <Button type="button" onClick={() => setOpen(true)}>
      <PlusIcon aria-hidden="true" />
      {t('report.action')}
    </Button>
  );
  const close = () => {
    setOpen(false);
    if (search) navigate(DISCIPLINE_PATHS.reports, { replace: true });
  };
  return (
    <>
      <PageHeader title={t('report.listTitle')} actions={mayReport ? start : undefined} />
      <DisciplineTabs current="reports" />
      <InlineMessage tone="info" className="mb-4">
        {t('report.explain')}
      </InlineMessage>
      <div className="flex flex-wrap items-baseline gap-x-6">
        <FilterTabs<ViolationReportStatus | 'ALL'>
          label={t('list.filter')}
          tabs={(['ALL', ...REPORT_STATUSES] as const).map((key) => ({ key, label: key === 'ALL' ? t('list.all') : t(`report.state.${key}`) }))}
          value={status}
          onChange={setStatus}
        />
        {/* Who only reports sees his own ones in any case. */}
        {mayReport && can(PERMISSION.disciplineRecord) ? <CheckboxField name="mine" label={t('report.mine')} checked={mine} onChange={setMine} /> : null}
      </div>
      {list.state.status === 'loading' ? (
        <LoadingState lines={5} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : list.items.length === 0 ? (
        <EmptyState
          icon={FileWarningIcon}
          title={t(filtered ? 'report.emptyFiltered' : 'report.emptyTitle')}
          description={filtered ? undefined : t('report.empty')}
          action={!filtered && mayReport ? start : undefined}
        />
      ) : (
        <>
          <ReportsTable items={list.items} />
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
        </>
      )}
      {open && mayReport ? <ReportDialog onClose={close} onCreated={(report) => navigate(`${DISCIPLINE_PATHS.report(report.id)}?new=1`)} /> : null}
    </>
  );
}

function ReportsTable({ items }: { items: readonly ViolationReport[] }) {
  const { t } = useDisciplineTranslation();
  const dates = useDateFormatters();
  const pick = usePick();
  const typeName = useTypeName();
  const severities = useSeverities();
  const caption = t('report.listTitle');
  const name = (person: { full_name_ar: string; full_name_en: string }) => pick(person.full_name_ar, person.full_name_en);
  return (
    <>
      <ul aria-label={caption} className="flex flex-col gap-3 md:hidden">
        {items.map((report) => (
          <li key={report.id} className="flex flex-col gap-2 rounded-card border border-border bg-card p-3 text-sm">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <Link href={DISCIPLINE_PATHS.report(report.id)} className={cn('font-medium', linkClasses)}>
                {name(report.employee)}
              </Link>
              <span className="text-xs text-muted-foreground">
                <Ltr>{report.number}</Ltr> · {dates.civil(report.occurred_on)}
              </span>
            </div>
            <span>{typeName(report)}</span>
            <div className="flex flex-wrap items-center gap-2">
              <ReportStateBadge report={report} />
              {report.severity ? <SeverityBadge severity={report.severity} severities={severities} own={report} /> : null}
            </div>
          </li>
        ))}
      </ul>
      <div className="hidden md:block">
        <TableRegion label={caption}>
          <table className="w-full text-sm">
            <caption className="sr-only">{caption}</caption>
            <thead className="bg-muted text-muted-foreground">
              <tr>
                {(['number', 'sentAt', 'employee', 'violation', 'occurredOn', 'severity', 'reporter', 'state'] as const).map((key) => (
                  <th key={key} scope="col" className={thClasses}>
                    {t(`report.col.${key}`)}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {items.map((report) => (
                <tr key={report.id} className="border-t border-border hover:bg-accent/40">
                  <td className={tdClasses}>
                    <Ltr>{report.number}</Ltr>
                  </td>
                  <td className={cn(tdClasses, 'whitespace-nowrap')}>{dates.instant(report.created_at)}</td>
                  <th scope="row" className={thClasses}>
                    <Link href={DISCIPLINE_PATHS.report(report.id)} className={linkClasses}>
                      {name(report.employee)}
                    </Link>
                    <span className="block text-xs font-normal text-muted-foreground">
                      <Ltr>{report.employee.employee_code}</Ltr>
                    </span>
                  </th>
                  <td className={cn(tdClasses, 'min-w-48')}>{typeName(report)}</td>
                  <td className={cn(tdClasses, 'whitespace-nowrap')}>{dates.civil(report.occurred_on)}</td>
                  <td className={tdClasses}>
                    <SeverityBadge severity={report.severity} severities={severities} own={report} />
                  </td>
                  <td className={tdClasses}>{report.reported_by ? name(report.reported_by) : <span className="text-muted-foreground">{t('log.noReporter')}</span>}</td>
                  <td className={tdClasses}>
                    <ReportStateBadge report={report} />
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </TableRegion>
      </div>
    </>
  );
}

/** `/discipline/reports/<id>`. */
export function ReportRoutePage() {
  const id = readReportPath(usePathname());
  return id ? <ReportPage id={id} /> : <NotFoundPage />;
}

/** What was reported: the page of the report and the card of its request show the same facts. */
export function ReportFacts({ report }: { report: ViolationReport }) {
  const { t } = useDisciplineTranslation();
  const dates = useDateFormatters();
  const person = usePersonLabel();
  const typeName = useTypeName();
  const { name: categoryName } = useCategories();
  const severities = useSeverities();
  const rows: Array<[string, ReactNode]> = [
    [t('report.col.number'), <Ltr key="n">{report.number}</Ltr>],
    [t('report.col.employee'), person(report.employee)],
    [t('report.col.violation'), typeName(report)],
    ...(report.category ? [[t('detail.category'), categoryName(report.category)] as [string, ReactNode]] : []),
    [t('severity.label'), <SeverityBadge key="s" severity={report.severity} severities={severities} own={report} />],
    [t('report.col.occurredOn'), dates.civil(report.occurred_on)],
    ...(report.occurred_time ? [[t('detail.time'), <Ltr key="t">{report.occurred_time}</Ltr>] as [string, ReactNode]] : []),
    [t('report.col.reporter'), report.reported_by ? person(report.reported_by) : t('log.noReporter')],
    [t('report.col.sentAt'), dates.instant(report.created_at)],
    ...(report.decided_at ? [[t('report.decidedAt'), dates.instant(report.decided_at)] as [string, ReactNode]] : []),
  ];
  return (
    <>
      <dl className="grid grid-cols-1 gap-x-4 gap-y-1 text-sm sm:grid-cols-2">
        {rows.map(([label, value]) => (
          <div key={label} className="contents">
            <dt className="text-muted-foreground">{label}</dt>
            <dd className="min-w-0 break-words">{value}</dd>
          </div>
        ))}
      </dl>
      <h3 className="mt-4 mb-1 text-sm font-semibold">{t('report.description')}</h3>
      {report.description ? (
        <p className="whitespace-pre-wrap break-words text-sm">{report.description}</p>
      ) : (
        <p className="text-sm text-muted-foreground">{t('report.noDescription')}</p>
      )}
    </>
  );
}

/** What the state of the report means, and what comes next: approving it decides no penalty. */
export function ReportMeaning({ report }: { report: ViolationReport }) {
  const { t } = useDisciplineTranslation();
  const { can } = usePermissions();
  const state = reportState(report);
  const tone = state === 'APPROVED' ? 'success' : state === 'RETURNED' ? 'warning' : 'info';
  return (
    <InlineMessage tone={tone}>
      <p>{t(`report.meaning.${state}`, { n: report.violation_number ?? '' })}</p>
      {report.violation_id && can(PERMISSION.disciplineRead) ? (
        <p className="mt-1">
          <Link href={DISCIPLINE_PATHS.violation(report.violation_id)} className="font-medium underline underline-offset-4">
            {t('report.openViolation', { n: report.violation_number ?? '' })}
          </Link>
        </p>
      ) : null}
    </InlineMessage>
  );
}

export function ReportPage({ id }: { id: string }) {
  const { t } = useDisciplineTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const pick = usePick();
  const typeName = useTypeName();
  const me = useMyEmployee();
  const isNew = new URLSearchParams(useLocationSearch()).get('new') === '1';
  const { state, reload } = useApiLoad(() => disciplineApi.getReport(client, id), [client, id]);
  const [correcting, setCorrecting] = useState(false);
  const [sentAgain, setSentAgain] = useState(false);
  const back = (
    <Link href={DISCIPLINE_PATHS.reports} className="mb-4 inline-flex items-center gap-1 text-sm text-primary underline-offset-4 hover:underline">
      <ArrowRightIcon className="size-4 ltr:rotate-180" aria-hidden="true" />
      {t('report.back')}
    </Link>
  );
  if (state.status === 'loading') return <LoadingState lines={6} />;
  if (state.status === 'failed') {
    return (
      <>
        {back}
        {state.failure.code === 'NOT_FOUND' ? (
          <EmptyState icon={SearchXIcon} title={t('report.notFoundTitle')} description={t('report.notFound')} />
        ) : (
          <ApiFailureState failure={state.failure} onRetry={reload} />
        )}
      </>
    );
  }
  const report = state.data;
  // Its request is open to who sent it and to who reads requests; anybody else would only find "not found".
  const mayOpenRequest = report.can_edit || can(PERMISSION.approvalsRead) || (me.state.status === 'ready' && me.state.data.employee_id !== null && report.reported_by?.id === me.state.data.employee_id);
  return (
    <>
      {back}
      <PageHeader title={`${pick(report.employee.full_name_ar, report.employee.full_name_en)} · ${typeName(report)}`} subtitle={<ReportStateBadge report={report} />} />
      <div className="flex flex-col gap-4">
        {isNew && !sentAgain && state.data.status === 'PENDING' ? (
          <InlineMessage tone="success" role="status">
            {t('report.sent')}
          </InlineMessage>
        ) : null}
        {sentAgain ? (
          <InlineMessage tone="success" role="status">
            {t('report.sentAgain')}
          </InlineMessage>
        ) : null}
        <ReportMeaning report={report} />
        <div className="flex flex-wrap gap-2">
          {report.can_edit && report.approval_request_id ? (
            <Button type="button" onClick={() => setCorrecting(true)}>
              {t('report.correct')}
            </Button>
          ) : null}
          {report.approval_request_id && mayOpenRequest ? (
            <Button asChild variant="outline">
              <Link href={`/requests/${report.approval_request_id}`}>{t('report.openRequest')}</Link>
            </Button>
          ) : null}
        </div>
        <section aria-label={t('report.facts')} className="rounded-card border border-border bg-card p-4">
          <ReportFacts report={report} />
        </section>
        <div className="rounded-card border border-border bg-card p-4">
          <Attachments ownerType={VIOLATION_FILES} ownerId={report.id} title={t('detail.files')} readOnly={!report.can_edit} />
        </div>
      </div>
      {correcting ? (
        <CorrectReportDialog
          report={report}
          onClose={() => {
            setCorrecting(false);
            reload();
          }}
          onSent={() => {
            setCorrecting(false);
            setSentAgain(true);
            reload();
          }}
        />
      ) : null}
    </>
  );
}
