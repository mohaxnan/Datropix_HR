import { useRef, useState } from 'react';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { meApi } from './meApi';
import type { MyPayslipItem } from './meTypes';
import { MyEarlierSalaries, PaidNote } from './meUi';
import { useMeTranslation } from './useMeTranslation';

const NOTE_MAX = 300;

type Payment = NonNullable<MyPayslipItem['payment']>;
type Answer = 'RECEIVED' | 'NOT_RECEIVED';

/** Which answers are open to him: his own "received" is final, a sheet that HR recorded leaves only "not received". */
export function answersFor(payment: Payment | null | undefined): Answer[] {
  if (!payment?.can_answer) return [];
  if (payment.status === 'HANDED_OVER') return ['RECEIVED', 'NOT_RECEIVED'];
  if (payment.status === 'NOT_RECEIVED') return ['RECEIVED'];
  return payment.status === 'RECEIVED' ? ['NOT_RECEIVED'] : [];
}

/**
 * What happened with one of my salaries, and my answer whether the money arrived (T-0150 slice 2). The answer
 * goes to the server at once; nothing is kept on the phone. Silence is never taken for "received".
 */
export function SalaryAnswer({ slip }: { slip: Pick<MyPayslipItem, 'run_id' | 'month' | 'payment'> & { net_amount?: number } }) {
  const { t } = useMeTranslation();
  const client = useApiClient();
  const month = useMonthLabel()(slip.month);
  const [payment, setPayment] = useState(slip.payment);
  const [asking, setAsking] = useState<Answer | null>(null);
  const [note, setNote] = useState('');
  const [tooLong, setTooLong] = useState(false);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  /** The record changed before the answer: nothing was saved, and this is how it is now. */
  const [gone, setGone] = useState(false);
  const [answered, setAnswered] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  if (!payment) return null;

  const answers = answersFor(payment);
  const bySheet = payment.status === 'RECEIVED' && payment.receipt_via === 'SIGNED_SHEET';

  function close() {
    setAsking(null);
    setFailure(null);
    setTooLong(false);
  }

  function settled(next: Payment | null | undefined, stale: boolean) {
    if (next) setPayment(next);
    setGone(stale);
    setAnswered(!stale);
    close();
    // The button that opened the question may be gone.
    requestAnimationFrame(() => ref.current?.focus());
  }

  async function send() {
    if (!asking || !payment) return false;
    const text = note.trim();
    if (asking === 'NOT_RECEIVED' && [...text].length > NOTE_MAX) {
      setTooLong(true);
      return true;
    }
    setSaving(true);
    setFailure(null);
    const outcome = await callApi(() =>
      meApi.answerSalary(client, slip.run_id, {
        answer: asking,
        note: asking === 'NOT_RECEIVED' && text ? text : null,
        expected_version: payment.version ?? 0,
      }),
    );
    if (outcome.ok) {
      setSaving(false);
      settled(outcome.data, false);
      return false;
    }
    if (outcome.failure.details.some(({ code }) => code === 'STALE' || code === 'NOT_TRACKED')) {
      const now = await callApi(() => meApi.payslip(client, slip.run_id));
      setSaving(false);
      settled(now.ok ? now.data.payment : null, true);
      return false;
    }
    setSaving(false);
    setFailure(outcome.failure);
    return false;
  }

  return (
    <div ref={ref} tabIndex={-1} className="flex flex-col gap-2 text-sm font-normal outline-none">
      {slip.net_amount !== undefined ? <MyEarlierSalaries net={slip.net_amount} payment={payment} /> : null}
      <PaidNote payment={payment} />
      <div role="status" className="empty:hidden">
        {gone ? <InlineMessage tone="warning">{t('payslips.answer.gone')}</InlineMessage> : null}
        {!gone && payment.status === 'NOT_RECEIVED' ? <InlineMessage tone="info">{t('payslips.answer.noted')}</InlineMessage> : null}
        {!gone && payment.status === 'RECEIVED' ? (
          <p className={answered ? 'text-success-fg' : 'text-xs text-muted-foreground'}>
            {t(bySheet ? 'payslips.answer.bySheet' : 'payslips.answer.confirmed')}
          </p>
        ) : null}
      </div>
      {answers.length > 0 ? (
        <div className="flex flex-col gap-2">
          {payment.status === 'HANDED_OVER' ? <p className="font-medium">{t('payslips.answer.ask')}</p> : null}
          <div className="flex flex-wrap gap-2">
            {answers.map((answer) => (
              <Button
                key={answer}
                type="button"
                size="sm"
                variant={answer === 'RECEIVED' ? 'default' : 'outline'}
                className="max-md:h-11 max-md:flex-1"
                onClick={() => {
                  setNote('');
                  setGone(false);
                  setAsking(answer);
                }}
              >
                {t(answer === 'NOT_RECEIVED' ? 'payslips.answer.no' : payment.status === 'NOT_RECEIVED' ? 'payslips.answer.yesNow' : 'payslips.answer.yes')}
                <span className="sr-only"> {month}</span>
              </Button>
            ))}
          </div>
        </div>
      ) : null}
      {asking ? (
        <FormDialog
          title={t(asking === 'RECEIVED' ? 'payslips.answer.confirmTitle' : 'payslips.answer.noTitle', { month })}
          description={t(asking === 'RECEIVED' ? 'payslips.answer.confirmText' : 'payslips.answer.noText')}
          saving={saving}
          failure={failure}
          hasErrors={tooLong}
          onClose={close}
          onSubmit={send}
          submitLabel={t(asking === 'RECEIVED' ? 'payslips.answer.yes' : 'payslips.answer.send')}
        >
          {asking === 'NOT_RECEIVED' ? (
            <Field label={t('payslips.answer.note')} hint={t('payslips.answer.noteHint')} error={tooLong ? t('payslips.answer.noteLong', { max: NOTE_MAX }) : undefined}>
              {(control) => (
                <textarea
                  {...control}
                  name="note"
                  rows={3}
                  className="min-h-20 w-full rounded-input border border-input bg-card px-3 py-2 text-sm text-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background aria-invalid:border-danger-border"
                  value={note}
                  onChange={({ target }) => {
                    setNote(target.value);
                    setTooLong(false);
                  }}
                />
              )}
            </Field>
          ) : null}
        </FormDialog>
      ) : null}
    </div>
  );
}
