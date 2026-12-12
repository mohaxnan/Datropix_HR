import { GavelIcon, PlusIcon, PrinterIcon } from 'lucide-react';
import { useState } from 'react';
import { Link, navigate } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Field } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FilterTabs, LoadMore, Ltr, TableRegion } from '@/modules/approvals/approvalsUi';
import { usePaged } from '@/modules/approvals/usePaged';
import { EmployeeSelect, useEmployeeDirectory } from '@/modules/time/timeUi';
import { caseStage, moneyState, stageDeadline } from './caseModel';
import { Countdown, MoneyChip, StageBadge } from './caseUi';
import { disciplineApi } from './disciplineApi';
import { takesMoney } from './disciplineModel';
import type { Violation, ViolationStatus } from './disciplineTypes';
import { Money, moneyClasses, tdClasses, thClasses, useOccurrenceLabel, usePenaltyLabel, useTypeName } from './disciplineUi';
import { DISCIPLINE_PATHS } from './paths';
import { RecordViolationDialog } from './RecordViolationDialog';
import { useDisciplineTranslation } from './useDisciplineTranslation';

export { ViolationPage, ViolationRoutePage } from './ViolationCasePage';

type Filter = 'ALL' | ViolationStatus;
const FILTERS: Filter[] = ['ALL', 'PENDING_APPROVAL', 'APPROVED', 'REJECTED', 'CANCELLED'];

/**
 * Recorded violations (HR): table on wide screens, cards at phone width (spec 09 §1). Each row: employee,
 * type + occurrence, date, stage badge + countdown, penalty + amount, money chip. `withEmployee=false` is the
 * employee's penalty sheet (profile tab, §6.3).
 */
export function ViolationsTable({ items, caption, withEmployee }: { items: readonly Violation[]; caption: string; withEmployee: boolean }) {
  const { t } = useDisciplineTranslation();
  const dates = useDateFormatters();
  const today = useTodayCivilDate();
  const directory = useEmployeeDirectory();
  const typeName = useTypeName();
  const penaltyLabel = usePenaltyLabel();
  const occurrenceLabel = useOccurrenceLabel();
  const rows = items.map((violation) => {
    const stage = caseStage(violation, today);
    const due = stageDeadline(stage, violation);
    return { violation, stage, due, money: moneyState(violation), label: withEmployee ? directory.name(violation.employee_id) || t('common.unknownEmployee') : typeName(violation) };
  });
  const link = (id: string, label: string) => (
    <Link href={DISCIPLINE_PATHS.violation(id)} className="text-primary underline-offset-4 hover:underline">
      {label}
    </Link>
  );
  return (
    <>
      <ul aria-label={caption} className="flex flex-col gap-3 sm:hidden">
        {rows.map(({ violation, stage, due, money, label }) => (
          <li key={violation.id} className="flex flex-col gap-2 rounded-card border border-border bg-card p-3 text-sm">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span className="font-medium">{link(violation.id, label)}</span>
              <span className="text-xs text-muted-foreground">{dates.civil(violation.occurred_on)}</span>
            </div>
            {withEmployee ? <span>{typeName(violation)} · {occurrenceLabel(violation.occurrence)}</span> : null}
            <div className="flex flex-wrap items-center gap-2">
              <StageBadge stage={stage} />
              <MoneyChip money={money} />
            </div>
            {due ? <Countdown today={today} due={due} /> : null}
          </li>
        ))}
      </ul>
      <div className="hidden sm:block">
        <TableRegion label={caption}>
          <table className="w-full text-sm">
            <caption className="sr-only">{caption}</caption>
            <thead className="bg-muted text-muted-foreground">
              <tr>
                <th scope="col" className={thClasses}>{withEmployee ? t('col.employee') : t('col.violation')}</th>
                {withEmployee ? <th scope="col" className={thClasses}>{t('col.violation')}</th> : null}
                <th scope="col" className={thClasses}>{t('col.occurredOn')}</th>
                <th scope="col" className={thClasses}>{t('col.stage')}</th>
                <th scope="col" className={thClasses}>{t('col.penalty')}</th>
                <th scope="col" className={moneyClasses}>{t('col.amount')}</th>
                <th scope="col" className={thClasses}>{t('col.money')}</th>
              </tr>
            </thead>
            <tbody>
              {rows.map(({ violation, stage, due, money, label }) => {
                const employee = directory.byId.get(violation.employee_id);
                return (
                  <tr key={violation.id} className="border-t border-border">
                    <th scope="row" className={thClasses}>
                      {link(violation.id, label)}
                      {withEmployee && employee ? (
                        <span className="block text-xs text-muted-foreground">
                          <Ltr>{employee.employee_code}</Ltr>
                        </span>
                      ) : null}
                    </th>
                    {withEmployee ? (
                      <td className={tdClasses}>
                        {typeName(violation)}
                        <span className="block text-xs text-muted-foreground">{occurrenceLabel(violation.occurrence)}</span>
                      </td>
                    ) : null}
                    <td className={tdClasses}>{dates.civil(violation.occurred_on)}</td>
                    <td className={tdClasses}>
                      <StageBadge stage={stage} />
                      {due ? (
                        <span className="mt-1 block">
                          <Countdown today={today} due={due} withDate={false} />
                        </span>
                      ) : null}
                    </td>
                    <td className={tdClasses}>{penaltyLabel(violation.penalty)}</td>
                    <td className={moneyClasses}>{takesMoney(violation.penalty.kind) ? <Money halalas={violation.effective_amount} /> : '—'}</td>
                    <td className={tdClasses}>
                      <MoneyChip money={money} />
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </TableRegion>
      </div>
    </>
  );
}

/** "50+" when the first page is full (no count call in the contract — spec 09 §10.2 `summary`, T-0143b). */
function countText(items: number, hasMore: boolean): string {
  return hasMore ? `${items}+` : String(items);
}

/**
 * «بحاجة لإجراء» (spec 09 §1): awaiting decision (company-wide until `GET /v1/discipline/summary` gives the
 * caller's own count), objections to answer, overdue objections — the last two only for deciders. A chip
 * with 0 is not shown.
 */
function NeedsActionChips({ onAwaitingDecision }: { onAwaitingDecision: () => void }) {
  const { t } = useDisciplineTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const decider = can(PERMISSION.disciplineObjectionDecide);
  const pending = useApiLoad(() => disciplineApi.listViolations(client, { status: 'PENDING_APPROVAL', limit: 50 }), [client]);
  // Without the permission the server answers 403 → no chip.
  const open = useApiLoad(() => disciplineApi.listObjections(client, { status: 'SUBMITTED', limit: 50 }), [client]);
  const overdue = useApiLoad(() => disciplineApi.listObjections(client, { overdue: true, limit: 50 }), [client]);
  const chips: Array<{ key: string; label: string; count: string; onClick: () => void; danger?: boolean }> = [];
  if (pending.state.status === 'ready' && pending.state.data.items.length > 0)
    chips.push({ key: 'decision', label: t('needs.decision'), count: countText(pending.state.data.items.length, pending.state.data.page.has_more), onClick: onAwaitingDecision });
  if (decider && open.state.status === 'ready' && open.state.data.items.length > 0)
    chips.push({ key: 'objections', label: t('needs.objections'), count: countText(open.state.data.items.length, open.state.data.page.has_more), onClick: () => navigate(DISCIPLINE_PATHS.objections) });
  if (decider && overdue.state.status === 'ready' && overdue.state.data.items.length > 0)
    chips.push({
      key: 'overdue',
      label: t('needs.overdue'),
      count: countText(overdue.state.data.items.length, overdue.state.data.page.has_more),
      onClick: () => navigate(`${DISCIPLINE_PATHS.objections}?overdue=1`),
      danger: true,
    });
  if (chips.length === 0) return null;
  return (
    <div className="mb-4">
      <h2 id="needs-action-title" className="mb-2 text-sm font-medium text-muted-foreground">
        {t('needs.title')}
      </h2>
      <div className="overflow-x-auto" role="region" aria-labelledby="needs-action-title" tabIndex={0}>
        <ul className="flex w-max gap-2">
          {chips.map((chip) => (
            <li key={chip.key}>
              <Button type="button" size="sm" variant="outline" onClick={chip.onClick} className={chip.danger ? 'border-danger-border text-danger-fg' : undefined}>
                {chip.label}
                <span className="rounded-badge bg-muted px-1.5 text-xs tabular-nums">{chip.count}</span>
              </Button>
            </li>
          ))}
        </ul>
      </div>
    </div>
  );
}

/** `/discipline/violations` — every recorded violation (HR) with its stage and money status; "Record a violation". */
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
            {can(PERMISSION.disciplineObjectionDecide) ? (
              <Button asChild variant="outline">
                <Link href={DISCIPLINE_PATHS.objections}>{t('obj.queue')}</Link>
              </Button>
            ) : null}
            {mayRecord ? (
              <Button type="button" onClick={() => setRecording(true)}>
                <PlusIcon aria-hidden="true" />
                {t('list.record')}
              </Button>
            ) : null}
          </>
        }
      />
      <NeedsActionChips onAwaitingDecision={() => setFilter('PENDING_APPROVAL')} />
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
        <EmptyState
          icon={GavelIcon}
          title={filtered ? t('list.emptyFiltered') : t('list.emptyTitle')}
          description={t('list.empty')}
          action={
            !filtered && mayRecord ? (
              <Button type="button" onClick={() => setRecording(true)}>
                {t('list.record')}
              </Button>
            ) : undefined
          }
        />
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

/**
 * The «الجزاءات» tab of an employee's record = his penalty sheet (spec 09 §6.3, R-DP-08): every case with stage
 * and money status, "Record a violation" for him, and a printable sheet.
 */
export function EmployeeDisciplineTab({ employeeId }: { employeeId: string }) {
  const { t } = useDisciplineTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const list = usePaged((cursor) => disciplineApi.listViolations(client, { employee_id: employeeId, cursor }), [client, employeeId]);
  const [recording, setRecording] = useState(false);
  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap items-center gap-3 print:hidden">
        <h2 className="text-base font-semibold">{t('sheet.title')}</h2>
        <Link href={DISCIPLINE_PATHS.table} className="text-sm text-primary underline-offset-4 hover:underline">
          {t('list.openTable')}
        </Link>
        <div className="ms-auto flex flex-wrap gap-2">
          {list.items.length > 0 ? (
            <Button type="button" variant="outline" onClick={() => window.print()}>
              <PrinterIcon aria-hidden="true" />
              {t('sheet.print')}
            </Button>
          ) : null}
          {can(PERMISSION.disciplineRecord) ? (
            <Button type="button" onClick={() => setRecording(true)}>
              <PlusIcon aria-hidden="true" />
              {t('list.record')}
            </Button>
          ) : null}
        </div>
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
