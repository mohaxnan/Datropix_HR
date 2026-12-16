import { BadgeCheckIcon, HandCoinsIcon } from 'lucide-react';
import { useState } from 'react';
import { mayListRoute } from '@/app/routePermissions';
import { Link, usePathname } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { callApi, useApiLoad } from '@/lib/apiResult';
import { usePermissions } from '@/lib/permissions';
import { FormDialog, Notice } from '@/modules/approvals/approvalsUi';
import { NotFoundPage } from '@/modules/home/NotFoundPage';
import { formatSar } from '@/modules/payroll/payrollModel';
import { useEmployeeDirectory, useMyEmployee } from '@/modules/time/timeUi';
import { loansApi } from './loansApi';
import { LoanFacts, PayoutFacts, Schedule, StageNote } from './LoanSections';
import { freeInstallments, loanActions } from './loansModel';
import { Money, useMonthLabel } from './loansUi';
import type { EarlySettlement, Loan } from './loanTypes';
import { LOANS_PATHS, readLoanPath } from './paths';
import { PayoutDialog } from './PayoutDialog';
import { useLoanSave } from './useLoanSave';
import { useLoansTranslation } from './useLoansTranslation';

/** `/loans/<id>`: the id comes from the path. */
export function LoanRoutePage() {
  const id = readLoanPath(usePathname());
  return id ? <LoanPage id={id} /> : <NotFoundPage />;
}

/** One loan: where it stands, what can be done about it, the summary, the payout and the schedule. */
export function LoanPage({ id }: { id: string }) {
  const client = useApiClient();
  const load = useApiLoad(() => loansApi.get(client, id), [client, id]);
  if (load.state.status === 'loading') return <LoadingState lines={8} />;
  if (load.state.status === 'failed') return <ApiFailureState failure={load.state.failure} onRetry={load.reload} />;
  return <LoanView key={id} loan={load.state.data} onChange={load.setData} />;
}

type OpenDialog = 'disburse' | 'settle';

function LoanView({ loan, onChange }: { loan: Loan; onChange: (loan: Loan) => void }) {
  const { t } = useLoansTranslation();
  const client = useApiClient();
  const permissions = usePermissions();
  const monthLabel = useMonthLabel();
  const directory = useEmployeeDirectory();
  const me = useMyEmployee();
  const [dialog, setDialog] = useState<OpenDialog | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const name = directory.name(loan.employee_id) || t('common.unknownEmployee');
  // Until it is known whose loan this is, nothing is offered: nobody acts on their own loan.
  const known = me.state.status !== 'loading';
  const own = me.state.status === 'ready' && me.state.data.employee_id === loan.employee_id;
  const actions = loanActions(loan, { own, can: permissions.can });
  const staffList = !own && mayListRoute(LOANS_PATHS.manage, permissions.can);
  const close = () => setDialog(null);

  /** The loan as it is now, behind the open dialog. */
  async function readAgain() {
    const outcome = await callApi(() => loansApi.get(client, loan.id));
    if (outcome.ok) onChange(outcome.data);
  }

  function saved(next: Loan, text: string) {
    onChange(next);
    close();
    setNotice(text);
  }

  function paidOut(next: Loan) {
    const before = freeInstallments(loan)[0]?.due_month;
    const first = freeInstallments(next)[0]?.due_month;
    const moved = before && first && before !== first;
    saved(next, moved ? t('payout.doneMoved', { from: monthLabel(before), to: monthLabel(first) }) : t('payout.done'));
  }

  return (
    <>
      <PageHeader
        title={t('detail.title', { kind: t(`kind.${loan.kind}`), name })}
        subtitle={
          <Link href={staffList ? LOANS_PATHS.manage : LOANS_PATHS.mine} className="text-primary underline-offset-4 hover:underline">
            {staffList ? t('detail.back') : t('detail.backMine')}
          </Link>
        }
        actions={
          known ? (
            <>
              {actions.disburse ? (
                <Button type="button" onClick={() => setDialog('disburse')}>
                  <HandCoinsIcon aria-hidden="true" />
                  {t('payout.open')}
                </Button>
              ) : null}
              {actions.settle ? (
                <Button type="button" variant="outline" onClick={() => setDialog('settle')}>
                  <BadgeCheckIcon aria-hidden="true" />
                  {t('settle.open')}
                </Button>
              ) : null}
            </>
          ) : null
        }
      />
      <Notice text={notice} />
      {known ? <StageNote loan={loan} own={own} /> : null}
      <LoanFacts loan={loan} />
      <PayoutFacts loan={loan} />
      <Schedule loan={loan} />

      {dialog === 'disburse' ? (
        <PayoutDialog loan={loan} name={name} onClose={close} onSaved={paidOut} onRefused={() => void readAgain()} />
      ) : null}
      {dialog === 'settle' ? (
        <SettleDialog
          loan={loan}
          onClose={close}
          onRefused={() => void readAgain()}
          onSettled={({ loan: next }) =>
            saved(next, next.in_payroll > 0 ? t('settle.donePartial', { remaining: formatSar(next.in_payroll) }) : t('settle.done'))
          }
        />
      ) : null}
    </>
  );
}

function SettleDialog({
  loan,
  onClose,
  onSettled,
  onRefused,
}: {
  loan: Loan;
  onClose: () => void;
  onSettled: (result: EarlySettlement) => void;
  onRefused: () => void;
}) {
  const { t } = useLoansTranslation();
  const client = useApiClient();
  const { saving, refused, failure, save } = useLoanSave({ fields: [], onRefused });

  return (
    <FormDialog
      title={t('settle.title')}
      description={t('settle.hint')}
      saving={saving}
      failure={failure}
      hasErrors={false}
      onClose={onClose}
      onSubmit={() => save(() => loansApi.settle(client, loan.id), onSettled)}
      submitLabel={t('settle.confirm')}
    >
      <BalanceLines loan={loan} />
      <p className="text-sm text-muted-foreground">{t('settle.outside')}</p>
      {refused ? (
        <InlineMessage tone="warning" role="alert">
          {t(refused)}
        </InlineMessage>
      ) : null}
    </FormDialog>
  );
}

/** What is left, and the part of it that a calculated run already holds: both as the server gives them. */
function BalanceLines({ loan }: { loan: Loan }) {
  const { t } = useLoansTranslation();
  return (
    <dl className="flex flex-col gap-1 text-sm">
      <div className="flex justify-between gap-4">
        <dt className="text-muted-foreground">{t('detail.outstanding')}</dt>
        <dd className="font-medium"><Money halalas={loan.outstanding} unit /></dd>
      </div>
      {loan.in_payroll > 0 ? (
        <div className="flex justify-between gap-4">
          <dt className="text-muted-foreground">{t('detail.inPayroll')}</dt>
          <dd className="font-medium"><Money halalas={loan.in_payroll} unit /></dd>
        </div>
      ) : null}
    </dl>
  );
}
