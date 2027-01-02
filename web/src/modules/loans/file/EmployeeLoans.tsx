import { EyeIcon, HandCoinsIcon, PencilIcon, PlusIcon } from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { ThemeScopeProvider } from '@/lib/themeScope';
import { TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { RiyalText } from '@/modules/payroll/RiyalText';
import { firstMonthOf } from '@/modules/payroll/run/loans/loanPlan';
import { readLoans } from '@/modules/payroll/run/loans/runLoans';
import { useLoanTitle } from '@/modules/payroll/run/loans/useLoanTitle';
import { PersonHead } from '@/modules/payroll/run/SideDrawer';
import type { DirectoryEmployee } from '@/modules/people/employeeDirectory';
import { useMonthLabel, useMyEmployee } from '@/modules/time/timeUi';
import { wasPaidOut } from '../loansModel';
import { ForgivenLine, LoanStageBadge, Money, moneyClasses, tdClasses, thClasses } from '../loansUi';
import type { Loan } from '../loanTypes';
import { RequestLoanDialog } from '../RequestLoanDialog';
import { useLoanTypeName } from '../useLoanTypeName';
import { useLoansTranslation } from '../useLoansTranslation';
import { FileLoan } from './FileLoan';

/** Whose file it is. */
export type FilePerson = Pick<DirectoryEmployee, 'id' | 'full_name_ar' | 'full_name_en' | 'employee_code'> & { active: boolean };

/**
 * The loans of one employee in the pay tab of his file (T-0279 S3): every one with what he paid and what is left, and what
 * the company paid out to him. One is opened in the drawer of the payroll run, where it is changed.
 */
export function EmployeeLoans({ person }: { person: FilePerson }) {
  const { t } = useLoansTranslation();
  const client = useApiClient();
  const pick = usePick();
  const { can } = usePermissions();
  const me = useMyEmployee();
  const known = me.state.status === 'ready';
  const own = me.state.status === 'ready' && me.state.data.employee_id === person.id;
  const reads = can(PERMISSION.loansRead) || (own && can(PERMISSION.loansRequest));
  const { state, reload, setData } = useApiLoad(async () => (reads ? readLoans(client, person.id) : { data: [], response: new Response() }), [client, person.id, reads]);
  const loans = state.status === 'ready' ? state.data : [];
  const titleOf = useLoanTitle(loans);
  const typeName = useLoanTypeName();
  const [opened, setOpened] = useState<string | null>(null);
  const [requesting, setRequesting] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const name = pick(person.full_name_ar, person.full_name_en);
  const mayFile = known && person.active && can(own ? PERMISSION.loansRequest : PERMISSION.loansRequestOnBehalf);
  const manages = can(PERMISSION.loansManage);
  /** Something of a loan can be changed by this reader. */
  const acts = manages || can(PERMISSION.loansForgive);
  const current = loans.find(({ id }) => id === opened);
  const paidOut = loans.filter((loan) => loan.disbursement !== null || loan.stage === 'AWAITING_PAYOUT');
  if (!reads && !mayFile) return null;
  return (
    <section aria-labelledby="file-loans" className="flex flex-col gap-4 rounded-card border border-border p-4">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div>
          <h2 id="file-loans" className="flex items-center gap-2 text-base font-semibold">
            <HandCoinsIcon className="size-4" aria-hidden="true" />
            {t('inFile.title')}
          </h2>
          <p className="text-sm text-muted-foreground">{t('inFile.about')}</p>
        </div>
        {mayFile ? (
          <Button type="button" variant="outline" size="sm" className="max-md:h-11" aria-haspopup="dialog" onClick={() => setRequesting(true)}>
            <PlusIcon aria-hidden="true" />
            {t('inFile.new')}
          </Button>
        ) : null}
      </div>
      <div role="status" className="empty:hidden">
        {notice ? <InlineMessage tone="success">{notice}</InlineMessage> : null}
      </div>
      {me.state.status === 'failed' && acts && loans.length > 0 ? (
        <InlineMessage tone="warning">
          <p>{t('inFile.ownerUnknown')}</p>
          <Button type="button" size="sm" variant="outline" className="mt-2 max-md:h-11" onClick={me.reload}>
            {t('inFile.retry')}
          </Button>
        </InlineMessage>
      ) : null}
      {own && acts && loans.length > 0 ? <InlineMessage>{t('refused.OWN_LOAN')}</InlineMessage> : null}
      {known && !own && !acts && loans.length > 0 ? <p className="text-sm text-muted-foreground">{t('inFile.noRight')}</p> : null}
      {!reads ? <InlineMessage>{t('manage.fileOnly')}</InlineMessage> : null}
      {state.status === 'loading' ? <LoadingState lines={4} /> : null}
      {state.status === 'failed' ? <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={3} /> : null}
      {reads && state.status === 'ready' && loans.length === 0 ? <EmptyState icon={HandCoinsIcon} title={t('inFile.emptyTitle')} description={t('inFile.empty')} headingLevel={3} /> : null}
      {loans.length > 0 ? <LoansTable loans={loans} caption={t('inFile.caption', { name })} titleOf={titleOf} edits={(loan) => known && !own && manages && loan.stage === 'REPAYING'} onOpen={setOpened} /> : null}
      {paidOut.length > 0 ? <Payouts loans={paidOut} caption={t('inFile.payouts.caption', { name })} titleOf={titleOf} /> : null}
      {requesting ? (
        <RequestLoanDialog
          onBehalf={!own}
          ownId={own ? person.id : undefined}
          employee={own ? undefined : person}
          onDoubt={reload}
          onClose={() => setRequesting(false)}
          onCreated={({ repeated }, changed) => {
            setRequesting(false);
            setNotice(t(repeated ? (changed ? 'request.alreadyChanged' : 'request.already') : 'inFile.requested'));
            reload();
          }}
        />
      ) : null}
      {current ? (
        // The drawer is the one of the payroll run, with its look.
        <ThemeScopeProvider value="payroll">
          <FileLoan
            key={current.id}
            loan={current}
            whose={
              <>
                <PersonHead name={name} code={person.employee_code} />
                {titleOf(current) === typeName(current) ? null : (
                  <p className="font-semibold">
                    <RiyalText>{titleOf(current)}</RiyalText>
                  </p>
                )}
              </>
            }
            name={name}
            own={own}
            known={known}
            onLoan={(next) => setData(loans.map((loan) => (loan.id === next.id ? next : loan)))}
            onClose={() => setOpened(null)}
          />
        </ThemeScopeProvider>
      ) : null}
    </section>
  );
}

const COLUMNS = ['kind', 'amount', 'monthly', 'rest', 'repaid', 'first', 'last', 'way', 'status'] as const;
const MONEY: ReadonlySet<string> = new Set(['amount', 'repaid', 'rest', 'monthly']);

function LoansTable({ loans, caption, titleOf, edits, onOpen }: { loans: readonly Loan[]; caption: string; titleOf: (loan: Loan) => string; edits: (loan: Loan) => boolean; onOpen: (id: string) => void }) {
  const { t } = useLoansTranslation();
  const typeName = useLoanTypeName();
  const monthLabel = useMonthLabel();
  const cells = (loan: Loan): Record<Exclude<(typeof COLUMNS)[number], 'kind'>, ReactNode> => {
    const paid = wasPaidOut(loan);
    const ended = loan.stage === 'REJECTED' || loan.stage === 'CANCELLED';
    const money = (halalas: number | null | undefined, known = true) => (known && halalas != null ? <Money halalas={halalas} /> : '—');
    const month = (value: string | null | undefined) => (value && !ended ? monthLabel(value) : '—');
    return {
      amount: money(loan.principal),
      repaid: (
        <>
          {money(loan.repaid, paid)}
          <ForgivenLine loan={loan} />
        </>
      ),
      rest: money(loan.outstanding, paid),
      monthly: money(loan.monthly_amount, !ended),
      first: month(firstMonthOf(loan)),
      last: month(loan.last_deduction_month),
      way: loan.payout_way ? t(`payout.way.${loan.payout_way}`) : '—',
      status: <LoanStageBadge stage={loan.stage} />,
    };
  };
  return (
    <TableRegion label={caption}>
      <table className="stack-table w-full text-sm">
        <caption className="sr-only">{caption}</caption>
        <thead className="bg-muted text-muted-foreground">
          <tr>
            {COLUMNS.map((key) => (
              <th key={key} scope="col" className={MONEY.has(key) ? moneyClasses : thClasses}>
                {t(`inFile.col.${key}`)}
              </th>
            ))}
            <th scope="col" className="sticky end-0 bg-muted px-3 py-2.5">
              <span className="sr-only">{t('inFile.col.actions')}</span>
            </th>
          </tr>
        </thead>
        <tbody>
          {loans.map((loan) => {
            const values = cells(loan);
            const edit = edits(loan);
            return (
              <tr key={loan.id} data-loan={loan.id} className="border-t border-border">
                <th scope="row" className={thClasses}>
                  {typeName(loan)}
                  {loan.note ? <span className="block max-w-60 font-normal text-muted-foreground wrap-anywhere">{loan.note}</span> : null}
                </th>
                {COLUMNS.slice(1).map((key) => (
                  <td key={key} className={MONEY.has(key) ? moneyClasses : tdClasses} data-label={t(`inFile.col.${key}`)}>
                    {values[key as keyof typeof values]}
                  </td>
                ))}
                <td className="bg-background px-3 py-1.5 text-end sm:sticky sm:end-0">
                  <Button type="button" variant="outline" size="icon" className="size-8 max-md:size-11" aria-haspopup="dialog" aria-label={t(edit ? 'inFile.edit' : 'inFile.view', { name: titleOf(loan) })} onClick={() => onOpen(loan.id)}>
                    {edit ? <PencilIcon aria-hidden="true" /> : <EyeIcon aria-hidden="true" />}
                  </Button>
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </TableRegion>
  );
}

/** The money the company paid to him, a row for each loan. */
function Payouts({ loans, caption, titleOf }: { loans: readonly Loan[]; caption: string; titleOf: (loan: Loan) => string }) {
  const { t } = useLoansTranslation();
  const dates = useDateFormatters();
  const wayOf = (loan: Loan) => (loan.payout_way === 'IN_RUN' ? t('payout.way.IN_RUN') : loan.disbursement ? t(`method.${loan.disbursement.method}`) : t('payout.way.OUTSIDE'));
  const heads = [
    [t('inFile.payouts.total'), moneyClasses],
    [t('inFile.payouts.added'), thClasses],
    [t('payout.due'), thClasses],
    [t('inFile.payouts.paidOn'), thClasses],
    [t('inFile.payouts.way'), thClasses],
    [t('inFile.col.status'), thClasses],
  ] as const;
  return (
    <div className="flex flex-col gap-2">
      <h3 className="text-sm font-semibold">{t('inFile.payouts.title')}</h3>
      <TableRegion label={caption}>
        <table className="stack-table w-full text-sm">
          <caption className="sr-only">{caption}</caption>
          <thead className="bg-muted text-muted-foreground">
            <tr>
              <th scope="col" className={thClasses}>
                {t('inFile.col.kind')}
              </th>
              {heads.map(([label, className]) => (
                <th key={label} scope="col" className={className}>
                  {label}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {loans.map((loan) => (
              <tr key={loan.id} className="border-t border-border">
                <th scope="row" className={thClasses}>
                  <RiyalText>{titleOf(loan)}</RiyalText>
                </th>
                <td className={moneyClasses} data-label={t('inFile.payouts.total')}>
                  <Money halalas={loan.principal} />
                </td>
                <td className={tdClasses} data-label={t('inFile.payouts.added')}>
                  {dates.instant(loan.created_at)}
                </td>
                <td className={tdClasses} data-label={t('payout.due')}>
                  {loan.payout_due_on ? dates.civil(loan.payout_due_on) : '—'}
                  {loan.payout_due_on && !loan.disbursement && (loan.status === 'PENDING' || loan.status === 'ACTIVE') ? <span className="block text-xs text-muted-foreground">{t('payout.notPaid')}</span> : null}
                </td>
                <td className={tdClasses} data-label={t('inFile.payouts.paidOn')}>
                  {loan.disbursement ? dates.civil(loan.disbursement.paid_on) : '—'}
                </td>
                <td className={tdClasses} data-label={t('inFile.payouts.way')}>
                  {wayOf(loan)}
                </td>
                <td className={tdClasses} data-label={t('inFile.col.status')}>
                  {t(loan.disbursement ? 'inFile.payouts.paid' : 'inFile.payouts.waits')}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </TableRegion>
    </div>
  );
}
