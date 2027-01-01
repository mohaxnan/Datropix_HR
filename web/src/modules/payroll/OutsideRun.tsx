import { useId } from 'react';
import { HandCoinsIcon } from 'lucide-react';
import { cn } from '@/lib/utils';
import { Badge, usePick } from '@/modules/approvals/approvalsUi';
import { isOutside } from './EntryWayField';
import { formatSar } from './payrollModel';
import type { Payslip, RunColumns, RunEntry } from './payrollTypes';
import { Sar } from './payrollUi';
import { usePayrollTranslation } from './usePayrollTranslation';

// Additions recorded in the run and paid by hand outside it (T-0280 S3f): always beside the pay, never part of it, and
// never called paid, because nothing records the handing over.

/** Beside an entry of a list; nothing for one the run pays. */
export function OutsideMark({ entry }: { entry: Pick<RunEntry, 'payment_way'> }) {
  const { t } = usePayrollTranslation();
  if (!isOutside(entry)) return null;
  return (
    <Badge tone="muted" icon={HandCoinsIcon}>
      {t('entries.way.outside')}
    </Badge>
  );
}

/** What one person is paid by hand, under his net. Nothing when there is none. */
export function OutsideRunSection({ facts, heading: Heading = 'h3', className }: { facts: Payslip['facts']; heading?: 'h2' | 'h3'; className?: string }) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const id = useId();
  const items = facts.outside_run ?? [];
  if (items.length === 0) return null;
  return (
    <section aria-labelledby={id} data-outside-run="" className={cn('rounded-card border border-dashed border-border px-4 py-3.5 text-sm', className)}>
      <Heading id={id} className="font-semibold">
        {t('outsideRun.title')}
      </Heading>
      <p className="mt-1 text-muted-foreground">{t('outsideRun.note')}</p>
      <dl className="mt-2 flex flex-col divide-y divide-border">
        {items.map(({ code, name_ar, name_en, amount }, index) => (
          <div key={`${code}-${index}`} className="flex items-baseline justify-between gap-4 py-2">
            <dt className="min-w-0 wrap-anywhere">{pick(name_ar, name_en)}</dt>
            <dd className="shrink-0">
              <Sar halalas={amount} unit />
            </dd>
          </div>
        ))}
        {items.length > 1 ? (
          <div className="flex items-baseline justify-between gap-4 py-2 font-semibold">
            <dt>{t('outsideRun.total')}</dt>
            <dd className="shrink-0">
              <Sar halalas={items.reduce((sum, { amount }) => sum + amount, 0)} unit />
            </dd>
          </div>
        ) : null}
      </dl>
    </section>
  );
}

/** The same of the whole run, as one line beside its figures. `items` left out: only the sum is known. */
export function OutsideApart({
  total,
  items = [],
  leftOut,
  className,
}: {
  total: number | null | undefined;
  items?: RunColumns['outside_run'];
  /** What of it belongs to people the run does not pay: leaving somebody out does not hold this back. */
  leftOut: number | null | undefined;
  className?: string;
}) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  if (!total) return null;
  return (
    <p data-outside-apart="" className={cn('flex flex-wrap gap-x-4 gap-y-1 text-sm text-muted-foreground', className)}>
      <span>{t('runPage.figures.outside')}</span>
      {items.length === 1 ? null : (
        <span className="font-medium text-foreground">
          <Sar halalas={total} unit />
        </span>
      )}
      {items.map(({ code, name_ar, name_en, amount }) => (
        <span key={code}>
          {pick(name_ar, name_en)} <Sar halalas={amount} unit />
        </span>
      ))}
      {leftOut ? <span data-outside-left-out="" className="basis-full">{t('runPage.figures.outsideLeftOut', { amount: `${formatSar(leftOut)} ${t('common.sar')}` })}</span> : null}
    </p>
  );
}
