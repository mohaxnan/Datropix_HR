import { BanknoteIcon, CircleCheckIcon, ClockIcon, TriangleAlertIcon, Undo2Icon } from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { Badge, usePick } from '@/modules/approvals/approvalsUi';
import { useMyEmployee } from '@/modules/time/timeUi';
import type { Settlement, SettlementPayment } from '../eosTypes';
import { Money } from '../eosUi';
import { useEosTranslation } from '../useEosTranslation';
import { RecordPaymentDialog, ReversePaymentDialog } from './PaymentDialogs';
import { daysLate, paymentState } from './paymentModel';

/** Beside the status of a confirmed settlement: paid on which day, or still to be paid. */
export function PaymentBadge({ settlement: s }: { settlement: Settlement }) {
  const { t } = useEosTranslation();
  const dates = useDateFormatters();
  const late = daysLate(s, useTodayCivilDate()) > 0;
  const state = paymentState(s);
  if (state === 'paid' && s.payment) {
    return (
      <Badge tone="success" icon={BanknoteIcon}>
        {t('payment.badge.paid', { date: dates.civil(s.payment.paid_on) })}
      </Badge>
    );
  }
  if (state !== 'unpaid') return null;
  return (
    <Badge tone={late ? 'danger' : 'warning'} icon={late ? TriangleAlertIcon : ClockIcon}>
      {t(late ? 'payment.badge.late' : 'payment.badge.unpaid')}
    </Badge>
  );
}

type OpenDialog = { kind: 'record' } | { kind: 'reverse'; payment: SettlementPayment };

/**
 * The payment of a settlement (T-0290 W4): the last day to pay from its exit case, in every state, and once it is confirmed the
 * recorded payment, with the records that were wrong and taken back. Nobody touches the payment record of his own settlement.
 */
export function PaymentSection({
  settlement: s,
  name,
  onOpen,
  onChange,
  onDone,
  onReload,
}: {
  settlement: Settlement;
  name: string;
  /** A dialog opens: what was said about the last one is over. */
  onOpen: () => void;
  onChange: (now: Settlement) => void;
  /** It was recorded or taken back: what to say about it. */
  onDone: (now: Settlement, said: string) => void;
  /** Left in doubt: everything on the page is read anew. */
  onReload: () => void;
}) {
  const { t } = useEosTranslation();
  const dates = useDateFormatters();
  const today = useTodayCivilDate();
  const mayManage = usePermissions().can(PERMISSION.eosManage);
  const me = useMyEmployee();
  const pick = usePick();
  const [dialog, setDialog] = useState<OpenDialog | null>(null);
  const state = paymentState(s);
  const late = daysLate(s, today);
  const reversals = s.payment_reversals ?? [];
  if (s.status === 'CANCELLED' || (state === 'none' && !s.due_by)) return null;

  // Who cannot be told apart yet is not offered the action; where it cannot be read, the server refuses his own record.
  const own = me.state.status === 'ready' && me.state.data.employee_id === s.employee_id;
  const offered = mayManage && !own && me.state.status !== 'loading';

  function open(next: OpenDialog) {
    onOpen();
    setDialog(next);
  }
  function close(inDoubt: boolean) {
    setDialog(null);
    if (inDoubt) onReload();
  }
  const done = (kind: 'record' | 'reverse') => (now: Settlement, same: boolean) => {
    setDialog(null);
    onDone(now, t(`payment.${kind}.${same ? 'done' : 'doneOther'}`));
  };

  return (
    <section aria-labelledby="eos-payment" className="flex flex-col gap-3 rounded-card border border-border bg-card p-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 id="eos-payment" className="text-base font-semibold">
          {t('payment.title')}
        </h2>
        {offered && state === 'unpaid' ? (
          <Button type="button" onClick={() => open({ kind: 'record' })}>
            <CircleCheckIcon aria-hidden="true" />
            {t('payment.record.open')}
          </Button>
        ) : null}
        {offered && s.payment ? (
          <Button type="button" variant="outline" onClick={() => open({ kind: 'reverse', payment: s.payment! })}>
            <Undo2Icon aria-hidden="true" />
            {t('payment.reverse.open')}
          </Button>
        ) : null}
      </div>
      {state === 'nothing' ? <p className="text-sm">{t('payment.nothing')}</p> : null}
      <dl className="grid gap-x-6 gap-y-2 text-sm sm:grid-cols-2 lg:grid-cols-3">
        {state === 'unpaid' ? (
          <Fact label={t('payment.toPay')}>
            <Money halalas={s.net_amount} unit />
          </Fact>
        ) : null}
        {s.due_by && state !== 'nothing' ? (
          <Fact label={t('payment.dueBy')}>
            {dates.civil(s.due_by)}
            {late > 0 ? <span className="block text-danger-fg">{t('payment.late', { count: late })}</span> : null}
          </Fact>
        ) : null}
        {s.payment ? <PaymentFacts payment={s.payment} /> : null}
      </dl>
      {mayManage && own && (state === 'unpaid' || state === 'paid') ? <InlineMessage tone="info">{t('payment.own')}</InlineMessage> : null}
      {reversals.length > 0 ? (
        <details className="text-sm">
          <summary className="min-h-11 cursor-pointer content-center font-medium">{t('payment.reversed.title', { count: reversals.length })}</summary>
          <ul className="flex flex-col gap-3">
            {reversals.map((one) => (
              <li key={one.id} className="rounded-input border border-border p-3">
                <dl className="grid gap-x-6 gap-y-2 sm:grid-cols-2 lg:grid-cols-3">
                  <PaymentFacts payment={one.payment} />
                  <Fact label={t('payment.reversed.at')}>{dates.instant(one.reversed_at)}</Fact>
                  {one.reversed_by ? <Fact label={t('payment.reversed.by')}>{pick(one.reversed_by.full_name_ar, one.reversed_by.full_name_en)}</Fact> : null}
                  <Fact label={t('payment.reversed.why')}>{one.reason}</Fact>
                </dl>
              </li>
            ))}
          </ul>
        </details>
      ) : null}
      {dialog?.kind === 'record' ? <RecordPaymentDialog settlement={s} name={name} onClose={close} onRead={onChange} onDone={done('record')} /> : null}
      {dialog?.kind === 'reverse' ? <ReversePaymentDialog settlement={s} payment={dialog.payment} onClose={close} onRead={onChange} onDone={done('reverse')} /> : null}
    </section>
  );
}

function PaymentFacts({ payment }: { payment: SettlementPayment }) {
  const { t } = useEosTranslation();
  const dates = useDateFormatters();
  const pick = usePick();
  return (
    <>
      <Fact label={t('payment.amount')}>
        <Money halalas={payment.amount} unit />
      </Fact>
      <Fact label={t('payment.paidOn')}>{dates.civil(payment.paid_on)}</Fact>
      <Fact label={t('payment.methodLabel')}>{t(`payment.method.${payment.method}`)}</Fact>
      {payment.reference ? (
        <Fact label={t('payment.reference')}>
          <bdi className="break-all">{payment.reference}</bdi>
        </Fact>
      ) : null}
      {payment.method_reason ? <Fact label={t('payment.why')}>{payment.method_reason}</Fact> : null}
      {payment.payee_note ? <Fact label={t('payment.note')}>{payment.payee_note}</Fact> : null}
      <Fact label={t('payment.recordedAt')}>{dates.instant(payment.recorded_at)}</Fact>
      {payment.recorded_by ? <Fact label={t('payment.recordedBy')}>{pick(payment.recorded_by.full_name_ar, payment.recorded_by.full_name_en)}</Fact> : null}
    </>
  );
}

function Fact({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="min-w-0">
      <dt className="text-muted-foreground">{label}</dt>
      <dd className="font-medium break-words">{children}</dd>
    </div>
  );
}
