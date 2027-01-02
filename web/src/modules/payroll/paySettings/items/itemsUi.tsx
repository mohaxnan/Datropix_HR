import type { ReactNode } from 'react';
import { Badge } from '@/components/ui/badge';
import { TableRegion } from '@/modules/approvals/approvalsUi';
import { cn } from '@/lib/utils';
import { tdClasses, thClasses } from '../../payrollUi';
import { usePayrollTranslation } from '../../usePayrollTranslation';

/** `unknown`: this reader gets no answer about it. */
export type ItemState = 'on' | 'off' | 'unknown';

/** One row of the pay components: what it is called, whether it counts, how it is worked out and what can be done to it. */
export interface ItemRow {
  key: string;
  name_ar: string;
  name_en: string | null;
  state: ItemState;
  /** What stands in the place of "on" or "off", when neither says it. */
  stateText?: string;
  basis?: ReactNode;
  about?: ReactNode;
  actions?: ReactNode;
}

const cell = cn(tdClasses, 'align-middle max-sm:px-2');
const head = cn(thClasses, 'max-sm:px-2');

/** How high a table may be before it scrolls in its own box, under its head. */
const HEIGHT = { short: 'md:max-h-91', normal: 'md:max-h-100', tall: 'md:max-h-125' } as const;

/** The rows of one card. On a narrow screen what stands in the hidden columns stands under the name, and the page scrolls. */
export function ItemsTable({ label, rows, height = 'normal', basis = false, state = true }: { label: string; rows: readonly ItemRow[]; height?: keyof typeof HEIGHT; /** Without it nothing is said of on and off. */ state?: boolean; /** With the column "worked out from". */ basis?: boolean }) {
  const { t } = usePayrollTranslation();
  return (
    // The padding keeps what has the focus clear of the head.
    <TableRegion label={label} className={cn('md:scroll-pt-14', HEIGHT[height])}>
      <table className="w-full text-sm">
        <caption className="sr-only">{label}</caption>
        <thead className="bg-muted md:sticky md:top-0 md:z-1">
          <tr>
            <th scope="col" className={head}>{t('paySettings.items.col.name')}</th>
            {state ? <th scope="col" className={head}>{t('paySettings.items.col.state')}</th> : null}
            {basis ? <th scope="col" className={cn(head, 'max-lg:hidden')}>{t('paySettings.items.col.basis')}</th> : null}
            <th scope="col" className={cn(head, 'max-lg:hidden')}>{t('paySettings.items.col.about')}</th>
            <th scope="col" className={head}>
              <span className="sr-only">{t('paySettings.items.col.actions')}</span>
            </th>
          </tr>
        </thead>
        <tbody>
          {rows.map((row) => (
            <tr key={row.key} data-item={row.key} className="border-t border-border">
              <th scope="row" className={cn(cell, 'min-w-28 font-normal wrap-anywhere')}>
                {row.name_en ? (
                  <span className="block font-medium">
                    <bdi lang="en">{row.name_en}</bdi>
                  </span>
                ) : null}{' '}
                <span className={cn('block', row.name_en && 'text-muted-foreground')}>
                  <bdi lang="ar">{row.name_ar}</bdi>
                </span>
                <span className="mt-1 block text-control text-muted-foreground lg:hidden">
                  {row.basis ? <span className="mb-1 block">{row.basis}</span> : null}
                  {row.about}
                </span>
              </th>
              {state ? (
                <td className={cell}>
                  {row.state === 'unknown' ? (
                    <span className="text-muted-foreground">{row.stateText ?? t('paySettings.items.state.unknown')}</span>
                  ) : (
                    <Badge tone={row.state === 'on' ? 'active' : 'danger'}>{row.stateText ?? t(`paySettings.items.state.${row.state}`)}</Badge>
                  )}
                </td>
              ) : null}
              {basis ? <td className={cn(cell, 'max-lg:hidden')}>{row.basis}</td> : null}
              <td className={cn(cell, 'max-lg:hidden')}>{row.about}</td>
              <td className={cell}>
                {row.actions ? <div className="flex items-center justify-end gap-1.5 max-sm:w-22 max-sm:flex-wrap max-sm:gap-0">{row.actions}</div> : null}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </TableRegion>
  );
}

/** On or off, at the end of a row. Pressing it asks first: `onPress` opens the question, so it never turns by itself. Without it the switch is locked. */
export function RowSwitch({ on, label, onPress }: { on: boolean; label: string; onPress?: () => void }) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={on}
      aria-label={label}
      title={onPress ? undefined : label}
      disabled={!onPress}
      onClick={onPress}
      className="inline-flex size-9 shrink-0 items-center justify-center rounded-input outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:cursor-not-allowed max-md:size-11"
    >
      <span aria-hidden="true" className={cn('flex h-4.5 w-8 items-center rounded-badge border px-0.5', !onPress ? 'border-border bg-border' : on ? 'border-primary bg-primary' : 'border-input bg-muted', on ? 'justify-end' : 'justify-start')}>
        <span className={cn('size-3 rounded-badge', !onPress ? 'bg-card' : on ? 'bg-primary-foreground' : 'bg-muted-foreground')} />
      </span>
    </button>
  );
}
