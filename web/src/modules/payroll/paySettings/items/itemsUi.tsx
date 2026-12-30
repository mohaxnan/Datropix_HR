import type { ReactNode } from 'react';
import { Badge } from '@/components/ui/badge';
import { TableRegion } from '@/modules/approvals/approvalsUi';
import { cn } from '@/lib/utils';
import { tdClasses, thClasses } from '../../payrollUi';
import { usePayrollTranslation } from '../../usePayrollTranslation';

/** `unknown`: this reader gets no answer about it. */
export type ItemState = 'on' | 'off' | 'unknown';

/** One row of the pay components: what it is called, whether it counts, how it is worked out and what can be done to it. */
export interface PayItem {
  key: string;
  name_ar: string;
  name_en: string | null;
  state: ItemState;
  /** What stands in the place of "on" or "off", when neither says it. */
  stateText?: string;
  basis?: string;
  about?: ReactNode;
  actions?: ReactNode;
}

const cell = cn(tdClasses, 'align-middle');

/** The rows of one card. On a phone what stands in the hidden columns stands under the name. */
export function ItemsTable({ label, rows, basis = false }: { label: string; rows: readonly PayItem[]; /** With the column "worked out from". */ basis?: boolean }) {
  const { t } = usePayrollTranslation();
  return (
    <TableRegion label={label}>
      <table className="w-full text-sm">
        <caption className="sr-only">{label}</caption>
        <thead className="bg-muted">
          <tr>
            <th scope="col" className={thClasses}>{t('paySettings.items.col.name')}</th>
            <th scope="col" className={thClasses}>{t('paySettings.items.col.state')}</th>
            {basis ? <th scope="col" className={cn(thClasses, 'max-md:hidden')}>{t('paySettings.items.col.basis')}</th> : null}
            <th scope="col" className={cn(thClasses, 'max-md:hidden')}>{t('paySettings.items.col.about')}</th>
            <th scope="col" className={thClasses}>
              <span className="sr-only">{t('paySettings.items.col.actions')}</span>
            </th>
          </tr>
        </thead>
        <tbody>
          {rows.map((row) => (
            <tr key={row.key} data-item={row.key} className="border-t border-border">
              <th scope="row" className={cn(cell, 'min-w-36 font-normal wrap-anywhere')}>
                {row.name_en ? (
                  <bdi lang="en" className="block">
                    {row.name_en}
                  </bdi>
                ) : null}{' '}
                <bdi lang="ar" className={cn('block', row.name_en && 'text-muted-foreground')}>
                  {row.name_ar}
                </bdi>
                <span className="mt-1 block text-control text-muted-foreground md:hidden">
                  {row.basis ? <span className="block">{row.basis}</span> : null}
                  {row.about}
                </span>
              </th>
              <td className={cell}>
                {row.state === 'unknown' ? (
                  <span className="text-muted-foreground">{t('paySettings.items.state.unknown')}</span>
                ) : (
                  <Badge tone={row.state === 'on' ? 'muted' : 'danger'}>{row.stateText ?? t(`paySettings.items.state.${row.state}`)}</Badge>
                )}
              </td>
              {basis ? <td className={cn(cell, 'max-md:hidden')}>{row.basis}</td> : null}
              <td className={cn(cell, 'max-md:hidden')}>{row.about}</td>
              <td className={cell}>
                {row.actions ? <div className="flex items-center justify-end gap-1.5">{row.actions}</div> : null}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </TableRegion>
  );
}

/** On or off, at the end of a row. Pressing it asks first: `onPress` opens the question, so it never turns by itself. */
export function RowSwitch({ on, label, settingKey, onPress }: { on: boolean; label: string; /** The setting behind it: the search of the settings finds it by this. */ settingKey?: string; onPress: () => void }) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={on}
      aria-label={label}
      data-setting={settingKey}
      onClick={onPress}
      className="inline-flex size-9 shrink-0 items-center justify-center rounded-input outline-none focus-visible:ring-2 focus-visible:ring-ring max-md:size-11"
    >
      <span aria-hidden="true" className={cn('flex h-4.5 w-8 items-center rounded-badge border px-0.5', on ? 'justify-end border-primary bg-primary' : 'justify-start border-input bg-muted')}>
        <span className={cn('size-3 rounded-badge', on ? 'bg-primary-foreground' : 'bg-muted-foreground')} />
      </span>
    </button>
  );
}
