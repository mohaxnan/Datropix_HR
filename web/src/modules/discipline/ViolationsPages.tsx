import { ArrowRightIcon, GavelIcon, PlusIcon, SearchXIcon } from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { Link, navigate, useLocationSearch, usePathname } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FilterTabs, LoadMore, Ltr, TableRegion } from '@/modules/approvals/approvalsUi';
import { usePaged } from '@/modules/approvals/usePaged';
import { NotFoundPage } from '@/modules/home/NotFoundPage';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { EmployeeSelect, useEmployeeDirectory } from '@/modules/time/timeUi';
import { disciplineApi } from './disciplineApi';
import { isDismissal, takesMoney } from './disciplineModel';
import type { Violation, ViolationStatus } from './disciplineTypes';
import {
  DeductionStatusBadge,
  Money,
  ViolationStatusBadge,
  WarningsList,
  moneyClasses,
  tdClasses,
  thClasses,
  useOccurrenceLabel,
  usePenaltyLabel,
  useTypeName,
} from './disciplineUi';
import { DISCIPLINE_PATHS, readViolationPath } from './paths';
import { RecordViolationDialog } from './RecordViolationDialog';
import { useDisciplineTranslation } from './useDisciplineTranslation';

type Filter = 'ALL' | ViolationStatus;
const FILTERS: Filter[] = ['ALL', 'PENDING_APPROVAL', 'APPROVED', 'REJECTED', 'CANCELLED'];

/** The fields the table shows: present in both the HR `Violation` and the employee's `MyViolation` (T-0131). */
type ViolationRow = Pick<
  Violation,
  'id' | 'employee_id' | 'violation_code' | 'violation_name_ar' | 'violation_name_en' | 'occurred_on' | 'penalty' | 'occurrence' | 'deduction_amount' | 'status'
>;

/**
 * Recorded violations; `withEmployee` adds the employee column (company list). Also "My violations" (T-0126):
 * there `linkToDetail={false}`, because the HR detail page (with the investigation notes) is not the employee's.
 */
export function ViolationsTable({
  items,
  caption,
  withEmployee,
  linkToDetail = true,
}: {
  items: readonly ViolationRow[];
  caption: string;
  withEmployee: boolean;
  linkToDetail?: boolean;
}) {
  const { t } = useDisciplineTranslation();
  const dates = useDateFormatters();
  const directory = useEmployeeDirectory();
  const typeName = useTypeName();
  const penaltyLabel = usePenaltyLabel();
  const occurrenceLabel = useOccurrenceLabel();
  return (
    <TableRegion label={caption}>
      <table className="w-full text-sm">
        <caption className="sr-only">{caption}</caption>
        <thead className="bg-muted text-muted-foreground">
          <tr>
            <th scope="col" className={thClasses}>{withEmployee ? t('col.employee') : t('col.violation')}</th>
            {withEmployee ? <th scope="col" className={thClasses}>{t('col.violation')}</th> : null}
            <th scope="col" className={thClasses}>{t('col.occurredOn')}</th>
            <th scope="col" className={thClasses}>{t('col.penalty')}</th>
            <th scope="col" className={moneyClasses}>{t('col.amount')}</th>
            <th scope="col" className={thClasses}>{t('col.status')}</th>
          </tr>
        </thead>
        <tbody>
          {items.map((violation) => {
            const employee = directory.byId.get(violation.employee_id);
            const label = withEmployee ? directory.name(violation.employee_id) || t('common.unknownEmployee') : typeName(violation);
            const link = linkToDetail ? (
              <Link href={DISCIPLINE_PATHS.violation(violation.id)} className="text-primary underline-offset-4 hover:underline">
                {label}
              </Link>
            ) : (
              label
            );
            return (
              <tr key={violation.id} className="border-t border-border">
                <th scope="row" className={thClasses}>
                  {link}
                  {withEmployee && employee ? (
                    <span className="block text-xs text-muted-foreground">
                      <Ltr>{employee.employee_code}</Ltr>
                    </span>
                  ) : null}
                </th>
                {withEmployee ? <td className={tdClasses}>{typeName(violation)}</td> : null}
                <td className={tdClasses}>{dates.civil(violation.occurred_on)}</td>
                <td className={tdClasses}>
                  {penaltyLabel(violation.penalty)}
                  <span className="block text-xs text-muted-foreground">{occurrenceLabel(violation.occurrence)}</span>
                </td>
                <td className={moneyClasses}>{takesMoney(violation.penalty.kind) ? <Money halalas={violation.deduction_amount} /> : '—'}</td>
                <td className={tdClasses}>
                  <ViolationStatusBadge status={violation.status} />
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </TableRegion>
  );
}

/** `/discipline/violations` — every recorded violation (HR), by status and employee; "Record a violation". */
export function ViolationsPage() {
  const { t } = useDisciplineTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const directory = useEmployeeDirectory();
  const [filter, setFilter] = useState<Filter>('ALL');
  const [employeeId, setEmployeeId] = useState('');
  const list = usePaged(
    (cursor) => disciplineApi.listViolations(client, { status: filter === 'ALL' ? undefined : filter, employee_id: employeeId || undefined, cursor }),
    [client, filter, employeeId],
  );
  const [recording, setRecording] = useState(false);
  const mayRecord = can(PERMISSION.disciplineRecord);
  const filtered = filter !== 'ALL' || !!employeeId;

  return (
    <>
      <PageHeader
        title={t('list.title')}
        subtitle={t('list.subtitle')}
        actions={
          <>
            <Button asChild variant="outline">
              <Link href={DISCIPLINE_PATHS.table}>{t('list.openTable')}</Link>
            </Button>
            {mayRecord ? (
              <Button type="button" onClick={() => setRecording(true)}>
                <PlusIcon aria-hidden="true" />
                {t('list.record')}
              </Button>
            ) : null}
          </>
        }
      />
      <div className="mb-2 max-w-sm">
        <Field label={t('list.employee')}>
          {(control) => (
            <EmployeeSelect control={control} employees={directory.list} value={employeeId} onChange={setEmployeeId} placeholder={t('list.allEmployees')} name="employee_filter" />
          )}
        </Field>
      </div>
      <FilterTabs
        label={t('list.filter')}
        tabs={FILTERS.map((key) => ({ key, label: key === 'ALL' ? t('list.all') : t(`status.${key}`) }))}
        value={filter}
        onChange={setFilter}
      />
      {list.state.status === 'loading' ? (
        <LoadingState lines={6} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : list.items.length === 0 ? (
        <EmptyState icon={GavelIcon} title={filtered ? t('list.emptyFiltered') : t('list.emptyTitle')} description={t('list.empty')} />
      ) : (
        <>
          <ViolationsTable items={list.items} caption={t('list.caption')} withEmployee />
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
        </>
      )}
      {recording ? (
        <RecordViolationDialog onClose={() => setRecording(false)} onCreated={(violation) => navigate(`${DISCIPLINE_PATHS.violation(violation.id)}?new=1`)} />
      ) : null}
    </>
  );
}

/** The discipline tab of an employee's record: his violations + "Record a violation" for him. */
export function EmployeeDisciplineTab({ employeeId }: { employeeId: string }) {
  const { t } = useDisciplineTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const list = usePaged((cursor) => disciplineApi.listViolations(client, { employee_id: employeeId, cursor }), [client, employeeId]);
  const [recording, setRecording] = useState(false);
  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap items-center gap-3">
        <Link href={DISCIPLINE_PATHS.table} className="text-sm text-primary underline-offset-4 hover:underline">
          {t('list.openTable')}
        </Link>
        {can(PERMISSION.disciplineRecord) ? (
          <Button type="button" className="ms-auto" onClick={() => setRecording(true)}>
            <PlusIcon aria-hidden="true" />
            {t('list.record')}
          </Button>
        ) : null}
      </div>
      {list.state.status === 'loading' ? (
        <LoadingState lines={4} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : list.items.length === 0 ? (
        <EmptyState icon={GavelIcon} title={t('tab.emptyTitle')} description={t('tab.empty')} />
      ) : (
        <>
          <ViolationsTable items={list.items} caption={t('tab.caption')} withEmployee={false} />
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
        </>
      )}
      {recording ? (
        <RecordViolationDialog
          employeeId={employeeId}
          onClose={() => setRecording(false)}
          onCreated={(violation) => navigate(`${DISCIPLINE_PATHS.violation(violation.id)}?new=1`)}
        />
      ) : null}
    </div>
  );
}

/** `/discipline/violations/<id>` reads the id from the path. */
export function ViolationRoutePage() {
  const id = readViolationPath(usePathname());
  return id ? <ViolationPage id={id} /> : <NotFoundPage />;
}

/** One violation: the frozen penalty, money, warnings, investigation notes, approval and payroll status. */
export function ViolationPage({ id }: { id: string }) {
  const { t } = useDisciplineTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const directory = useEmployeeDirectory();
  const typeName = useTypeName();
  const penaltyLabel = usePenaltyLabel();
  const occurrenceLabel = useOccurrenceLabel();
  const { state, reload } = useApiLoad(() => disciplineApi.get(client, id), [client, id]);
  const isNew = new URLSearchParams(useLocationSearch()).get('new') === '1';

  const back = (
    <Link href={DISCIPLINE_PATHS.violations} className="mb-4 inline-flex items-center gap-1 text-sm text-primary underline-offset-4 hover:underline">
      <ArrowRightIcon className="size-4 ltr:rotate-180" aria-hidden="true" />
      {t('detail.back')}
    </Link>
  );
  if (state.status === 'loading') return <LoadingState lines={8} />;
  if (state.status === 'failed') {
    return (
      <>
        {back}
        {state.failure.code === 'NOT_FOUND' ? (
          <EmptyState icon={SearchXIcon} title={t('detail.notFoundTitle')} description={t('detail.notFound')} />
        ) : (
          <ApiFailureState failure={state.failure} onRetry={reload} />
        )}
      </>
    );
  }
  const v = state.data;
  const employee = directory.byId.get(v.employee_id);
  const money = takesMoney(v.penalty.kind);
  const rows: Array<[string, ReactNode]> = [
    [
      t('detail.employee'),
      <Link key="e" href={PEOPLE_PATHS.employee(v.employee_id)} className="text-primary underline-offset-4 hover:underline">
        {directory.name(v.employee_id) || t('common.unknownEmployee')}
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
    [t('detail.penalty'), penaltyLabel(v.penalty)],
  ];
  if (money) {
    rows.push([t('detail.amount'), <Money key="m" halalas={v.deduction_amount} unit />]);
    rows.push([t('detail.dailyWage'), <Money key="w" halalas={v.daily_wage} unit />]);
    rows.push([t('detail.deduction'), <DeductionStatusBadge key="d" status={v.deduction_status} />]);
    if (v.deduct_month) rows.push([t('detail.deductMonth'), <Ltr key="dm">{v.deduct_month}</Ltr>]);
  }
  rows.push([t('detail.recordedAt'), dates.instant(v.created_at)]);
  if (v.decided_at) rows.push([t('detail.decidedAt'), dates.instant(v.decided_at)]);

  return (
    <>
      {back}
      <PageHeader title={typeName(v)} subtitle={<ViolationStatusBadge status={v.status} />} />
      <div className="flex flex-col gap-4">
        {isNew ? (
          <InlineMessage tone="success" role="status">
            {t('detail.recorded')}
          </InlineMessage>
        ) : null}
        {v.status === 'PENDING_APPROVAL' && v.approval_request_id ? (
          <InlineMessage tone="info">
            {t('detail.waiting')}{' '}
            <Link href={`/requests/${v.approval_request_id}`} className="underline underline-offset-4">
              {t('detail.openRequest')}
            </Link>
          </InlineMessage>
        ) : null}
        {v.status === 'APPROVED' && isDismissal(v.penalty.kind) ? <InlineMessage tone="warning">{t('detail.dismissalNote')}</InlineMessage> : null}
        <WarningsList warnings={v.warnings} />
        <dl className="grid gap-x-6 gap-y-3 rounded-card border border-border bg-card p-4 text-sm sm:grid-cols-2">
          {rows.map(([label, value]) => (
            <div key={label} className="contents">
              <dt className="text-muted-foreground">{label}</dt>
              <dd>{value}</dd>
            </div>
          ))}
        </dl>
        <section aria-labelledby="investigation-title" className="rounded-card border border-border bg-card p-4">
          <h2 id="investigation-title" className="mb-2 text-sm font-semibold">
            {t('detail.notes')}
          </h2>
          {v.investigation_notes === null ? (
            <p className="text-sm text-muted-foreground">{t('detail.notesHidden')}</p>
          ) : (
            <p className="whitespace-pre-wrap text-sm">{v.investigation_notes}</p>
          )}
        </section>
        <p className="text-xs text-muted-foreground">{t('detail.frozen')}</p>
      </div>
    </>
  );
}
