import { type ReactNode, useId } from 'react';
import { HandCoinsIcon } from 'lucide-react';
import { cn } from '@/lib/utils';
import { Badge, usePick } from '@/modules/approvals/approvalsUi';
import { isOutside } from './EntryWayField';
import { LineFormula } from './formula/LineFormula';
import { OvertimeSteps } from './OvertimeExplanation';
import { type OutsideItem, byHandSums, overtimeMinutes } from './overtimeHours';
import { formatHours, formatSar } from './payrollModel';
import type { Payslip, RunColumns, RunEntry } from './payrollTypes';
import { Sar } from './payrollUi';
import { usePayrollTranslation } from './usePayrollTranslation';

// Additions and overtime (S3o) recorded in the run and paid by hand outside it (T-0280 S3f): always beside the pay, never part of it, and
// never called paid here: what was paid is recorded once the run is locked (`outsidePayments`, S3m-4).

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

/** How overtime paid by hand was calculated, as under a line of the payslip. */
export function OutsideOvertimeSteps({ item, facts }: { item: OutsideItem; facts: Payslip['facts'] }) {
  const { t } = usePayrollTranslation();
  if (item.code !== 'OVERTIME') return null;
  const { sheet, entered } = overtimeMinutes(facts);
  return (
    <div className="flex flex-col gap-2 empty:hidden">
      {item.overtime ? <OvertimeSteps basis={item.overtime} line={{ amount: item.amount, quantity: item.minutes ?? null, formula: item.formula }} /> : null}
      {item.formula ? <LineFormula basis={item.formula} code={item.code} /> : null}
      {/* The rule is of all his hours, and the amount here only of those paid by hand. */}
      {item.formula && sheet + entered > 0 ? <p className="text-xs text-muted-foreground">{t('outsideRun.allHours')}</p> : null}
    </div>
  );
}

/** The part of an attendance difference that is paid by hand (T-0280 S3o); below zero he got more by hand than is right now. */
export function ByHandPart({ amount }: { amount: number | null | undefined }) {
  const { t } = usePayrollTranslation();
  if (!amount) return null;
  return (
    <span data-by-hand="" className="block w-full text-xs text-muted-foreground">
      {t(amount > 0 ? 'outsideRun.part' : 'outsideRun.partOver')} <Sar halalas={Math.abs(amount)} unit />
    </span>
  );
}

/** What was recorded by hand beyond what is due: beside the total, never in it. */
export function ByHandExcess({ halalas, short = false }: { halalas: number | null | undefined; /** In a cell of the table. */ short?: boolean }) {
  const { t } = usePayrollTranslation();
  if (!halalas) return null;
  return (
    <span data-by-hand-excess="" className={short ? 'text-xs font-normal text-muted-foreground' : undefined}>
      {t(short ? 'outsideRun.excessShort' : 'outsideRun.excess')} <Sar halalas={halalas} unit={!short} />
    </span>
  );
}

/** What one person is paid by hand, under his net. Nothing when there is none. */
export function OutsideRunSection({ facts, heading: Heading = 'h3', className, children }: { /** Once the run is locked: what of it is recorded as paid (`PersonByHand`). */ children?: ReactNode; facts: Payslip['facts']; heading?: 'h2' | 'h3'; className?: string }) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const id = useId();
  const items = facts.outside_run ?? [];
  if (items.length === 0) return null;
  const { toPay, excess } = byHandSums(items);
  return (
    <section aria-labelledby={id} data-outside-run="" className={cn('rounded-card border border-dashed border-border px-4 py-3.5 text-sm', className)}>
      <Heading id={id} className="font-semibold">
        {t('outsideRun.title')}
      </Heading>
      <p className="mt-1 text-muted-foreground">{t('outsideRun.note')}</p>
      <dl className="mt-2 flex flex-col divide-y divide-border">
        {items.map((item, index) => (
          <div key={`${item.code}-${index}`} className="flex flex-wrap items-baseline justify-between gap-x-4 gap-y-2 py-2">
            <dt className="min-w-0 flex-1 wrap-anywhere">
              {pick(item.name_ar, item.name_en)}
              {item.minutes ? <span className="block text-xs text-muted-foreground">{t('payslip.hours', { h: formatHours(item.minutes) })}</span> : null}
              {item.amount < 0 ? <span className="block text-xs text-muted-foreground">{t('outsideRun.over')}</span> : null}
            </dt>
            <dd className="shrink-0">
              <Sar halalas={item.amount} unit />
            </dd>
            {item.overtime || item.formula ? (
              <dd className="basis-full">
                <OutsideOvertimeSteps item={item} facts={facts} />
              </dd>
            ) : null}
          </div>
        ))}
        {items.length > 1 ? (
          <div className="flex items-baseline justify-between gap-4 py-2 font-semibold">
            <dt>{t('outsideRun.total')}</dt>
            <dd className="shrink-0">
              <Sar halalas={toPay} unit />
            </dd>
          </div>
        ) : null}
      </dl>
      {items.length > 1 && excess > 0 ? (
        <p className="text-muted-foreground">
          <ByHandExcess halalas={excess} />
        </p>
      ) : null}
      {children}
    </section>
  );
}

/** The same of the whole run, as one line beside its figures. `items` left out: only the sum is known. */
export function OutsideApart({
  total,
  excess,
  items = [],
  leftOut,
  className,
  children,
}: {
  children?: ReactNode;
  /** The amounts to pay alone. */
  total: number | null | undefined;
  /** What was recorded beyond what is due; the server says it beside the total. */
  excess: number | null | undefined;
  items?: RunColumns['outside_run'];
  /** What of it belongs to people the run does not pay: leaving somebody out does not hold this back. */
  leftOut: number | null | undefined;
  className?: string;
}) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  if (!total && !excess) return null;
  // An item of which somebody only got too much has nothing to pay.
  const toPay = items.filter(({ amount }) => amount > 0);
  return (
    <p data-outside-apart="" className={cn('flex flex-wrap gap-x-4 gap-y-1 text-sm text-muted-foreground', className)}>
      <span>{t('runPage.figures.outside')}</span>
      {toPay.length === 1 ? null : (
        <span className="font-medium text-foreground">
          <Sar halalas={total ?? 0} unit />
        </span>
      )}
      {toPay.map(({ code, name_ar, name_en, amount }) => (
        <span key={code}>
          {pick(name_ar, name_en)} <Sar halalas={amount} unit />
        </span>
      ))}
      <ByHandExcess halalas={excess} />
      {children}
      {leftOut ? <span data-outside-left-out="" className="basis-full">{t('runPage.figures.outsideLeftOut', { amount: `${formatSar(leftOut)} ${t('common.sar')}` })}</span> : null}
    </p>
  );
}
