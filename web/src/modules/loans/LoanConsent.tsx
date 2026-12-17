import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { formatSar } from '@/modules/payroll/payrollModel';
import { percentOf } from './loansModel';
import { useMonthLabel } from './loansUi';
import type { LoanConsentCheck, LoanPreview, LoanStage } from './loanTypes';
import { LOAN_PAPERS_ID } from './paths';
import { useLoansTranslation } from './useLoansTranslation';

/** On the page of the loan: to the section with the signed papers, also from a dialog that closes first. */
export function goToPapers() {
  // After the closing dialog has given the focus back to the button that opened it.
  window.setTimeout(() => {
    const section = document.getElementById(LOAN_PAPERS_ID);
    section?.scrollIntoView({ block: 'center' });
    section?.focus({ preventScroll: true });
  }, 60);
}

/**
 * Whether the employee's consent to the deduction is needed and there (T-0228): what his loans take together,
 * and what is missing. Says nothing when none is needed. `onPapers` = the way to the signed paper, where there is one.
 */
export function LoanConsentNote({
  check,
  stage,
  own,
  onPapers,
  className,
}: {
  check: LoanConsentCheck;
  stage: LoanStage;
  own: boolean;
  onPapers?: () => void;
  className?: string;
}) {
  const { t } = useLoansTranslation();
  const monthLabel = useMonthLabel();
  if (check.state === 'NOT_NEEDED') return null;
  const who = own ? 'own' : 'staff';
  const missing = check.state === 'MISSING';
  return (
    <InlineMessage tone={missing ? 'warning' : 'info'} className={className}>
      <div className="flex flex-col gap-1.5">
        <p className="font-semibold">{t(own && (missing || check.state === 'GIVEN') ? `consent.ownState.${check.state}` : `consent.state.${check.state}`)}</p>
        {check.share_bp === null ? null : (
          <p>
            {t(`consent.takes.${who}`, {
              amount: formatSar(check.together),
              month: monthLabel(check.month),
              share: percentOf(check.share_bp),
              limit: percentOf(check.limit_bp),
            })}
          </p>
        )}
        {missing ? <p>{t(`consent.missing.${stage === 'REPAYING' || stage === 'AWAITING_PAYOUT' ? stage : 'AWAITING_APPROVAL'}.${who}`)}</p> : null}
        {check.state === 'WAGE_UNKNOWN' || (check.state === 'SIGNED_PAPER' && !own) ? <p>{t(`consent.about.${check.state}`)}</p> : null}
        {missing && check.ticked_for_him && !own ? <p>{t('consent.ticked')}</p> : null}
        {missing && onPapers ? (
          <Button type="button" size="sm" variant="outline" className="self-start max-sm:h-11" onClick={onPapers}>
            {t('consent.toPapers')}
          </Button>
        ) : null}
      </div>
    </InlineMessage>
  );
}

/**
 * In the request form, when the deduction needs the employee's consent: how much is taken each month, in plain words.
 * He gives it himself, with a tick that starts empty; HR only reads that he has to.
 */
export function ConsentQuestion({
  preview,
  own,
  agreed,
  onAgree,
}: {
  preview: LoanPreview;
  own: boolean;
  agreed: boolean;
  onAgree: (agreed: boolean) => void;
}) {
  const { t } = useLoansTranslation();
  const monthLabel = useMonthLabel();
  const { schedule, other_active: others } = preview;
  const share = preview.checks.find((check) => check.code === 'INSTALLMENT_SHARE');
  const first = schedule[0];
  const last = schedule.at(-1);
  const most = Math.max(0, ...schedule.map((item) => item.amount));
  const who = own ? 'own' : 'staff';
  return (
    <section id="loan-consent" tabIndex={-1} aria-labelledby="loan-consent-title" className="flex flex-col gap-2 rounded-card border border-warning-border bg-warning-bg p-3 text-sm text-warning-fg outline-none focus-visible:ring-2 focus-visible:ring-ring">
      <h3 id="loan-consent-title" className="font-semibold">
        {t(`consent.ask.title.${who}`)}
      </h3>
      <ul className="flex list-disc flex-col gap-1 ps-5">
        {first && last ? (
          <li>
            {first.due_month === last.due_month
              ? t('consent.ask.thisOnce', { amount: formatSar(most), month: monthLabel(first.due_month) })
              : t('consent.ask.this', { amount: formatSar(most), from: monthLabel(first.due_month), to: monthLabel(last.due_month) })}
          </li>
        ) : null}
        {others.map((other) => (
          <li key={other.id}>{t('consent.ask.other', { kind: t(`kind.${other.kind}`), amount: formatSar(other.monthly_amount) })}</li>
        ))}
        {share?.actual != null && share.limit != null ? (
          <li>{t(`consent.ask.share.${who}`, { share: percentOf(share.actual), limit: percentOf(share.limit) })}</li>
        ) : null}
      </ul>
      {own ? (
        <label className="flex min-h-(--control-height) items-start gap-2 py-2 font-medium">
          <input type="checkbox" name="consent" className="mt-0.5 size-4 shrink-0 accent-primary" checked={agreed} onChange={(event) => onAgree(event.target.checked)} />
          {t('consent.ask.tick')}
        </label>
      ) : null}
      <p>{t(`consent.ask.otherwise.${who}`)}</p>
    </section>
  );
}
