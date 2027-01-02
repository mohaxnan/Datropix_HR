import { GavelIcon, PlusIcon, PrinterIcon } from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import { Link, navigate } from '@/app/router';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { LoadMore, Ltr, TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { usePaged } from '@/modules/approvals/usePaged';
import { caseStage, moneyState, stageDeadline } from './caseModel';
import { Countdown, MoneyChip, StageBadge } from './caseUi';
import { useCategories } from './categories';
import { disciplineApi } from './disciplineApi';
import { takesMoney } from './disciplineModel';
import type { Violation, ViolationLogEntry, ViolationLogPage } from './disciplineTypes';
import { LogStateBadge, Money, moneyClasses, tdClasses, thClasses, usePenaltyLabel, useTypeName } from './disciplineUi';
import { DISCIPLINE_PATHS } from './paths';
import { RecordViolationDialog } from './RecordViolationDialog';
import { useDisciplineTranslation } from './useDisciplineTranslation';

export { ViolationPage, ViolationRoutePage } from './ViolationCasePage';
export { ViolationsPage } from './ViolationLogPage';

/**
 * The employee's penalty sheet (profile tab, spec 09 §6.3): table on wide screens, cards at phone width. Each row:
 * number, type, date, who reported it, stage badge + countdown, penalty + amount, money chip. Number and reporter come from
 * the log (T-0327); `missing` stands where it does not have a violation: still on its way, or not read.
 */
function ViolationsTable({ items, log, missing, caption }: { items: readonly Violation[]; log: ReadonlyMap<string, ViolationLogEntry>; missing: string; caption: string }) {
  const { t } = useDisciplineTranslation();
  const dates = useDateFormatters();
  const today = useTodayCivilDate();
  const typeName = useTypeName();
  const penaltyLabel = usePenaltyLabel();
  const pick = usePick();
  const reporterOf = (entry: ViolationLogEntry) => (entry.reporter ? pick(entry.reporter.full_name_ar, entry.reporter.full_name_en) : t('log.noReporter'));
  const rows = items.map((violation) => {
    const stage = caseStage(violation, today);
    const due = stageDeadline(stage, violation);
    return { violation, entry: log.get(violation.id), stage, due, money: moneyState(violation), label: typeName(violation) };
  });
  const link = (id: string, label: string) => (
    <Link href={DISCIPLINE_PATHS.violation(id)} className="text-primary underline-offset-4 hover:underline">
      {label}
    </Link>
  );
  return (
    <>
      <ul aria-label={caption} className="flex flex-col gap-3 sm:hidden">
        {rows.map(({ violation, entry, stage, due, money, label }) => (
          <li key={violation.id} className="flex flex-col gap-2 rounded-card border border-border bg-card p-3 text-sm">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span className="font-medium">{link(violation.id, label)}</span>
              <span className="text-xs text-muted-foreground">
                {entry ? (
                  <>
                    <Ltr>{entry.number}</Ltr>
                    {' · '}
                  </>
                ) : null}
                {dates.civil(violation.occurred_on)}
              </span>
            </div>
            {entry ? <span className="text-xs text-muted-foreground">{t('tab.reportedBy', { name: reporterOf(entry) })}</span> : null}
            <div className="flex flex-wrap items-center gap-2">
              <StageBadge stage={stage} />
              {entry?.state === 'EXPIRED' ? <LogStateBadge state="EXPIRED" /> : null}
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
                <th scope="col" className={thClasses}>{t('log.col.number')}</th>
                <th scope="col" className={thClasses}>{t('col.violation')}</th>
                <th scope="col" className={thClasses}>{t('col.occurredOn')}</th>
                <th scope="col" className={thClasses}>{t('log.col.reporter')}</th>
                <th scope="col" className={thClasses}>{t('col.stage')}</th>
                <th scope="col" className={thClasses}>{t('col.penalty')}</th>
                <th scope="col" className={moneyClasses}>{t('col.amount')}</th>
                <th scope="col" className={thClasses}>{t('col.money')}</th>
              </tr>
            </thead>
            <tbody>
              {rows.map(({ violation, entry, stage, due, money, label }) => {
                return (
                  <tr key={violation.id} className="border-t border-border">
                    <td className={tdClasses}>{entry ? <Ltr>{entry.number}</Ltr> : missing}</td>
                    <th scope="row" className={thClasses}>
                      {link(violation.id, label)}
                    </th>
                    <td className={tdClasses}>{dates.civil(violation.occurred_on)}</td>
                    <td className={tdClasses}>{entry ? reporterOf(entry) : missing}</td>
                    <td className={tdClasses}>
                      <StageBadge stage={stage} />
                      {entry?.state === 'EXPIRED' ? (
                        <span className="mt-1 block">
                          <LogStateBadge state="EXPIRED" />
                        </span>
                      ) : null}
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

/**
 * The «الجزاءات» tab of an employee's record = his penalty sheet (spec 09 §6.3, R-DP-08): every case with stage
 * and money status, "Record a violation" for him, and a printable sheet.
 */
export function EmployeeDisciplineTab({ employeeId }: { employeeId: string }) {
  const { t } = useDisciplineTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const list = usePaged((cursor) => disciplineApi.listViolations(client, { employee_id: employeeId, cursor }), [client, employeeId]);
  // The list and the log hold the same violations in the same order; only the log has the numbers and who reported them.
  const log = usePaged<ViolationLogEntry, ViolationLogPage>((cursor) => disciplineApi.log(client, { employee_id: employeeId, sort: 'NUMBER', order: 'DESC' }, cursor), [client, employeeId]);
  const entries = useMemo(() => new Map(log.items.map((entry) => [entry.id, entry])), [log.items]);
  const categories = useCategories();
  const byCategory = log.state.status === 'ready' ? (log.state.data.by_category ?? []) : [];
  const [recording, setRecording] = useState(false);
  const { loadMore } = log;
  const behind = list.items.length > log.items.length && log.hasMore && !log.loadingMore && !log.moreFailure;
  useEffect(() => {
    if (behind) void loadMore();
  }, [behind, loadMore]);
  const logFailed = (retry: () => void) => (
    <InlineMessage tone="warning" role="alert" className="flex flex-wrap items-center gap-3">
      <span className="flex-1">{t('tab.logFailed')}</span>
      <Button type="button" size="sm" variant="outline" onClick={retry}>
        {t('detail.retry')}
      </Button>
    </InlineMessage>
  );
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
          {log.state.status === 'failed' ? logFailed(log.reload) : null}
          {byCategory.length > 0 ? (
            <p className="text-sm text-muted-foreground">
              {t('log.byCategory')} {byCategory.map(({ category, count }) => `${category === null ? t('log.ruleGone') : categories.name(category)} (${count})`).join(' · ')}
            </p>
          ) : null}
          <ViolationsTable items={list.items} log={entries} missing={log.state.status === 'failed' || log.moreFailure ? t('tab.notRead') : log.state.status === 'loading' || log.loadingMore || behind ? '…' : t('log.noReporter')} caption={t('tab.caption')} />
          {log.moreFailure ? logFailed(() => void log.loadMore()) : null}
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
