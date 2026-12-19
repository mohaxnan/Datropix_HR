import { useId, useRef, useState } from 'react';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { callApi, useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { useMonthLabel } from '@/modules/time/timeUi';
import { payrollApi } from '../payrollApi';
import type { PayrollRun } from '../payrollTypes';
import { Sar } from '../payrollUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { DIALOGS, type PaymentStep } from './paymentSteps';
import { may } from './paymentsModel';
import { PaidHow, PaymentBadge, PaymentFact, ReceiptFact, usePaidName, useWho } from './paymentsUi';

/** The payment of one salary: where it is, what can be done now, and every step so far. Only for a locked run. */
export function PaymentBlock({ run, payslipId, onChanged }: { run: PayrollRun; payslipId: string; onChanged?: () => void }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const who = useWho();
  const nameOf = usePaidName();
  const monthLabel = useMonthLabel();
  const heading = useId();
  const ref = useRef<HTMLElement>(null);
  const { state, reload, setData } = useApiLoad(() => payrollApi.paymentHistory(client, payslipId), [client, payslipId]);
  const [open, setOpen] = useState<PaymentStep | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  async function reread() {
    const fresh = await callApi(() => payrollApi.paymentHistory(client, payslipId));
    if (fresh.ok) setData(fresh.data);
  }
  if (state.status === 'failed' && state.failure.details.some(({ code }) => code === 'NOT_TRACKED')) {
    return (
      <section aria-labelledby={heading} className="print:hidden">
        <h2 id={heading} className="mb-2 text-sm font-semibold">{t('payments.one')}</h2>
        <p className="text-sm text-muted-foreground">{t('payments.notTracked')}</p>
      </section>
    );
  }
  const data = state.status === 'ready' ? state.data : null;
  const Dialog = open ? DIALOGS[open] : null;
  return (
    <section ref={ref} tabIndex={-1} aria-labelledby={heading} className="outline-none print:hidden">
      <h2 id={heading} className="mb-2 text-sm font-semibold">{t('payments.one')}</h2>
      <div role="status">{notice ? <InlineMessage tone="success" className="mb-2">{notice}</InlineMessage> : null}</div>
      {state.status === 'loading' ? <LoadingState lines={2} /> : null}
      {state.status === 'failed' ? <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={3} /> : null}
      {data ? (
        <div className="flex flex-col gap-2 text-sm">
          <p className="flex flex-wrap items-center gap-x-3 gap-y-1">
            <PaymentBadge status={data.item.status} carried={data.item.carried} />
            <span>
              <PaymentFact item={data.item} />
            </span>
          </p>
          {data.item.payment ? (
            <p className="text-muted-foreground">{t('payments.recordedBy', { name: who(data.item.payment.recorded_by), at: dates.instant(data.item.payment.recorded_at) })}</p>
          ) : null}
          <p className="empty:hidden">
            <ReceiptFact item={data.item} />
          </p>
          {data.item.status === 'NOT_RECEIVED' && data.item.allowed_actions.length > 0 ? <p className="text-muted-foreground">{t('payments.denied.next')}</p> : null}
          {data.item.is_own && data.item.payment ? <p className="text-muted-foreground">{t('payments.own')}</p> : null}
          <div className="flex flex-wrap gap-2 empty:hidden">
            {may(data.item, 'RECORD') ? (
              <Button type="button" size="sm" className="max-md:h-11" onClick={() => setOpen('record')}>
                {t('payments.record.open')}
              </Button>
            ) : null}
            {may(data.item, 'RECORD_RECEIPT') ? (
              <Button type="button" size="sm" className="max-md:h-11" onClick={() => setOpen('receipt')}>
                {t(data.item.status === 'NOT_RECEIVED' ? 'payments.receipt.openNew' : 'payments.receipt.open')}
              </Button>
            ) : null}
            {may(data.item, 'UNDO_RECEIPT') ? (
              <Button type="button" size="sm" variant="outline" className="max-md:h-11" onClick={() => setOpen('receiptUndo')}>
                {t('payments.receiptUndo.open')}
              </Button>
            ) : null}
            {may(data.item, 'UNDO') ? (
              <Button type="button" size="sm" variant="outline" className="max-md:h-11" onClick={() => setOpen('undo')}>
                {t('payments.undo.open')}
              </Button>
            ) : null}
            {may(data.item, 'CARRY') ? (
              <Button type="button" size="sm" variant="outline" className="max-md:h-11" onClick={() => setOpen('carry')}>
                {t('payments.carry.open')}
              </Button>
            ) : null}
            {may(data.item, 'UNDO_CARRY') ? (
              <Button type="button" size="sm" variant="outline" className="max-md:h-11" onClick={() => setOpen('carryUndo')}>
                {t('payments.carryUndo.open')}
              </Button>
            ) : null}
          </div>
          <details>
            <summary className="cursor-pointer rounded-input py-2 font-medium outline-none focus-visible:ring-2 focus-visible:ring-ring">{t('payments.history')}</summary>
            <ol className="flex flex-col gap-2 border-s border-border ps-3">
              {/* The steps to a later salary and back stand between the payment steps, by time (newest first). */}
              {[
                ...data.events.map((event, index) => ({ at: event.at, key: `e${index}`, event, step: null })),
                ...(data.carry_steps ?? []).map((step, index) => ({ at: step.at, key: `c${index}`, event: null, step })),
              ]
                .sort((a, b) => b.at.localeCompare(a.at))
                .map(({ key, event, step }) =>
                  step ? (
                    <li key={key}>
                      <span className="text-muted-foreground">{dates.instant(step.at)}</span>{' '}
                      <span className="block">
                        {t(`payments.carryStep.${step.kind}`, { name: who(step.by), month: step.month ? monthLabel(step.month) : t('payments.carry.nextAny') })}
                      </span>
                      {step.reason ? <span className="block text-muted-foreground">{t('payments.undoneWhy', { text: step.reason })}</span> : null}
                    </li>
                  ) : event ? (
                <li key={key}>
                  <span className="text-muted-foreground">{dates.instant(event.at)}</span>{' '}
                  <span className="block">{event.kind === 'RECEIVED' && event.received_on
                    ? t('payments.event.RECEIVED_SHEET', { name: who(event.by), date: dates.civil(event.received_on) })
                    : t(`payments.event.${event.kind}`, { name: who(event.by) })}</span>
                  <span className="block text-muted-foreground">
                    {t('payments.paidOn', { date: dates.civil(event.payment.paid_on) })} · <PaidHow payment={event.payment} />
                  </span>
                  {event.kind === 'RECORDED' && event.payment.method_reason ? (
                    <span className="block text-muted-foreground">{t('payments.notBank', { text: event.payment.method_reason })}</span>
                  ) : null}
                  {event.kind === 'RECORDED' && event.payment.note ? <span className="block text-muted-foreground">{t('list.note', { note: event.payment.note })}</span> : null}
                  {event.note ? <span className="block break-words whitespace-pre-line text-muted-foreground">{t('payments.denied.wrote', { text: event.note })}</span> : null}
                  {event.reason ? <span className="block text-muted-foreground">{t('payments.undoneWhy', { text: event.reason })}</span> : null}
                </li>
                  ) : null,
                )}
              <li>
                <span className="text-muted-foreground">{dates.instant(data.locked_at)}</span>{' '}
                <span className="block">
                  {t('payments.event.LOCKED')} <Sar halalas={data.item.amount} unit />
                </span>
              </li>
            </ol>
          </details>
        </div>
      ) : null}
      {open && Dialog && data ? (
        <Dialog
          run={run}
          items={[data.item]}
          nameOf={nameOf}
          onClose={() => setOpen(null)}
          onReread={reread}
          onSwitch={setOpen}
          onSaved={() => {
            setNotice(t(`payments.${open}.doneOne`));
            setOpen(null);
            void reread();
            onChanged?.();
            // The button that opened the form is another one now.
            requestAnimationFrame(() => ref.current?.focus());
          }}
        />
      ) : null}
    </section>
  );
}
