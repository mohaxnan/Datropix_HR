import type { ReactNode } from 'react';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { ItemsCard } from './ItemsCard';
import { useItemPage } from './useItemPage';

/** What attendance brings into a wage, then the additions or the deductions somebody enters by hand: the ready ones and those of the company. */
export function VariableTab({ kind, head, before, after }: { kind: 'ADDITION' | 'DEDUCTION'; head: ReactNode; before: ReactNode; after?: ReactNode }) {
  const { t } = usePayrollTranslation();
  const { tasks, page } = useItemPage(kind);
  if (page) return page;
  return (
    <>
      {head}
      <div className="flex flex-col gap-6">
        <p className="text-sm text-muted-foreground">{t('paySettings.items.everyGroup')}</p>
        {before}
        <div className="flex flex-col gap-3">
          {tasks.message}
          <ItemsCard tasks={tasks} kind={kind} section="VARIABLE" add />
          {tasks.dialog}
        </div>
        {after}
      </div>
    </>
  );
}
