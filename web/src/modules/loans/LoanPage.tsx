import { BadgeCheckIcon } from 'lucide-react';
import { useState } from 'react';
import { Link, usePathname } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { FormDialog, Notice, TableRegion } from '@/modules/approvals/approvalsUi';
import { NotFoundPage } from '@/modules/home/NotFoundPage';
import { formatSar } from '@/modules/payroll/payrollModel';
import { useEmployeeDirectory } from '@/modules/time/timeUi';
import { loansApi } from './loansApi';
import { canSettle, payrollConflictKey, regularInstallment } from './loansModel';
import { InstallmentBadge, LoanStatusBadge, Money, RepaidBar, moneyClasses, tdClasses, thClasses, useMonthLabel } from './loansUi';
import type { EarlySettlement, Loan } from './loanTypes';
import { LOANS_PATHS, readLoanPath } from './paths';
import { useLoansTranslation } from './useLoansTranslation';

/** `/loans/<id>`: the id comes from the path. */
export function LoanRoutePage() {
  const id = readLoanPath(usePathname());
  return id ? <LoanPage id={id} /> : <NotFoundPage />;
}

/** One loan: summary, the installment schedule, and early settlement (HR, active loans only). */
export function LoanPage({ id }: { id: string }) {
  const { t } = useLoansTranslation();
  const client = useApiClient();
  const permissions = usePermissions();
  const monthLabel = useMonthLabel();
  const dates = useDateFormatters();
  const directory = useEmployeeDirectory();
  const load = useApiLoad(() => loansApi.get(client, id), [client, id]);
  const [local, setLocal] = useState<Loan | null>(null);
  const [settling, setSettling] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);

  if (load.state.status === 'loading') return <LoadingState lines={8} />;
  if (load.state.status === 'failed') return <ApiFailureState failure={load.state.failure} onRetry={load.reload} />;
  const loan = local ?? load.state.data;
  const name = directory.name(loan.employee_id) || t('common.unknownEmployee');
  const maySettle = permissions.can(PERMISSION.loansManage) && canSettle(loan);
  const caption = t('detail.schedule');
  const scheduled = loan.installments.filter((item) => item.status === 'SCHEDULED');

  return (
    <>
      <PageHeader
        title={t('detail.title', { kind: t(`kind.${loan.kind}`), name })}
        subtitle={
          <Link
            href={permissions.can(PERMISSION.loansManage) ? LOANS_PATHS.manage : LOANS_PATHS.mine}
            className="text-primary underline-offset-4 hover:underline"
          >
            {t('detail.back')}
          </Link>
        }
        actions={
          maySettle ? (
            <Button type="button" onClick={() => setSettling(true)}>
              <BadgeCheckIcon aria-hidden="true" />
              {t('settle.open')}
            </Button>
          ) : null
        }
      />
      <Notice text={notice} />
      {loan.status === 'PENDING' && loan.approval_request_id ? (
        <InlineMessage tone="info" className="mb-4">
          {t('detail.waiting')}{' '}
          <Link href={`/requests/${loan.approval_request_id}`} className="underline underline-offset-4">
            {t('detail.openRequest')}
          </Link>
        </InlineMessage>
      ) : null}

      <dl className="mb-6 grid gap-x-6 gap-y-3 rounded-card border border-border bg-card p-4 text-sm sm:grid-cols-2 lg:grid-cols-4">
        <div>
          <dt className="text-muted-foreground">{t('detail.status')}</dt>
          <dd className="mt-1 flex flex-wrap items-center gap-2">
            <LoanStatusBadge status={loan.status} />
            {loan.completed_via ? <span className="text-xs text-muted-foreground">{t(`via.${loan.completed_via}`)}</span> : null}
          </dd>
        </div>
        <div>
          <dt className="text-muted-foreground">{t('detail.amount')}</dt>
          <dd className="font-medium"><Money halalas={loan.principal} unit /></dd>
        </div>
        <div>
          <dt className="text-muted-foreground">{t('detail.plan')}</dt>
          <dd className="font-medium">
            {t('col.times', { n: loan.installment_count })} <Money halalas={regularInstallment(loan)} /> ·{' '}
            {t('detail.from', { month: monthLabel(loan.first_month) })}
          </dd>
        </div>
        <div>
          <dt className="text-muted-foreground">{t('detail.outstanding')}</dt>
          <dd className="font-semibold"><Money halalas={loan.outstanding} unit /></dd>
        </div>
        <div>
          <dt className="text-muted-foreground">{t('detail.paid')}</dt>
          <dd className="font-medium"><Money halalas={loan.repaid} unit /></dd>
        </div>
        <div className="sm:col-span-2 lg:col-span-1">
          <dt className="text-muted-foreground">{t('col.repaid')}</dt>
          <dd className="mt-1"><RepaidBar loan={loan} /></dd>
        </div>
        <div>
          <dt className="text-muted-foreground">{t('detail.note')}</dt>
          <dd>{loan.note ?? '—'}</dd>
        </div>
        {loan.completed_at ? (
          <div>
            <dt className="text-muted-foreground">{t('detail.completedOn')}</dt>
            <dd>{dates.civil(loan.completed_at.slice(0, 10))}</dd>
          </div>
        ) : null}
      </dl>

      <h2 className="mb-2 text-base font-semibold">{caption}</h2>
      <TableRegion label={caption}>
        <table className="w-full text-sm">
          <caption className="sr-only">{caption}</caption>
          <thead className="bg-muted text-muted-foreground">
            <tr>
              <th scope="col" className={thClasses}>{t('col.seq')}</th>
              <th scope="col" className={thClasses}>{t('col.month')}</th>
              <th scope="col" className={moneyClasses}>{t('col.amount')}</th>
              <th scope="col" className={thClasses}>{t('col.status')}</th>
            </tr>
          </thead>
          <tbody>
            {loan.installments.map((item) => (
              <tr key={item.seq} className="border-t border-border">
                <td className={`${tdClasses} tabular-nums`}>{item.seq}</td>
                <th scope="row" className={`${thClasses} font-normal`}>{monthLabel(item.due_month)}</th>
                <td className={moneyClasses}><Money halalas={item.amount} /></td>
                <td className={tdClasses}>
                  <InstallmentBadge status={item.status} />
                  {item.status === 'SCHEDULED' && item.payroll_run_id ? (
                    <span className="block text-xs text-muted-foreground">{t('installment.inRun')}</span>
                  ) : null}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </TableRegion>

      {settling ? (
        <SettleDialog
          loan={loan}
          due={scheduled.filter((item) => !item.payroll_run_id).reduce((sum, item) => sum + item.amount, 0)}
          onClose={() => setSettling(false)}
          onSettled={(result) => {
            setLocal(result.loan);
            setSettling(false);
            setNotice(
              result.left_in_payroll > 0
                ? t('settle.donePartial', { remaining: formatSar(result.left_in_payroll) })
                : t('settle.done'),
            );
          }}
        />
      ) : null}
    </>
  );
}

function SettleDialog({
  loan,
  due,
  onClose,
  onSettled,
}: {
  loan: Loan;
  due: number;
  onClose: () => void;
  onSettled: (result: EarlySettlement) => void;
}) {
  const { t } = useLoansTranslation();
  const client = useApiClient();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const [nothing, setNothing] = useState(false);
  const [conflict, setConflict] = useState<string | null>(null);

  async function submit() {
    setSaving(true);
    setFailure(null);
    setConflict(null);
    const outcome = await callApi(() => loansApi.settle(client, loan.id));
    setSaving(false);
    if (outcome.ok) {
      onSettled(outcome.data);
      return false;
    }
    const conflictKey = payrollConflictKey(outcome.failure);
    if (outcome.failure.details.some((detail) => detail.code === 'NOTHING_TO_SETTLE')) setNothing(true);
    else if (conflictKey) setConflict(conflictKey);
    else setFailure(outcome.failure);
    return false;
  }

  return (
    <FormDialog
      title={t('settle.title')}
      description={
        <>
          {t('settle.hint')} <Money halalas={due} unit />
        </>
      }
      saving={saving}
      failure={failure}
      hasErrors={false}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('settle.confirm')}
    >
      <p className="text-sm text-muted-foreground">{t('settle.outside')}</p>
      {nothing ? (
        <InlineMessage tone="warning" role="alert">
          {t('settle.nothing')}
        </InlineMessage>
      ) : null}
      {conflict ? (
        <InlineMessage tone="warning" role="alert">
          {t(conflict)}
        </InlineMessage>
      ) : null}
    </FormDialog>
  );
}
