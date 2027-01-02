import type { ReactNode } from 'react';
import { Badge } from '@/components/ui/badge';
import { TableRegion } from '@/modules/approvals/approvalsUi';
import { cn } from '@/lib/utils';
import { tdClasses, thClasses } from '../../payrollUi';
import { InfoMark } from '@/components/ui/info-mark';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { useItemName } from './itemName';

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
  /** What the list leaves to a mark beside the name. `warning`: something of it needs a look. */
  more?: { tone: 'info' | 'warning'; lines: readonly ReactNode[] };
  actions?: ReactNode;
}

const cell = cn(tdClasses, 'align-middle max-sm:px-2');
const head = cn(thClasses, 'max-sm:px-2');

/** How high a table may be before it scrolls in its own box, under its head. */
const HEIGHT = { short: 'md:max-h-91', normal: 'md:max-h-100', tall: 'md:max-h-125' } as const;

/** The rows of one card. On a narrow screen what stands in the hidden columns stands under the name, and the page scrolls. */
export function ItemsTable({ label, rows, height = 'normal', basis = false, state = true }: { label: string; rows: readonly ItemRow[]; height?: keyof typeof HEIGHT; /** Without it nothing is said of on and off. */ state?: boolean; /** With the column "worked out from". */ basis?: boolean }) {
  const { t } = usePayrollTranslation();
  const nameOf = useItemName();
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
                <span className="flex items-center gap-1">
                  <span className="min-w-0">
                    {row.name_en ? (
                      <span className="block font-medium">
                        <bdi lang="en">{row.name_en}</bdi>
                      </span>
                    ) : null}{' '}
                    <span className={cn('block', row.name_en && 'text-muted-foreground')}>
                      <bdi lang="ar">{row.name_ar}</bdi>
                    </span>
                  </span>
                  {row.more && row.more.lines.length > 0 ? (
                    <InfoMark tone={row.more.tone} label={t(row.more.tone === 'warning' ? 'paySettings.items.more.warning' : 'paySettings.items.more.info', { name: nameOf(row) })}>
                      {row.more.lines.map((line, index) => (
                        <div key={index} className="wrap-anywhere">{line}</div>
                      ))}
                    </InfoMark>
                  ) : null}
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

/**
 * On or off, at the end of a row. It turns when the change is saved, not when it is pressed. Without `onPress` the switch is locked; `why` says
 * the reason. An off one is white with a thin border and a grey knob, as `Switch` is in these pages. `busy`: a change of it is on its way.
 */
export function RowSwitch({ on, label, why, busy = false, onPress }: { on: boolean; label: string; why?: string; busy?: boolean; onPress?: () => void }) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={on}
      aria-label={why ? `${label}. ${why}` : label}
      aria-busy={busy || undefined}
      title={onPress ? undefined : (why ?? label)}
      disabled={!onPress}
      onClick={onPress}
      className="inline-flex size-9 shrink-0 items-center justify-center rounded-input outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:cursor-not-allowed aria-busy:opacity-60 max-md:size-11"
    >
      <span aria-hidden="true" className={cn('flex h-4.5 w-8 items-center rounded-badge border px-0.5', on ? (onPress ? 'border-primary bg-primary' : 'border-border bg-border') : cn('bg-card', onPress ? 'border-input' : 'border-border'), on ? 'justify-end' : 'justify-start')}>
        <span className={cn('size-3 rounded-badge', on ? (onPress ? 'bg-primary-foreground' : 'bg-card') : onPress ? 'bg-input' : 'bg-border')} />
      </span>
    </button>
  );
}
