import { HandCoinsIcon, PlusIcon } from 'lucide-react';
import { useState } from 'react';
import { Link, navigate } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FilterTabs, LoadMore, TableRegion } from '@/modules/approvals/approvalsUi';
import { usePaged } from '@/modules/approvals/usePaged';
import { ForChosenEmployee } from '@/modules/people/ForChosenEmployee';
import { useEmployeeDirectory, useMyEmployee } from '@/modules/time/timeUi';
import { ConsentWaiting } from './ConsentWaiting';
import { loansApi } from './loansApi';
import { paidByRun, regularInstallment, toPayOut, wasPaidOut } from './loansModel';
import { ForgivenLine, LoanStageBadge, Money, RepaidBar, moneyClasses, tdClasses, thClasses, useMonthLabel } from './loansUi';
import type { Loan, LoanStage, LoanSummary } from './loanTypes';
import { MissingConsentLine } from './MissingConsent';
import { LOANS_PATHS } from './paths';
import { RequestLoanDialog } from './RequestLoanDialog';
import { useLoanTypeName } from './useLoanTypeName';
import { useLoansTranslation } from './useLoansTranslation';

type Filter = 'ALL' | LoanStage;
const FILTERS: Filter[] = ['ALL', 'AWAITING_APPROVAL', 'AWAITING_PAYOUT', 'REPAYING', 'REPAID', 'FORGIVEN', 'REJECTED', 'CANCELLED'];

/** The next installment while repaying; before that, the plan that was asked for. */
function InstallmentCell({ loan }: { loan: Loan }) {
  const { t } = useLoansTranslation();
  const monthLabel = useMonthLabel();
  if (loan.stage === 'REPAYING' && loan.next_installment) {
    return (
      <>
        <Money halalas={loan.next_installment.amount} />
        <span className="block text-xs text-muted-foreground">{monthLabel(loan.next_installment.due_month)}</span>
      </>
    );
  }
  if (loan.stage !== 'AWAITING_APPROVAL' && loan.stage !== 'AWAITING_PAYOUT') return <>—</>;
  return (
    <>
      {t('col.times', { count: loan.installment_count })} <Money halalas={regularInstallment(loan)} />
      <span className="block text-xs text-muted-foreground">{t('detail.from', { month: monthLabel(loan.first_month) })}</span>
    </>
  );
}

/** What is owed; for a loan not paid out yet, the amount still to pay to the employee instead. */
function OutstandingCell({ loan }: { loan: Loan }) {
  const { t } = useLoansTranslation();
  const unpaid = toPayOut(loan);
  if (unpaid === null) return <Money halalas={loan.outstanding} />;
  return (
    <>
      —
      <span className="block text-xs font-normal text-muted-foreground">
        {t('col.toPayOut')} <Money halalas={unpaid} />
      </span>
    </>
  );
}

/** One table for both lists; `withEmployee` adds the employee column (HR view). `summary` = the server's totals over the whole list. */
function LoansTable({
  loans,
  summary,
  caption,
  withEmployee,
}: {
  loans: readonly Loan[];
  summary: LoanSummary | null;
  caption: string;
  withEmployee: boolean;
}) {
  const { t } = useLoansTranslation();
  const typeName = useLoanTypeName();
  const monthLabel = useMonthLabel();
  const directory = useEmployeeDirectory();
  return (
    <TableRegion label={caption}>
      <table className="stack-table w-full text-sm">
        <caption className="sr-only">{caption}</caption>
        <thead className="bg-muted text-muted-foreground">
          <tr>
            <th scope="col" className={thClasses}>{withEmployee ? t('col.employee') : t('col.loan')}</th>
            <th scope="col" className={moneyClasses}>{t('col.amount')}</th>
            <th scope="col" className={moneyClasses}>{t('col.installment')}</th>
            <th scope="col" className={thClasses}>{t('col.status')}</th>
            <th scope="col" className={thClasses}>{t('col.repaid')}</th>
            <th scope="col" className={moneyClasses}>{t('col.outstanding')}</th>
          </tr>
        </thead>
        <tbody>
          {loans.map((loan) => {
            const employee = directory.byId.get(loan.employee_id);
            return (
              <tr key={loan.id} className="border-t border-border">
                <th scope="row" className={thClasses}>
                  <Link href={LOANS_PATHS.loan(loan.id)} className="text-primary underline-offset-4 hover:underline">
                    {withEmployee ? directory.name(loan.employee_id) || t('common.unknownEmployee') : typeName(loan)}
                  </Link>
                  <span className="block text-xs text-muted-foreground">
                    {withEmployee ? (
                      <>
                        {typeName(loan)}
                        {employee ? (
                          <>
                            {' · '}
                            <bdi dir="ltr" className="font-mono">{employee.employee_code}</bdi>
                          </>
                        ) : null}
                      </>
                    ) : (
                      t('col.requestedOn', { month: monthLabel(loan.created_at.slice(0, 7)) })
                    )}
                  </span>
                </th>
                <td data-label={t('col.amount')} className={moneyClasses}><Money halalas={loan.principal} /></td>
                <td data-label={t('col.installment')} className={moneyClasses}><InstallmentCell loan={loan} /></td>
                <td data-label={t('col.status')} className={tdClasses}>
                  <LoanStageBadge stage={loan.stage} />
                  {/* Nobody pays it by hand. */}
                  {paidByRun(loan) ? <span className="mt-1 block text-xs text-muted-foreground">{t('payout.way.inRun')}</span> : null}
                </td>
                <td data-label={t('col.repaid')} className={tdClasses}>{wasPaidOut(loan) ? <RepaidBar loan={loan} /> : '—'}<ForgivenLine loan={loan} /></td>
                <td data-label={t('col.outstanding')} className={`${moneyClasses} font-semibold`}><OutstandingCell loan={loan} /></td>
              </tr>
            );
          })}
        </tbody>
        {summary ? (
          <tfoot className="border-t border-border font-semibold">
            <tr>
              <th scope="row" colSpan={5} className={thClasses}>
                {t('col.totalOutstanding')}
              </th>
              <td className={moneyClasses}><Money halalas={summary.outstanding_total} unit /></td>
            </tr>
            {summary.forgiven_total ? (
              <tr>
                <th scope="row" colSpan={5} className={thClasses}>
                  {t('col.totalForgiven')}
                  <span className="block text-xs font-normal text-muted-foreground">{t('col.forgivenNotRepaid')}</span>
                </th>
                <td className={moneyClasses}><Money halalas={summary.forgiven_total} unit /></td>
              </tr>
            ) : null}
            {summary.awaiting_payout > 0 ? (
              <tr>
                <th scope="row" colSpan={5} className={thClasses}>
                  {t('col.totalToPayOut')}
                  <span className="block text-xs font-normal text-muted-foreground">{t('col.notPaidOut', { count: summary.awaiting_payout })}</span>
                </th>
                <td className={moneyClasses}>
                  {/* A server from before T-0193 has no amount of its own: there it is part of the total above. */}
                  {summary.awaiting_payout_total == null ? t('col.inOutstanding') : <Money halalas={summary.awaiting_payout_total} unit />}
                </td>
              </tr>
            ) : null}
          </tfoot>
        ) : null}
      </table>
    </TableRegion>
  );
}

/** `/loans/mine` — the signed-in employee's loans + "Request a loan". */
export function MyLoansPage() {
  const { t } = useLoansTranslation();
  const me = useMyEmployee();
  if (me.state.status === 'loading') return <LoadingState lines={5} />;
  if (me.state.status === 'failed') return <ApiFailureState failure={me.state.failure} onRetry={me.reload} />;
  const employeeId = me.state.data.employee_id;
  if (!employeeId) {
    return (
      <>
        <PageHeader title={t('mine.title')} subtitle={t('mine.subtitle')} />
        <InlineMessage tone="info">{t('mine.notLinked')}</InlineMessage>
      </>
    );
  }
  return <MyLoans employeeId={employeeId} />;
}

function MyLoans({ employeeId }: { employeeId: string }) {
  const { t } = useLoansTranslation();
  const client = useApiClient();
  const permissions = usePermissions();
  const list = usePaged((cursor) => loansApi.list(client, { employee_id: employeeId, cursor }), [client, employeeId]);
  const totals = useApiLoad(() => loansApi.summary(client, { employee_id: employeeId }), [client, employeeId]);
  const [requesting, setRequesting] = useState(false);
  const mayRequest = permissions.can(PERMISSION.loansRequest);
  const requestButton = (variant: 'default' | 'outline') =>
    mayRequest ? (
      <Button type="button" variant={variant} onClick={() => setRequesting(true)}>
        <PlusIcon aria-hidden="true" />
        {t('mine.request')}
      </Button>
    ) : null;

  return (
    <>
      <PageHeader title={t('mine.title')} subtitle={t('mine.subtitle')} actions={requestButton('default')} />
      {list.state.status === 'loading' ? (
        <LoadingState lines={5} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : list.items.length === 0 ? (
        <EmptyState icon={HandCoinsIcon} title={t('mine.emptyTitle')} description={t('mine.empty')} action={requestButton('outline') ?? undefined} />
      ) : (
        <>
          <ConsentWaiting loans={list.items} />
          <LoansTable loans={list.items} summary={totals.state.status === 'ready' ? totals.state.data : null} caption={t('mine.caption')} withEmployee={false} />
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
        </>
      )}
      {requesting ? (
        <RequestLoanDialog onBehalf={false} ownId={employeeId} onDoubt={list.reload} onClose={() => setRequesting(false)} onCreated={(loan, changed) => navigate(LOANS_PATHS.requested(loan, changed))} />
      ) : null}
    </>
  );
}

/** `/loans/manage` — every employee's loans with the outstanding balance (HR). */
export function LoansPage() {
  const { t } = useLoansTranslation();
  const client = useApiClient();
  const permissions = usePermissions();
  const [filter, setFilter] = useState<Filter>('ALL');
  const stage = filter === 'ALL' ? undefined : filter;
  const list = usePaged((cursor) => loansApi.list(client, { stage, cursor }), [client, stage]);
  const totals = useApiLoad(() => loansApi.summary(client, { stage }), [client, stage]);
  const all = useApiLoad(() => loansApi.summary(client), [client]);
  const awaiting = all.state.status === 'ready' ? all.state.data.awaiting_payout : 0;
  const [requesting, setRequesting] = useState(false);
  const mayFile = permissions.can(PERMISSION.loansRequestOnBehalf);
  const filterLabel = (key: Filter) => {
    if (key === 'ALL') return t('manage.all');
    return key === 'AWAITING_PAYOUT' && awaiting > 0 ? t('manage.awaitingCount', { n: awaiting }) : t(`stage.${key}`);
  };

  return (
    <>
      <PageHeader
        title={t('manage.title')}
        subtitle={t('manage.subtitle')}
        actions={
          mayFile ? (
            <Button type="button" onClick={() => setRequesting(true)}>
              <PlusIcon aria-hidden="true" />
              {t('manage.new')}
            </Button>
          ) : null
        }
      />
      <ForChosenEmployee path={LOANS_PATHS.manage} allowed={mayFile}>
        {(employee, clear) => (
          <RequestLoanDialog
            onBehalf
            employee={employee}
            onDoubt={list.reload}
            onClose={clear}
            onCreated={(loan, changed) => {
              clear();
              navigate(LOANS_PATHS.requested(loan, changed));
            }}
          />
        )}
      </ForChosenEmployee>
      {permissions.can(PERMISSION.loansRead) ? <MissingConsentLine /> : null}
      <FilterTabs
        label={t('manage.filter')}
        tabs={FILTERS.map((key) => ({ key, label: filterLabel(key) }))}
        value={filter}
        onChange={setFilter}
      />
      {list.state.status === 'loading' ? (
        <LoadingState lines={6} />
      ) : list.state.status === 'failed' && list.state.failure.kind === 'denied' && mayFile ? (
        // He may file for others without seeing everyone's loans: the page is still of use to him.
        <InlineMessage tone="info">{t('manage.fileOnly')}</InlineMessage>
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : list.items.length === 0 ? (
        <EmptyState icon={HandCoinsIcon} title={filter === 'ALL' ? t('manage.emptyTitle') : t('manage.emptyFiltered')} description={t('manage.empty')} />
      ) : (
        <>
          <LoansTable loans={list.items} summary={totals.state.status === 'ready' ? totals.state.data : null} caption={t('manage.caption')} withEmployee />
          <LoadMore hasMore={list.hasMore} loading={list.loadingMore} failure={list.moreFailure} onClick={() => void list.loadMore()} />
        </>
      )}
      {requesting ? (
        <RequestLoanDialog onBehalf onDoubt={list.reload} onClose={() => setRequesting(false)} onCreated={(loan, changed) => navigate(LOANS_PATHS.requested(loan, changed))} />
      ) : null}
    </>
  );
}
