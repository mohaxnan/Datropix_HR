import { ChevronDownIcon, InfoIcon, PencilIcon, WalletIcon } from 'lucide-react';
import { type ReactNode, useId, useState } from 'react';
import { ApiFailureState, EmptyState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage, focusRingClasses } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { cn } from '@/lib/utils';
import type { Loan } from '@/modules/loans/loanTypes';
import { useLoanTypeName } from '@/modules/loans/useLoanTypeName';
import { useLoansTranslation } from '@/modules/loans/useLoansTranslation';
import { useMonthLabel, useMyEmployee } from '@/modules/time/timeUi';
import type { Payslip } from '../../payrollTypes';
import { Sar } from '../../payrollUi';
import { RiyalText } from '../../RiyalText';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import type { DrawerPerson } from '../AmountDrawer';
import type { RunMonth } from '../runMonth';
import { PersonHead, SideDrawer, Steps } from '../SideDrawer';
import { type FirstChange, LoanDetails } from './LoanDetails';
import { OriginalRequest } from './OriginalRequest';
import { loanTotal } from './loanItems';
import { keyOf } from './loanPlan';
import { inTrial, isOver, isRunning, loanInRun, paysOut, putOff, readLoans } from './runLoans';
import { useLoanTitle } from './useLoanTitle';
import '@/modules/payroll/words/run';

/** How one loan is opened: its first tab, and a change of this month that was asked for on its card. */
interface Opened {
  id: string;
  tab: 'info' | 'schedule';
  first: FirstChange | null;
}

/**
 * What the loans of one person take in this run (T-0279 S2): the total, a card for each loan, and from it the loan itself with
 * its whole schedule. The amounts are the server's: the total from the payslip, the rest from the loans.
 */
export function LoanDrawer({
  month,
  person,
  payslip,
  before,
  after,
  onPerson,
  back = false,
  onClose,
}: {
  month: RunMonth;
  person: DrawerPerson;
  payslip: Payslip;
  /** The people beside him whose loans this run takes, in the order of the table. */
  before: string | null;
  after: string | null;
  onPerson: ((id: string) => void) | null;
  back?: boolean;
  onClose: () => void;
}) {
  const { t } = usePayrollTranslation();
  const { t: tLoans } = useLoansTranslation();
  const typeName = useLoanTypeName();
  const client = useApiClient();
  const { can } = usePermissions();
  const me = useMyEmployee();
  const { run } = month;
  const [opened, setOpened] = useState<Opened | null>(null);
  const { state, reload, setData } = useApiLoad(() => readLoans(client, person.id), [client, person.id]);
  const loans = state.status === 'ready' ? state.data.filter((loan) => loan.employee_id === person.id) : [];
  const running = loans.filter((loan) => isRunning(loan, run));
  const over = loans.filter((loan) => isOver(loan) && !running.includes(loan));
  const payouts = loans.filter((loan) => paysOut(loan, run, payslip));
  const total = loanTotal(payslip);
  const titleOf = useLoanTitle(running);
  // Until it is known whose loan it is, nothing is offered: nobody changes his own.
  const own = me.state.status === 'ready' && me.state.data.employee_id === person.id;
  const editable = month.loansOpen && can(PERMISSION.loansManage) && me.state.status === 'ready' && !own;
  const current = loans.find((loan) => loan.id === opened?.id);
  const changed = (next: Loan) => {
    if (state.status === 'ready') setData(state.data.map((loan) => (loan.id === next.id ? next : loan)));
  };
  return (
    <SideDrawer title={t('runLoans.drawer')} back={back} onClose={onClose}>
      <PersonHead name={person.name} code={person.code} job={person.job}>
        {onPerson ? <Steps onPrevious={before ? () => onPerson(before) : null} onNext={after ? () => onPerson(after) : null} /> : null}
      </PersonHead>
      <div className="rounded-card bg-muted px-4 py-5 text-center">
        <p className="text-sm text-muted-foreground">{t('runLoans.total')}</p>
        <p className={cn('mt-1 text-xl font-bold', total > 0 && 'text-danger-fg')}>
          <Sar halalas={-total} signed={total > 0} unit />
        </p>
      </div>
      {month.loansOpen && run.needs_recalculation ? <InlineMessage tone="warning">{t('runLoans.outdated')}</InlineMessage> : null}
      {state.status === 'loading' ? <LoadingState lines={6} /> : null}
      {state.status === 'failed' ? <ApiFailureState failure={state.failure} onRetry={reload} /> : null}
      {state.status === 'ready' && running.length + over.length + payouts.length === 0 ? <EmptyState icon={WalletIcon} title={t('runLoans.none')} description={t('runLoans.noneHint')} /> : null}
      {me.state.status === 'failed' && month.loansOpen && can(PERMISSION.loansManage) && running.length > 0 ? (
        <InlineMessage tone="warning">
          <p>{t('runLoans.meFailed')}</p>
          <Button type="button" size="sm" variant="outline" className="mt-2 max-md:h-11" onClick={me.reload}>
            {t('trail.retry')}
          </Button>
        </InlineMessage>
      ) : null}
      {own && month.loansOpen && can(PERMISSION.loansManage) && running.length > 0 ? <InlineMessage>{tLoans('refused.OWN_LOAN')}</InlineMessage> : null}
      {month.loansOpen && !can(PERMISSION.loansManage) && running.length > 0 ? <InlineMessage>{t('runLoans.noRight')}</InlineMessage> : null}
      {payouts.length > 0 ? <Payouts loans={payouts} run={run} payslip={payslip} onOpen={(id) => setOpened({ id, tab: 'info', first: null })} /> : null}
      {running.map((loan) => (
        <LoanCard key={loan.id} loan={loan} title={titleOf(loan)} putOff={putOff(loan, run, payslip)} month={month} own={own} editable={editable && loan.stage === 'REPAYING'} onOpen={(tab, first) => setOpened({ id: loan.id, tab, first: first ?? null })} />
      ))}
      {over.length > 0 ? (
        <Folded title={t(over.some(({ stage }) => stage === 'FORGIVEN') ? 'runLoans.overForgiven' : 'runLoans.over', { count: over.length })}>
          <ul className="flex flex-col gap-2">
            {over.map((loan) => (
              <li key={loan.id}>
                <button
                  type="button"
                  aria-haspopup="dialog"
                  className={cn('flex min-h-11 w-full cursor-pointer items-center justify-between gap-3 rounded-input border border-border px-3.5 py-2 text-start hover:bg-accent', focusRingClasses)}
                  onClick={() => setOpened({ id: loan.id, tab: 'info', first: null })}
                >
                  <span>
                    {typeName(loan)} · {tLoans(`stage.${loan.stage}`)}
                  </span>
                  <Sar halalas={loan.principal} unit />
                </button>
              </li>
            ))}
          </ul>
        </Folded>
      ) : null}
      {opened && current ? (
        <LoanDetails
          key={opened.id}
          loan={current}
          run={run}
          whose={
            <>
              <PersonHead name={person.name} code={person.code} job={person.job} />
              {titleOf(current) === typeName(current) ? null : (
                <p className="font-semibold">
                  <RiyalText>{titleOf(current)}</RiyalText>
                </p>
              )}
            </>
          }
          name={person.name}
          own={own}
          editable={editable && current.stage === 'REPAYING'}
          firstTab={opened.tab}
          first={opened.first}
          onLoan={changed}
          onSaved={month.onLoanChanged}
          onClose={() => setOpened(null)}
        />
      ) : null}
    </SideDrawer>
  );
}

/** Loans this run pays to the employee, and those that wait for a run: money for him, never a part of what is taken. */
function Payouts({ loans, run, payslip, onOpen }: { loans: readonly Loan[]; run: RunMonth['run']; payslip: Payslip; onOpen: (id: string) => void }) {
  const { t } = usePayrollTranslation();
  const typeName = useLoanTypeName();
  const dates = useDateFormatters();
  const heading = useId();
  return (
    <section aria-labelledby={heading} className="rounded-card border border-border px-4 py-3.5 text-sm">
      <h3 id={heading} className="text-base font-semibold">
        {t('runLoans.payout.title')}
      </h3>
      <ul className="divide-y divide-border">
        {loans.map((loan) => (
          <li key={loan.id} data-payout={loan.id} className="py-2.5 last:pb-0">
            <div className="flex items-center justify-between gap-3">
              <button
                type="button"
                aria-haspopup="dialog"
                aria-label={t('runLoans.detailsOf', { name: typeName(loan) })}
                className={cn('inline-flex min-h-8 cursor-pointer items-center gap-2 rounded-input text-start hover:bg-accent max-md:min-h-11', focusRingClasses)}
                onClick={() => onOpen(loan.id)}
              >
                <InfoIcon className="size-5 shrink-0" aria-hidden="true" />
                {typeName(loan)}
              </button>
              <span className="font-semibold">
                <Sar halalas={loan.principal} unit />
              </span>
            </div>
            <p className="mt-1 text-muted-foreground">
              {inTrial(loan, run, payslip) ? t('runLoans.payout.trial') : loan.disbursement ? t('runLoans.payout.paid', { date: dates.civil(loan.disbursement.paid_on) }) : t(loan.payout_run_id === run.id ? 'runLoans.payout.inRun' : 'runLoans.payout.waits')}
            </p>
          </li>
        ))}
      </ul>
    </section>
  );
}

function LoanCard({ loan, title, putOff: left, month, own, editable, onOpen }: { loan: Loan; /** Its kind, and what tells it from another of the same kind. */ title: string; putOff: ReturnType<typeof putOff>; month: RunMonth; own: boolean; editable: boolean; onOpen: (tab: Opened['tab'], first?: FirstChange) => void }) {
  const { t } = usePayrollTranslation();
  const typeName = useLoanTypeName();
  const monthLabel = useMonthLabel();
  const heading = useId();
  const { monthsLeft, monthly, late, due, skipped } = loanInRun(loan, month.run);
  const facts: Array<[label: string, value: ReactNode]> = [
    [t('runLoans.kind'), typeName(loan)],
    [t('runLoans.monthsLeft'), t('runLoans.months', { count: monthsLeft })],
    [t('runLoans.left'), <Sar key="open" halalas={loan.outstanding} unit />],
    [t('runLoans.monthly'), <Sar key="monthly" halalas={monthly} unit />],
    [t('runLoans.late'), late.length > 0 ? t('runLoans.lateFrom', { months: late.map(monthLabel).join(t('common.comma')) }) : t('runLoans.no')],
  ];
  return (
    <section aria-labelledby={heading} data-loan={loan.id} className="rounded-card border border-border px-4 py-3.5 text-sm">
      <div className="flex flex-wrap items-center gap-2">
        <button
          type="button"
          aria-haspopup="dialog"
          aria-label={t('runLoans.detailsOf', { name: title })}
          className={cn('inline-flex size-8 cursor-pointer items-center justify-center rounded-input hover:bg-accent max-md:size-11', focusRingClasses)}
          onClick={() => onOpen('info')}
        >
          <InfoIcon className="size-5" aria-hidden="true" />
        </button>
        <h3 id={heading} className="text-base font-semibold">
          <RiyalText>{title}</RiyalText>
        </h3>
        {skipped ? <span className="rounded-badge bg-chip-neutral px-2.5 py-0.5 text-xs">{t('runLoans.state.skipped')}</span> : null}
      </div>
      <dl className="mt-2 flex flex-col gap-2.5">
        {facts.map(([label, value]) => (
          <div key={label} className="flex items-baseline justify-between gap-4">
            <dt className="text-muted-foreground">{label}</dt>
            <dd className="text-end">{value}</dd>
          </div>
        ))}
      </dl>
      {left ? <p className="mt-2.5">{t(left === 'all' ? 'runLoans.putOff' : 'runLoans.putOffPart')}</p> : null}
      {editable ? (
        <div className="mt-3.5 grid grid-cols-2 gap-2">
          {due ? (
            <Button type="button" variant="outline" className="h-11 px-2" aria-haspopup="dialog" onClick={() => onOpen('schedule', { kind: 'skip', month: due.due_month, row: keyOf(due) })}>
              {t('runLoans.skipThis')}
            </Button>
          ) : skipped?.can_undo ? (
            <Button type="button" variant="outline" className="h-11 px-2" aria-haspopup="dialog" onClick={() => onOpen('schedule', { kind: 'undo', month: skipped.month, skipId: skipped.id })}>
              {t('runLoans.undoThis')}
            </Button>
          ) : null}
          <Button type="button" variant="outline" className="h-11 px-2" aria-haspopup="dialog" onClick={() => onOpen('schedule')}>
            <PencilIcon aria-hidden="true" />
            {t('runLoans.edit')}
          </Button>
        </div>
      ) : (
        <Button type="button" variant="outline" className="mt-3.5 h-11 w-full" aria-haspopup="dialog" onClick={() => onOpen('schedule')}>
          {t('runLoans.schedule')}
        </Button>
      )}
      <div className="mt-3.5 border-t border-border">
        <Folded title={t('runLoans.request.title')} bare>
          <OriginalRequest loan={loan} own={own} />
        </Folded>
      </div>
    </section>
  );
}

/** Read only when it is opened. */
function Folded({ title, bare = false, children }: { title: string; bare?: boolean; children: ReactNode }) {
  const [open, setOpen] = useState(false);
  const id = useId();
  return (
    <div className={cn('text-sm', !bare && 'rounded-card border border-border px-4')}>
      <button type="button" aria-expanded={open} aria-controls={id} className={cn('flex min-h-11 w-full cursor-pointer items-center justify-between gap-3 text-start font-semibold', focusRingClasses)} onClick={() => setOpen(!open)}>
        {title}
        <ChevronDownIcon className={cn('size-4 shrink-0', open && 'rotate-180')} aria-hidden="true" />
      </button>
      <div id={id} hidden={!open} className="pb-3">
        {open ? children : null}
      </div>
    </div>
  );
}
