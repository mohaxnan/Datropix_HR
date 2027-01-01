import type { ReactNode } from 'react';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { ItemsCard } from './ItemsCard';
import { useItemPage } from './useItemPage';

/** What attendance brings into a wage, then the additions or the deductions somebody enters by hand: the ready ones and those of the company. */
export function VariableTab({ kind, head, scope, oneList = false, before, after }: { kind: 'ADDITION' | 'DEDUCTION'; head: ReactNode; /** For whom the page is shown, where that can be chosen. */ scope?: ReactNode; /** A pay group is chosen above, and the list below is not of it alone. */ oneList?: boolean; before: ReactNode; after?: ReactNode }) {
  const { t } = usePayrollTranslation();
  const { tasks, page } = useItemPage(kind);
  if (page) return page;
  return (
    <>
      {head}
      <div className="flex flex-col gap-6">
        {scope ?? <p className="text-sm text-muted-foreground">{t('paySettings.items.everyGroup')}</p>}
        {before}
        <div className="flex flex-col gap-3">
          {tasks.message}
          <ItemsCard tasks={tasks} kind={kind} section="VARIABLE" add>
            {oneList ? <p className="text-sm text-muted-foreground">{t('paySettings.items.amount.listOfCompany')}</p> : null}
          </ItemsCard>
          {tasks.dialog}
        </div>
        {after}
      </div>
    </>
  );
}
