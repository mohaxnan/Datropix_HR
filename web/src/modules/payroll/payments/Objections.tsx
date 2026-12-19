import { CircleAlertIcon } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { useDateFormatters } from '@/lib/date';
import { Sar } from '../payrollUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { type RunPaymentItem, sumOf } from './paymentsModel';

/** Names shown before "and others". */
const SHOWN = 3;

/**
 * Before everything else on the page: who says that his recorded salary did not arrive, in his own words, and what HR
 * can do (T-0150 slice 2). The system chooses none of the ways. `open` = their rows stand below already.
 */
export function Objections({
  items,
  nameOf,
  open,
  onOpen,
}: {
  items: readonly RunPaymentItem[];
  nameOf: (item: RunPaymentItem) => string;
  open: boolean;
  onOpen: () => void;
}) {
  const { t } = usePayrollTranslation();
  const dates = useDateFormatters();
  if (items.length === 0) return null;
  const more = items.length - SHOWN;
  return (
    <section aria-labelledby="payment-objections" className="mb-4 flex flex-col gap-2 rounded-card border border-danger-border bg-danger-bg p-4 text-sm">
      <h2 id="payment-objections" className="flex flex-wrap items-center gap-2 font-semibold text-danger-fg">
        <CircleAlertIcon className="size-5 shrink-0" aria-hidden="true" />
        {t('payments.denied.title', { count: items.length })}
        <Sar halalas={sumOf(items)} unit />
      </h2>
      {open ? null : (
        <ul className="flex flex-col gap-2">
          {items.slice(0, SHOWN).map((item) => (
            <li key={item.payslip_id}>
              <span className="font-medium">{nameOf(item)}</span> · <Sar halalas={item.amount} unit />
              {item.receipt ? <span className="text-muted-foreground"> · {t('payments.denied.since', { at: dates.instant(item.receipt.at) })}</span> : null}
              {item.receipt?.note ? <span className="block border-s-2 border-danger-border ps-2 break-words whitespace-pre-line">{item.receipt.note}</span> : null}
            </li>
          ))}
          {more > 0 ? <li>{t('payments.denied.more', { n: more })}</li> : null}
        </ul>
      )}
      <p>{t('payments.denied.next')}</p>
      {open ? (
        <ul className="list-disc ps-5">
          {(['arrived', 'notSent'] as const).map((way) => (
            <li key={way}>{t(`payments.denied.way.${way}`)}</li>
          ))}
        </ul>
      ) : (
        <Button type="button" size="sm" variant="outline" className="self-start max-md:h-11" onClick={onOpen}>
          {t('payments.denied.open')}
        </Button>
      )}
    </section>
  );
}
