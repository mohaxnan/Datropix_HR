import type { ReactNode } from 'react';
import { InfoMark } from '@/components/ui/info-mark';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { ItemsCard } from './ItemsCard';
import { useItemPage } from './useItemPage';

/** What attendance brings into a wage, then the additions or the deductions somebody enters by hand: the ready ones and those of the company. */
export function VariableTab({ kind, head, scope, group, onGroupGone, before }: { kind: 'ADDITION' | 'DEDUCTION'; head: ReactNode; /** For whom the page is shown. */ scope: ReactNode; /** The pay group that is chosen above: the switches below are those of it. */ group?: { id: string; name: string }; onGroupGone?: () => void; before: ReactNode }) {
  const { t } = usePayrollTranslation();
  const { tasks, page } = useItemPage(kind, group?.id);
  if (page) return page;
  return (
    <>
      {head}
      <div className="flex flex-col gap-6">
        {scope}
        {before}
        <div className="flex flex-col gap-3">
          {tasks.message}
          <ItemsCard
            tasks={tasks}
            kind={kind}
            section="VARIABLE"
            add
            group={group}
            onGroupGone={onGroupGone}
            mark={
              group ? (
                <InfoMark label={t('paySettings.items.more.info', { name: t(`paySettings.items.card.${kind}`) })}>
                  <p>{t('paySettings.items.groupSwitch.list')}</p>
                </InfoMark>
              ) : undefined
            }
          />
          {tasks.dialog}
        </div>
      </div>
    </>
  );
}
