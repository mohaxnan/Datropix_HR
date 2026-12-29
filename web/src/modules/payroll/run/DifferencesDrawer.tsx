import { PlusIcon, UserXIcon } from 'lucide-react';
import { ApiFailureState, LoadingState } from '@/components/states';
import { InlineMessage } from '@/components/ui/field';
import type { LoadState } from '@/lib/apiResult';
import { cn } from '@/lib/utils';
import { Badge, usePick } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { comparedItems } from '../payrollModel';
import type { ComparisonItem, RunComparison } from '../payrollTypes';
import { Sar } from '../payrollUi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { SideDrawer } from './SideDrawer';

/**
 * Whose pay is not what it was the month before (T-0278 S4): what changed for him, and by how much. Who, how much and the
 * three nets are the server's (`/comparison`), the largest difference first. It names nobody by itself: who is not in
 * the reader's employee list stands with his number.
 */
export function DifferencesDrawer({
  comparison,
  onRetry,
  nameOf,
  joinedNow,
  outdated,
  onClose,
}: {
  comparison: LoadState<RunComparison>;
  onRetry: () => void;
  /** Null = not in the reader's list. */
  nameOf: (id: string) => string | null;
  /** Hired in the month of the run: only then is he "new". */
  joinedNow: (id: string) => boolean;
  /** Changed after the calculation. */
  outdated: boolean;
  onClose: () => void;
}) {
  const { t } = usePayrollTranslation();
  const monthLabel = useMonthLabel();
  const data = comparison.status === 'ready' ? comparison.data : null;
  const month = data ? monthLabel(data.previous_month) : '';
  const differs = comparedItems(data)?.filter(({ change, net_difference: by }) => change !== 'SAME' || by !== 0);
  return (
    <SideDrawer title={data ? t('tools.differences.title', { month }) : t('tools.differences.open')} onClose={onClose}>
      {comparison.status === 'loading' ? <LoadingState lines={6} /> : null}
      {comparison.status === 'failed' ? <ApiFailureState failure={comparison.failure} onRetry={onRetry} /> : null}
      {data && outdated ? (
        <InlineMessage tone="warning" role="status">
          {t('totals.old')}
        </InlineMessage>
      ) : null}
      {data && !differs ? <p className="text-sm text-muted-foreground">{t(data.previous_run_id ? 'totals.emptyPrevious' : 'totals.noPrevious', { month })}</p> : null}
      {data && differs ? (
        <>
          {/* The whole run, those left out too: said, because the figures of the page are of those who are paid. */}
          <p className="text-sm text-muted-foreground">
            {t('totals.vsPrevious', { month })} <Signed halalas={data.net_difference} />
          </p>
          {differs.length === 0 ? <p className="text-sm">{t('tools.differences.none', { month })}</p> : <DifferencesTable items={differs} names={data.names ?? []} month={month} nameOf={nameOf} joinedNow={joinedNow} />}
        </>
      ) : null}
    </SideDrawer>
  );
}

function DifferencesTable({ items, names, month, nameOf, joinedNow }: { items: readonly ComparisonItem[]; names: NonNullable<RunComparison['names']>; month: string; nameOf: (id: string) => string | null; joinedNow: (id: string) => boolean }) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const itemName = (code: string) => {
    const found = names.find((one) => one.code === code);
    return found ? pick(found.name_ar, found.name_en) : code;
  };
  return (
    <table data-own-rows="" className="w-full text-sm">
      <caption className="sr-only">{t('tools.differences.title', { month })}</caption>
      <thead>
        <tr className="border-b border-border text-muted-foreground">
          <th scope="col" className="py-2 pe-3 text-start font-medium">
            {t('col.employee')}
          </th>
          <th scope="col" className="py-2 text-end font-medium">
            {t('tools.differences.by')}
          </th>
        </tr>
      </thead>
      <tbody>
        {items.map((item) => {
          const name = nameOf(item.employee_id);
          return (
            <tr key={item.employee_id} data-difference={item.change} className="border-b border-border">
              <th scope="row" className="py-2.5 pe-3 text-start font-semibold wrap-anywhere">
                {name ?? <bdi dir="ltr">{item.employee_code}</bdi>}
                <span className="block font-normal text-muted-foreground">
                  {item.change === 'NEW' || item.change === 'REMOVED' ? (
                    <Badge tone={item.change === 'NEW' ? 'info' : 'muted'} icon={item.change === 'NEW' ? PlusIcon : UserXIcon}>
                      {t(item.change === 'REMOVED' ? 'tools.differences.gone' : joinedNow(item.employee_id) ? 'diff.NEW' : 'diff.NOT_PREVIOUS')}
                    </Badge>
                  ) : (
                    item.changed_codes.map(itemName).join(t('common.comma'))
                  )}
                </span>
              </th>
              <td className="py-2.5 text-end align-middle whitespace-nowrap">
                <Signed halalas={item.net_difference} />
              </td>
            </tr>
          );
        })}
      </tbody>
    </table>
  );
}

/** More or less than before: the sign and a word say it, the colour only repeats it. */
function Signed({ halalas }: { halalas: number }) {
  const { t } = usePayrollTranslation();
  if (halalas === 0) return <span>{t('diff.same')}</span>;
  return (
    <span className={cn(halalas > 0 ? 'text-success-fg' : 'text-danger-fg')}>
      <Sar halalas={halalas} signed /> <span className="sr-only">{t(halalas > 0 ? 'diff.up' : 'diff.down')}</span>
    </span>
  );
}
