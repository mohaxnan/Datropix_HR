import { daysBetween, instantToCivilDate } from '@datropix/date-utils';
import { BanIcon, CircleAlertIcon, CircleCheckIcon, ClockIcon, type LucideIcon } from 'lucide-react';
import { useState } from 'react';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useDateFormatters, useTodayCivilDate } from '@/lib/date';
import { Badge, usePick } from '@/modules/approvals/approvalsUi';
import { InlineMessage } from '@/components/ui/field';
import { downloadText } from '../payrollModel';
import { payrollApi } from '../payrollApi';
import type { PayrollRun, Payslip, WpsFile } from '../payrollTypes';
import { Sar } from '../payrollUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import type { RunPaymentItem, RunPaymentSummary, SalaryPayment } from './paymentsModel';

const LOOK: Record<RunPaymentItem['status'], { tone: 'success' | 'warning' | 'danger' | 'muted'; icon: LucideIcon }> = {
  DUE: { tone: 'warning', icon: ClockIcon },
  HANDED_OVER: { tone: 'success', icon: CircleCheckIcon },
  NOTHING_TO_PAY: { tone: 'muted', icon: BanIcon },
  RECEIVED: { tone: 'success', icon: CircleCheckIcon },
  NOT_RECEIVED: { tone: 'danger', icon: CircleAlertIcon },
};

/** Where one salary is, as icon and word. */
export function PaymentBadge({ status }: { status: RunPaymentItem['status'] }) {
  const { t } = usePayrollTranslation();
  const look = LOOK[status] ?? LOOK.DUE;
  return (
    <Badge tone={look.tone} icon={look.icon}>
      {t(`payments.status.${status}`)}
    </Badge>
  );
}

/** "Transfer, TRX-001": how a payment was made. */
export function PaidHow({ payment }: { payment: SalaryPayment }) {
  const { t } = usePayrollTranslation();
  return (
    <>
      {t(`payments.method.${payment.method}`)}
      {payment.reference ? (
        <>
          {' · '}
          <bdi dir="ltr">{payment.reference}</bdi>
        </>
      ) : null}
    </>
  );
}

type Person = { full_name_ar: string; full_name_en: string } | null;

/** The person behind a step; somebody without an employee record has no name to show. */
export function useWho() {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  return (person: Person) => (person ? pick(person.full_name_ar, person.full_name_en) : t('payments.someone'));
}

/** The name as it comes with the payments: the list of employees is read in pages and may not have everybody. */
export function usePaidName() {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  return ({ employee }: RunPaymentItem) => pick(employee.full_name_ar ?? '', employee.full_name_en ?? '') || t('common.unknownEmployee');
}

/** "for 3 days": a fact about the waiting, not a legal statement. */
export function useWaiting() {
  const { t } = usePayrollTranslation();
  const today = useTodayCivilDate();
  return (since: string | null) => {
    if (!since) return null;
    const days = Math.max(0, daysBetween(instantToCivilDate(since), today));
    return days === 0 ? t('payments.sinceToday') : t('payments.since', { count: days });
  };
}

/** One sentence for a row: since when it waits, when and how it was paid, or why nothing is paid. */
export function PaymentFact({ item }: { item: RunPaymentItem }) {
  const { t } = usePayrollTranslation();
  const dates = useDateFormatters();
  const waiting = useWaiting();
  if (item.payment) {
    return (
      <>
        {t('payments.paidOn', { date: dates.civil(item.payment.paid_on) })} · <PaidHow payment={item.payment} />
      </>
    );
  }
  if (item.status === 'DUE') return <>{item.is_own ? t('payments.own') : waiting(item.due_since)}</>;
  return item.amount < 0 ? <>{t('payments.below')}</> : null;
}

/**
 * What is known about the receipt of one payment: by the employee himself, from the sheet he signed, or that nothing
 * arrived, with his own words. Silence is said as silence.
 */
export function ReceiptFact({ item }: { item: RunPaymentItem }) {
  const { t } = usePayrollTranslation();
  const dates = useDateFormatters();
  const who = useWho();
  const { status, receipt } = item;
  if (status === 'HANDED_OVER') return <>{t(item.has_login === false ? 'payments.receipt.noLogin' : 'payments.receipt.waiting')}</>;
  if (!receipt) return null;
  if (status === 'RECEIVED') {
    return receipt.via === 'SIGNED_SHEET' && receipt.received_on ? (
      <>{t('payments.receipt.byHr', { name: who(receipt.by), date: dates.civil(receipt.received_on) })}</>
    ) : (
      <>{t('payments.receipt.byHim', { at: dates.instant(receipt.at) })}</>
    );
  }
  if (status !== 'NOT_RECEIVED') return null;
  return (
    <>
      {t('payments.denied.since', { at: dates.instant(receipt.at) })}
      {receipt.note ? <span className="mt-1 block border-s-2 border-danger-border ps-2 break-words whitespace-pre-line text-foreground">{receipt.note}</span> : null}
    </>
  );
}

/** Still due in a run, as the list of runs says it; null when the run has nothing to say about payment. */
export function RunPaymentState({ payment }: { payment: RunPaymentSummary | null | undefined }) {
  const { t } = usePayrollTranslation();
  if (!payment) return null;
  if (payment.state === 'NOT_TRACKED') return <span className="text-muted-foreground">{t('payments.state.NOT_TRACKED')}</span>;
  if (payment.state === 'DONE') {
    return (
      <Badge tone="success" icon={CircleCheckIcon}>
        {t('payments.state.DONE')}
      </Badge>
    );
  }
  const denied = payment.not_received?.people ?? 0;
  return (
    <span className="flex flex-col">
      {payment.due.people > 0 ? (
        <span className="text-warning-fg">
          {t('payments.left', { n: payment.due.people })} · <Sar halalas={payment.due.amount} />
        </span>
      ) : null}
      {denied > 0 ? (
        <span className="text-danger-fg">
          {t('payments.deniedLeft', { n: denied })} · <Sar halalas={payment.not_received!.amount} />
        </span>
      ) : null}
    </span>
  );
}

/** The same for one month of an employee, under the month; nothing for a month that nobody followed. */
export function PaidLine({ payment }: { payment: Payslip['payment'] }) {
  const { t } = usePayrollTranslation();
  const dates = useDateFormatters();
  if (!payment) return null;
  return (
    <span className="block text-xs font-normal text-muted-foreground">
      {payment.paid_on && payment.method
        ? `${t('payments.paidOn', { date: dates.civil(payment.paid_on) })} · ${t(`payments.method.${payment.method}`)}`
        : t(`payments.status.${payment.status}`)}
    </span>
  );
}

// --- the bank file ---------------------------------------------------------------------------------

/** The bank file of a locked run, for everybody or for the people chosen. It goes nowhere but to this computer. */
export function useBankFile(run: PayrollRun) {
  const client = useApiClient();
  const [busy, setBusy] = useState(false);
  const [file, setFile] = useState<WpsFile | null>(null);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  return {
    busy,
    file,
    failure,
    reset() {
      setFile(null);
      setFailure(null);
    },
    async download(employeeIds?: string[]) {
      if (busy) return;
      setBusy(true);
      setFile(null);
      setFailure(null);
      const outcome = await callApi(() => payrollApi.wpsFile(client, run.id, employeeIds));
      setBusy(false);
      if (!outcome.ok) return setFailure(outcome.failure);
      const { file_name, content, content_type, record_count } = outcome.data;
      // Nobody in it: there is nothing to give to a bank.
      if (record_count > 0) downloadText(file_name, content, `${content_type || 'text/csv'};charset=utf-8`);
      setFile(outcome.data);
    },
  };
}

/** What went into the bank file, and who was left out, by reason: whoever is paid already must not be paid again. */
export function BankFileResult({ file }: { file: WpsFile }) {
  const { t } = usePayrollTranslation();
  const reasons = [...new Set(file.skipped.map((item) => item.reason))];
  return (
    <div role="status" className="flex flex-col gap-2">
      <InlineMessage tone={file.skipped.length > 0 ? 'warning' : 'success'}>
        {file.record_count > 0 ? (
          <p>
            {t('wps.done', { n: file.record_count })} <Sar halalas={file.total_amount} unit />
          </p>
        ) : (
          <p>{t('wps.nobody')}</p>
        )}
        {file.skipped.length > 0 ? (
          <>
            <p className="mt-1">{t('wps.skipped', { n: file.skipped.length })}</p>
            <ul className="mt-1 list-disc ps-5">
              {reasons.map((reason) => {
                const codes = file.skipped.filter((item) => item.reason === reason).map((item) => item.employee_code);
                return (
                  <li key={reason}>
                    {t(`wps.reason.${reason}`)} ({codes.length}): <bdi dir="ltr" className="font-mono">{codes.join(', ')}</bdi>
                  </li>
                );
              })}
            </ul>
          </>
        ) : null}
      </InlineMessage>
    </div>
  );
}
