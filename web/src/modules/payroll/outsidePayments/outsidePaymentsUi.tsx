import { BanIcon, CircleCheckIcon, ClockIcon, type LucideIcon } from 'lucide-react';
import { Link } from '@/app/router';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { Badge, usePick } from '@/modules/approvals/approvalsUi';
import { PAYROLL_PATHS } from '../paths';
import { payrollApi } from '../payrollApi';
import type { PayrollRun } from '../payrollTypes';
import { Sar } from '../payrollUi';
import { useWho } from '../payments/paymentsUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import type { OutsidePaymentItem, OutsidePaymentStatus } from './outsidePaymentsModel';

const LOOK: Record<OutsidePaymentStatus, { tone: 'success' | 'warning' | 'muted'; icon: LucideIcon }> = {
  DUE: { tone: 'warning', icon: ClockIcon },
  PAID: { tone: 'success', icon: CircleCheckIcon },
  NOTHING_TO_PAY: { tone: 'muted', icon: BanIcon },
};

export function ByHandBadge({ status }: { status: OutsidePaymentStatus }) {
  const { t } = usePayrollTranslation();
  const look = LOOK[status];
  return (
    <Badge tone={look.tone} icon={look.icon}>
      {t(`byHand.status.${status}`)}
    </Badge>
  );
}

export function useItemNames() {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  return {
    person: ({ employee }: OutsidePaymentItem) => pick(employee.full_name_ar ?? '', employee.full_name_en ?? '') || t('common.unknownEmployee'),
    item: ({ name_ar, name_en }: OutsidePaymentItem) => pick(name_ar, name_en),
  };
}

/** "Name: item", where one amount is named in a sentence. */
export function useItemText() {
  const names = useItemNames();
  return (item: OutsidePaymentItem) => `${names.person(item)}: ${names.item(item)}`;
}

/** When it was paid and who recorded it, the reader's own amount, and the records that were taken back. */
export function ByHandFacts({ item }: { item: OutsidePaymentItem }) {
  const { t } = usePayrollTranslation();
  const dates = useDateFormatters();
  const who = useWho();
  const { payment } = item;
  return (
    <div className="mt-1 flex flex-col gap-1 text-xs whitespace-normal text-muted-foreground empty:hidden">
      {payment ? (
        <p>
          {t('byHand.fact', { date: dates.civil(payment.paid_on), by: who(payment.recorded_by), at: dates.instant(payment.recorded_at) })}
          {payment.reference ? (
            <>
              {' '}
              {t('byHand.number')} <bdi dir="ltr">{payment.reference}</bdi>
            </>
          ) : null}
        </p>
      ) : null}
      {item.amount < 0 ? <p>{t('byHand.over')}</p> : null}
      {/* The account owner may record his own. */}
      {item.is_own && item.status !== 'NOTHING_TO_PAY' && item.allowed_actions.length === 0 ? <p>{t('byHand.own')}</p> : null}
      {item.taken_back.length > 0 ? (
        <details>
          <summary className="w-fit cursor-pointer rounded-input outline-none focus-visible:ring-2 focus-visible:ring-ring max-md:py-3">{t('byHand.takenBack', { n: item.taken_back.length })}</summary>
          <ul className="mt-1 flex flex-col gap-1 border-s-2 border-border ps-3">
            {item.taken_back.map((one) => (
              <li key={one.id}>
                <Sar halalas={one.amount} unit /> · {t('byHand.fact', { date: dates.civil(one.paid_on), by: who(one.recorded_by), at: dates.instant(one.recorded_at) })}
                {one.taken_back ? (
                  <span className="block wrap-anywhere">
                    {t('byHand.takenBackBy', { by: who(one.taken_back.by), at: dates.instant(one.taken_back.at) })} {one.taken_back.reason}
                  </span>
                ) : null}
              </li>
            ))}
          </ul>
        </details>
      ) : null}
    </div>
  );
}

const linkClasses = 'w-fit text-primary underline-offset-4 hover:underline max-md:py-3';

/** How far it is, as one line with the way to its page. Nothing when the run has nothing outside it. */
export function ByHandLine({ run }: { run: PayrollRun }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const { state } = useApiLoad(() => payrollApi.outsidePayments(client, run.id), [client, run.id]);
  if (state.status === 'loading' || (state.status === 'ready' && state.data.items.length === 0)) return null;
  const sums = state.status === 'ready' ? state.data : null;
  return (
    <p data-by-hand-line="" className="mb-4 flex flex-wrap items-baseline gap-x-4 gap-y-1 rounded-card border border-dashed border-border px-4 py-3 text-sm">
      <span className="font-semibold">{t('outsideRun.title')}</span>
      {sums ? (
        <>
          <span className={sums.due.items > 0 ? 'text-warning-fg' : undefined}>
            {t('byHand.tab.due')}: <Sar halalas={sums.due.amount} unit />
          </span>
          <span>
            {t('byHand.tab.paid')}: <Sar halalas={sums.paid.amount} unit />
          </span>
        </>
      ) : (
        <span>{t('byHand.unread')}</span>
      )}
      <Link href={PAYROLL_PATHS.outsidePayments(run.id)} className={linkClasses}>
        {t('byHand.open')}
      </Link>
    </p>
  );
}

/** Under what one person is paid by hand, once the run is locked: whether each item is recorded as paid. */
export function PersonByHand({ run, employeeId }: { run: Pick<PayrollRun, 'id' | 'status'>; employeeId: string }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const names = useItemNames();
  const { state } = useApiLoad(() => payrollApi.outsidePayments(client, run.id), [client, run.id]);
  const items = state.status === 'ready' ? state.data.items.filter(({ employee }) => employee.employee_id === employeeId) : [];
  if (state.status === 'loading' || (state.status === 'ready' && items.length === 0)) return null;
  return (
    <div data-person-by-hand="" className="mt-2 flex flex-col gap-3 border-t border-border pt-3">
      {state.status === 'failed' ? <p className="text-muted-foreground">{t('byHand.unread')}</p> : null}
      {items.map((item) => (
        <div key={item.code}>
          <p className="flex flex-wrap items-center gap-2">
            {names.item(item)} <ByHandBadge status={item.status} />
          </p>
          <ByHandFacts item={item} />
        </div>
      ))}
      <Link href={PAYROLL_PATHS.outsidePayments(run.id)} className={`${linkClasses} print:hidden`}>
        {t('byHand.open')}
      </Link>
    </div>
  );
}
