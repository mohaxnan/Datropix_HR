import { type ReactNode, useRef, useState } from 'react';
import { Link } from '@/app/router';
import { PageHeader } from '@/components/common/PageHeader';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi, useApiLoad } from '@/lib/apiResult';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { formatSar } from '@/modules/payroll/payrollModel';
import { useMyEmployee } from '@/modules/time/timeUi';
import { AnswerList } from './ConsentAnswers';
import { loansApi } from './loansApi';
import { percentOf, refusedWith } from './loansModel';
import { Money, useMonthLabel } from './loansUi';
import type { Loan, LoanConsentAnswerKind, LoanConsentFigures, LoanConsentQuestion } from './loanTypes';
import { LOANS_PATHS } from './paths';
import { useLoanTypeName } from './useLoanTypeName';
import { useLoansTranslation } from './useLoansTranslation';

/** `/loans/<id>/consent` (T-0228): the employee reads what would be deducted from his wage and says yes or no. */
export function ConsentPage({ id }: { id: string }) {
  const { t } = useLoansTranslation();
  const client = useApiClient();
  const question = useApiLoad(() => loansApi.consent(client, id), [client, id]);
  const loan = useApiLoad(() => loansApi.get(client, id), [client, id]);
  const failure = question.state.status === 'failed' ? question.state.failure : loan.state.status === 'failed' ? loan.state.failure : null;
  const [outcome, setOutcome] = useState<Outcome | null>(null);

  function readAgain() {
    question.reload();
    loan.reload();
  }

  return (
    <>
      <PageHeader
        title={t('consent.page.title')}
        subtitle={
          <Link href={LOANS_PATHS.loan(id)} className="text-primary underline-offset-4 hover:underline">
            {t('consent.page.back')}
          </Link>
        }
      />
      {failure ? (
        <>
          {/* Read again after a refusal and failed: that nothing was saved still stands. */}
          {outcome && outcome !== 'SAVED' ? (
            <InlineMessage tone="warning" role="status" className="mb-4">
              {t(`consent.page.refused.${outcome}`)}
            </InlineMessage>
          ) : null}
          <ApiFailureState failure={failure} onRetry={readAgain} />
        </>
      ) : question.state.status === 'ready' && loan.state.status === 'ready' ? (
        <Question
          question={question.state.data}
          loan={loan.state.data}
          outcome={outcome}
          onOutcome={setOutcome}
          onRead={(next, now) => {
            question.setData(next);
            if (now) loan.setData(now);
          }}
          onLost={readAgain}
        />
      ) : (
        <LoadingState lines={8} />
      )}
    </>
  );
}

const REFUSALS = ['STALE', 'ALREADY_ANSWERED', 'NOT_ASKED', 'TOO_MANY'] as const;
type Outcome = 'SAVED' | (typeof REFUSALS)[number];

/** What an answer does differs before the approval, before the payout and while he repays. */
const stepOf = (loan: Loan) => (loan.stage === 'REPAYING' || loan.stage === 'AWAITING_PAYOUT' ? loan.stage : 'AWAITING_APPROVAL');

function Question({
  question,
  loan,
  outcome,
  onOutcome,
  onRead,
  onLost,
}: {
  question: LoanConsentQuestion;
  loan: Loan;
  outcome: Outcome | null;
  onOutcome: (outcome: Outcome) => void;
  onRead: (question: LoanConsentQuestion, loan: Loan | null) => void;
  /** The figures could not be read again after a refusal: the old ones must not be answered. */
  onLost: () => void;
}) {
  const { t } = useLoansTranslation();
  const client = useApiClient();
  const me = useMyEmployee();
  const [asking, setAsking] = useState<LoanConsentAnswerKind | null>(null);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  /** The figures he saw before they changed. */
  const [before, setBefore] = useState<LoanConsentFigures | null>(null);
  const top = useRef<HTMLDivElement>(null);
  const { figures, check, answers } = question;
  const own = question.can_answer || (me.state.status === 'ready' && me.state.data.employee_id === loan.employee_id);
  const step = stepOf(loan);
  const limit = percentOf(check?.limit_bp ?? null);

  function open(answer: LoanConsentAnswerKind) {
    setFailure(null);
    setAsking(answer);
  }

  function settled(next: Outcome) {
    setAsking(null);
    onOutcome(next);
    setBefore(next === 'STALE' ? figures : null);
    // The button he pressed may be gone, and the sentence stands at the top.
    requestAnimationFrame(() => {
      top.current?.scrollIntoView({ block: 'center' });
      top.current?.focus({ preventScroll: true });
    });
  }

  async function send() {
    // He answers only his own loan, whose sum the server always sends him.
    if (!asking || !figures || figures.together === null || figures.share_bp === null) return false;
    setSaving(true);
    setFailure(null);
    const { installment } = figures;
    const together = figures.together;
    const share_bp = figures.share_bp;
    const answered = await callApi(() => loansApi.answerConsent(client, loan.id, { answer: asking, installment, together, share_bp }));
    const refused = answered.ok ? null : refusedWith(answered.failure, REFUSALS);
    if (answered.ok) {
      onRead(answered.data, null);
      settled('SAVED');
    } else if (refused) {
      const [now, loanNow] = await Promise.all([callApi(() => loansApi.consent(client, loan.id)), callApi(() => loansApi.get(client, loan.id))]);
      settled(refused);
      if (now.ok && loanNow.ok) onRead(now.data, loanNow.data);
      else onLost();
    } else setFailure(answered.failure);
    setSaving(false);
    return false;
  }

  return (
    <div className="flex max-w-2xl flex-col gap-4">
      <div ref={top} tabIndex={-1} role="status" className="outline-none empty:hidden">
        {outcome ? (
          <InlineMessage tone={outcome === 'SAVED' ? 'success' : 'warning'}>
            {outcome === 'SAVED' ? t(`consent.page.saved.${answers[0]?.answer ?? 'AGREED'}`) : t(`consent.page.refused.${outcome}`)}
          </InlineMessage>
        ) : null}
      </div>
      {question.can_answer ? (
        <div className="flex flex-col gap-1.5 text-sm">
          <p>{t(`consent.page.where.${step}`)}</p>
          <p>{t('consent.page.why', { limit })}</p>
          <p className="font-medium">{t(`consent.page.rule.${step}`, { limit })}</p>
          {answers.length > 0 && outcome !== 'STALE' ? <p>{t('consent.answers.outdated.own')}</p> : null}
        </div>
      ) : (
        <InlineMessage>
          <p>{t(`consent.page.closed.${check?.state ?? 'ENDED'}`)}</p>
          {own && check?.state === 'REFUSED' ? <p className="mt-1">{t(`consent.refused.${step}.own`)}</p> : null}
        </InlineMessage>
      )}
      {figures ? <Figures figures={figures} loan={loan} before={before} /> : null}
      {answers.length > 0 ? (
        <div className="text-sm text-muted-foreground">
          <AnswerList answers={answers} own={own} />
        </div>
      ) : null}
      {question.can_answer && figures ? (
        <section aria-labelledby="consent-answer" className="flex flex-col gap-3">
          <h2 id="consent-answer" className="text-base font-semibold">
            {t('consent.page.choose')}
          </h2>
          <p className="text-sm">{t('consent.page.yours')}</p>
          {/* The same size and look for both, and nothing chosen before. */}
          <div className="grid gap-3 sm:grid-cols-2">
            {(['AGREED', 'REFUSED'] as const).map((answer) => (
              <div key={answer} className="flex flex-col justify-between gap-3 rounded-card border border-border bg-card p-4 text-sm">
                <p id={`consent-${answer}`}>{t(`consent.page.effect.${answer}.${step}`)}</p>
                <Button type="button" variant="outline" className="h-11 w-full" aria-describedby={`consent-${answer}`} onClick={() => open(answer)}>
                  {t(`consent.page.answer.${answer}`)}
                </Button>
              </div>
            ))}
          </div>
        </section>
      ) : null}
      {asking && figures ? (
        <FormDialog
          title={t(`consent.page.confirm.${asking}`)}
          description={t('consent.page.confirmFigures', {
            installment: formatSar(figures.installment),
            together: figures.together === null ? '' : formatSar(figures.together),
            share: percentOf(figures.share_bp),
          })}
          saving={saving}
          failure={failure}
          hasErrors={false}
          onClose={() => setAsking(null)}
          onSubmit={send}
          dismissLabel={t('consent.page.goBack')}
          submitLabel={t(`consent.page.answer.${asking}`)}
        >
          <ul className="flex list-disc flex-col gap-1.5 ps-5 text-sm">
            <li>{t(`consent.page.effect.${asking}.${step}`)}</li>
            <li>{t(`consent.page.holds.${asking}`)}</li>
            <li>{t('consent.page.final')}</li>
          </ul>
        </FormDialog>
      ) : null}
    </div>
  );
}

function Row({
  label,
  was,
  strong = false,
  children,
}: {
  label: string;
  /** The value he saw before, when it changed. */
  was?: string | null;
  strong?: boolean;
  children: ReactNode;
}) {
  const { t } = useLoansTranslation();
  return (
    <div className={`flex items-baseline justify-between gap-4 py-2 ${strong ? 'font-semibold' : ''}`}>
      <dt className="min-w-0">{label}</dt>
      <dd className="text-end">
        {children}
        {was ? <span className="block text-xs font-normal text-warning-fg">{t('consent.page.was', { value: was })}</span> : null}
      </dd>
    </div>
  );
}

/**
 * What he is asked to agree to: this loan, then every loan of the heaviest month and what they take of his wage.
 * T-0233: the wage, the sum and the other loans' amounts come only to him and a payroll reader; anyone else gets
 * the share, the limit and how many other loans, and sees only those.
 */
function Figures({ figures, loan, before }: { figures: LoanConsentFigures; loan: Loan; before: LoanConsentFigures | null }) {
  const { t } = useLoansTranslation();
  const typeName = useLoanTypeName();
  const monthLabel = useMonthLabel();
  const was = (key: 'installment' | 'together' | 'monthly_wage') => {
    const old = before?.[key];
    return old != null && old !== figures[key] ? `${formatSar(old)} ${t('common.sar')}` : null;
  };
  const shareOnly = figures.together === null || figures.monthly_wage === null || figures.share_bp === null;
  const percent = (bp: number) => t('consent.page.percent', { share: percentOf(bp) });
  const open = loan.installments.filter((item) => item.status === 'SCHEDULED');
  const first = open[0];
  const last = open.at(-1);
  const card = 'rounded-card border border-border bg-card p-4 text-sm';
  return (
    <>
      <section aria-labelledby="consent-loan" className={card}>
        <h2 id="consent-loan" className="text-base font-semibold">
          {t('consent.page.thisLoan', { kind: typeName(loan) })}
        </h2>
        <dl className="divide-y divide-border">
          <Row label={t('detail.amount')}>
            <Money halalas={figures.principal} unit />
          </Row>
          <Row label={t('consent.page.installment')} was={was('installment')}>
            <Money halalas={figures.installment} unit />
          </Row>
          {first && last ? (
            <Row label={t('consent.page.left')}>{t('consent.page.months', { count: open.length, from: monthLabel(first.due_month), to: monthLabel(last.due_month) })}</Row>
          ) : null}
        </dl>
      </section>
      <section aria-labelledby="consent-month" className={card}>
        <h2 id="consent-month" className="text-base font-semibold">
          {t('consent.page.month', { month: monthLabel(figures.month) })}
        </h2>
        <p className="mt-1 text-muted-foreground">{t('consent.page.monthHint')}</p>
        <dl className="divide-y divide-border">
          {figures.loans.map((part) => (
            <Row key={part.loan_id} label={t(part.loan_id === loan.id ? 'consent.page.thisLoan' : 'consent.page.otherLoan', { kind: typeName(part) })}>
              <Money halalas={part.amount} unit />
            </Row>
          ))}
          {shareOnly ? <Row label={t('consent.page.otherLoans')}>{figures.other_loans}</Row> : null}
          {figures.together === null ? null : (
            <Row label={t('consent.page.together')} was={was('together')} strong>
              <Money halalas={figures.together} unit />
            </Row>
          )}
          {figures.monthly_wage === null ? null : (
            <Row label={t('consent.page.wage')} was={was('monthly_wage')}>
              <Money halalas={figures.monthly_wage} unit />
            </Row>
          )}
          {/* T-0233b: without the payroll right only the band of the share. */}
          <Row
            label={t('consent.page.share')}
            was={before?.share_bp != null && figures.share_bp !== null && before.share_bp !== figures.share_bp ? percent(before.share_bp) : null}
            strong
          >
            {figures.share_bp === null ? t(`consent.band.${figures.share_band}`) : percent(figures.share_bp)}
          </Row>
        </dl>
      </section>
    </>
  );
}
