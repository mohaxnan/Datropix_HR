import { PencilIcon } from 'lucide-react';
import type { ReactNode } from 'react';
import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { TableRegion } from '@/modules/approvals/approvalsUi';
import { type PayoutRun, freeInstallments, paidByRun, payoutWayChange, regularInstallment, startsAfterRun, toPayOut, wasPaidOut } from './loansModel';
import { InstallmentStateBadge, LoanStageBadge, Money, RepaidBar, moneyClasses, tdClasses, thClasses, useMonthLabel } from './loansUi';
import type { Loan, LoanInstallment, LoanPayoutEntry } from './loanTypes';
import { PayoutRunText } from './PayoutWay';
import { useLoansTranslation } from './useLoansTranslation';

/** What the stage means for this person, and who takes the next step when it is not them. */
export function StageNote({ loan, own, run }: { loan: Loan; own: boolean; run: PayoutRun }) {
  const { t } = useLoansTranslation();
  const monthLabel = useMonthLabel();
  const { can } = usePermissions();
  const acts = can(PERMISSION.loansManage) || can(PERMISSION.loansDisburse);

  if (loan.stage === 'AWAITING_APPROVAL') {
    return loan.approval_request_id ? (
      <InlineMessage tone="info" className="mb-4">
        {t('detail.waiting')}{' '}
        <Link href={`/requests/${loan.approval_request_id}`} className="underline underline-offset-4">
          {t('detail.openRequest')}
        </Link>
      </InlineMessage>
    ) : null;
  }
  // The run pays it: nobody is told to pay it by hand.
  if (paidByRun(loan)) {
    const text = own && !acts ? 'own' : !run ? 'next' : !run.known ? 'unknown' : run.open ? 'open' : 'sent';
    return (
      <InlineMessage tone="info" className="mb-4">
        {t(`awaitingPayout.inRun.${text}`, { month: run?.known ? monthLabel(run.month) : '' })}
      </InlineMessage>
    );
  }
  if (loan.stage === 'AWAITING_PAYOUT') {
    const who = own ? (acts ? 'ownStaff' : 'own') : can(PERMISSION.loansDisburse) ? 'staff' : 'reader';
    return (
      <InlineMessage tone="warning" className="mb-4">
        {t(`awaitingPayout.${who}`)}
      </InlineMessage>
    );
  }
  if (loan.stage !== 'REPAYING' || !can(PERMISSION.loansManage)) return null;
  const text = own ? 'repaying.ownStaff' : freeInstallments(loan).length === 0 ? 'repaying.allInRun' : null;
  return text ? (
    <InlineMessage tone="info" className="mb-4">
      {t(text)}
    </InlineMessage>
  ) : null;
}

function Fact({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div>
      <dt className="text-muted-foreground">{label}</dt>
      <dd className="mt-1 font-medium">{children}</dd>
    </div>
  );
}

const factsClasses = 'grid gap-x-6 gap-y-3 rounded-card border border-border bg-card p-4 text-sm sm:grid-cols-2 lg:grid-cols-4';

/** Stage, amounts and the next installment, all as the server returns them. */
export function LoanFacts({ loan }: { loan: Loan }) {
  const { t } = useLoansTranslation();
  const monthLabel = useMonthLabel();
  const dates = useDateFormatters();
  const unpaid = toPayOut(loan);
  return (
    <dl className={`mb-6 ${factsClasses}`}>
      <Fact label={t('detail.stage')}>
        <span className="flex flex-wrap items-center gap-2">
          <LoanStageBadge stage={loan.stage} />
          {loan.completed_via ? <span className="text-xs font-normal text-muted-foreground">{t(`via.${loan.completed_via}`)}</span> : null}
        </span>
      </Fact>
      <Fact label={t('detail.amount')}>
        <Money halalas={loan.principal} unit />
      </Fact>
      <Fact label={t('detail.plan')}>
        {t('col.times', { count: loan.installment_count })} <Money halalas={regularInstallment(loan)} /> · {t('detail.from', { month: monthLabel(loan.first_month) })}
      </Fact>
      <Fact label={t(unpaid === null ? 'detail.outstanding' : 'detail.toPayOut')}>
        <Money halalas={unpaid ?? loan.outstanding} unit />
      </Fact>
      {loan.in_payroll > 0 ? (
        <Fact label={t('detail.inPayroll')}>
          <Money halalas={loan.in_payroll} unit />
        </Fact>
      ) : null}
      {loan.stage === 'REPAYING' && loan.next_installment ? (
        <Fact label={t('detail.next')}>
          <Money halalas={loan.next_installment.amount} unit /> · {monthLabel(loan.next_installment.due_month)}
        </Fact>
      ) : null}
      <Fact label={t('detail.paid')}>
        <Money halalas={loan.repaid} unit />
        {wasPaidOut(loan) ? <RepaidBar loan={loan} /> : null}
      </Fact>
      {loan.forgiven ? (
        <Fact label={t('forgiven.label')}>
          <Money halalas={loan.forgiven} unit />
          <span className="block text-xs font-normal text-muted-foreground">{t('col.forgivenNotRepaid')}</span>
        </Fact>
      ) : null}
      <Fact label={t('detail.note')}>{loan.note ?? '—'}</Fact>
      {loan.completed_at ? <Fact label={t(loan.stage === 'FORGIVEN' ? 'detail.closedOn' : 'detail.completedOn')}>{dates.instant(loan.completed_at)}</Fact> : null}
    </dl>
  );
}

/** Date, method and reference of one payout entry in a line. */
function EntryLine({ entry }: { entry: LoanPayoutEntry }) {
  const { t } = useLoansTranslation();
  const dates = useDateFormatters();
  return (
    <p>
      <bdi>{dates.civil(entry.paid_on)}</bdi> · {t(`method.${entry.method}`)} · {entry.reference ? <bdi dir="ltr" className="inline-block">{entry.reference}</bdi> : t('correct.noReference')}
    </p>
  );
}

/** What was recorded first and every correction with its reason, oldest first. */
function Corrections({ paid }: { paid: NonNullable<Loan['disbursement']> }) {
  const { t } = useLoansTranslation();
  const dates = useDateFormatters();
  if (!paid.corrections?.length) return null;
  return (
    <div className="mt-2 text-sm">
      <p>{t('correct.was')}</p>
      <details className="mt-1">
        <summary className="cursor-pointer font-medium text-primary">{t('correct.history')}</summary>
        <ol className="mt-2 flex flex-col gap-3 border-s border-border ps-4">
          {paid.first_entry ? (
            <li>
              <p className="font-medium">{t('correct.first', { date: dates.instant(paid.recorded_at) })}</p>
              <EntryLine entry={paid.first_entry} />
            </li>
          ) : null}
          {paid.corrections.map((item, index) => (
            <li key={index}>
              <p className="font-medium">{t('correct.on', { date: dates.instant(item.corrected_at) })}</p>
              <EntryLine entry={item} />
              <p className="text-muted-foreground">{t('change.because', { reason: item.reason })}</p>
            </li>
          ))}
        </ol>
      </details>
    </div>
  );
}

/**
 * How the loan is paid out, and the recorded payout. A loan from before payouts were recorded says that there is no record.
 * `onCorrect` is null when this person may not correct it, `change` while it is not known whose loan it is.
 */
export function PayoutFacts({ loan, run, change, onChangeWay, onCorrect }: { loan: Loan; run: PayoutRun; change: ReturnType<typeof payoutWayChange> | null; onChangeWay: () => void; onCorrect: (() => void) | null }) {
  const { t } = useLoansTranslation();
  const dates = useDateFormatters();
  const monthLabel = useMonthLabel();
  const paid = loan.disbursement;
  const waits = loan.stage === 'AWAITING_APPROVAL' || loan.stage === 'AWAITING_PAYOUT';
  if (!paid && !(waits && loan.payout_way) && !wasPaidOut(loan)) return null;
  const why = paid && loan.payout_way === 'IN_RUN' ? 'paid' : change?.why;
  const way =
    loan.payout_way && (paid || waits) ? (
      <>
        <Fact label={t('payout.way.label')}>{t(`payout.way.${loan.payout_way}`)}</Fact>
        {loan.payout_due_on ? (
          <Fact label={t('payout.due')}>
            {dates.civil(loan.payout_due_on)}
            {paid ? null : <span className="block text-sm text-muted-foreground">{t('payout.notPaid')}</span>}
          </Fact>
        ) : null}
        {loan.payout_way === 'IN_RUN' && loan.stage !== 'AWAITING_APPROVAL' ? (
          <Fact label={t('payout.way.run')}>
            <PayoutRunText loan={loan} run={run} />
          </Fact>
        ) : null}
      </>
    ) : null;
  return (
    <section aria-labelledby="loan-payout" className="mb-6">
      <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
        <h2 id="loan-payout" className="text-base font-semibold">
          {t('payout.section')}
        </h2>
        {paid && onCorrect ? (
          <Button type="button" size="sm" variant="outline" onClick={onCorrect}>
            <PencilIcon aria-hidden="true" />
            {t('correct.open')}
          </Button>
        ) : null}
        {change?.may ? (
          <Button type="button" size="sm" variant="outline" className="max-md:h-11" onClick={onChangeWay}>
            <PencilIcon aria-hidden="true" />
            {t('payout.way.change')}
          </Button>
        ) : null}
      </div>
      {paid ? (
        <dl className={factsClasses}>
          {way}
          <Fact label={t('payment.date')}>{dates.civil(paid.paid_on)}</Fact>
          <Fact label={t('payment.method')}>{t(`method.${paid.method}`)}</Fact>
          <Fact label={t('payment.reference')}>{paid.reference ? <bdi dir="ltr">{paid.reference}</bdi> : '—'}</Fact>
          <Fact label={t('payout.recordedAt')}>{dates.instant(paid.recorded_at)}</Fact>
          {paid.note ? <Fact label={t('payment.note')}>{paid.note}</Fact> : null}
        </dl>
      ) : way ? (
        <dl className={factsClasses}>{way}</dl>
      ) : (
        <p className="text-sm text-muted-foreground">{t('payout.noRecord')}</p>
      )}
      {why ? <p className="mt-2 text-sm text-muted-foreground">{t(`payout.way.why.${why}`, { month: run?.known ? monthLabel(run.month) : '' })}</p> : null}
      {paid ? <Corrections paid={paid} /> : null}
    </section>
  );
}

function ScheduleTable({ caption, rows }: { caption: string; rows: readonly LoanInstallment[] }) {
  const { t } = useLoansTranslation();
  const monthLabel = useMonthLabel();
  return (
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
          {rows.map((item) => (
            <tr key={item.seq} className="border-t border-border">
              <td className={`${tdClasses} tabular-nums`}>{item.seq}</td>
              <th scope="row" className={`${thClasses} font-normal`}>{monthLabel(item.due_month)}</th>
              <td className={moneyClasses}><Money halalas={item.amount} /></td>
              <td className={tdClasses}><InstallmentStateBadge installment={item} /></td>
            </tr>
          ))}
        </tbody>
      </table>
    </TableRegion>
  );
}

/** The schedule in force; installments that a later plan replaced are kept apart, closed. */
export function Schedule({ loan, run }: { loan: Loan; run: PayoutRun }) {
  const { t } = useLoansTranslation();
  const monthLabel = useMonthLabel();
  const month = run?.known ? run.month : null;
  const replaced = loan.installments.filter((item) => item.state === 'RESCHEDULED');
  const current = loan.installments.filter((item) => item.state !== 'RESCHEDULED');
  return (
    <section className="mb-6">
      <h2 className="mb-2 text-base font-semibold">{t('detail.schedule')}</h2>
      {startsAfterRun(loan, month) ? <InlineMessage className="mb-3">{month ? t('payout.way.startsAfterMonth', { month: monthLabel(month) }) : t('payout.way.startsAfter')}</InlineMessage> : null}
      <ScheduleTable caption={t('detail.schedule')} rows={current} />
      {replaced.length > 0 ? (
        <details className="mt-3">
          <summary className="cursor-pointer text-sm font-medium text-primary">{t('detail.replaced')}</summary>
          <div className="mt-2">
            <ScheduleTable caption={t('detail.replaced')} rows={replaced} />
          </div>
        </details>
      ) : null}
    </section>
  );
}
