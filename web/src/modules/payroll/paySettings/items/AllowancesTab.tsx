import type { ReactNode } from 'react';
import { Link } from '@/app/router';
import { InfoMark } from '@/components/ui/info-mark';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import { ItemsCard } from './ItemsCard';
import { useItemPage } from './useItemPage';

/**
 * The salary with the allowances every company has, then the company's own (T-0280 S2). `head` goes when the form of one
 * is open.
 */
export function AllowancesTab({ head }: { head: ReactNode }) {
  const { t } = usePayrollTranslation();
  const mayPeople = usePermissions().can(PERMISSION.employeeRead);
  const { tasks, page } = useItemPage('ALLOWANCE');
  if (page) return page;
  return (
    <>
      {head}
      <div className="flex flex-col gap-6">
        {tasks.message}
        <ItemsCard tasks={tasks} kind="ALLOWANCE" section="FIXED" />
        <ItemsCard
          tasks={tasks}
          kind="ALLOWANCE"
          section="REMAINING"
          add
          mark={
            <InfoMark label={t('paySettings.items.more.info', { name: t('paySettings.items.card.REMAINING') })}>
              <p>{t('paySettings.items.giveAllowance')}</p>
              {mayPeople ? (
                <Link href="/people/employees" className="inline-flex items-center self-start underline underline-offset-4 hover:no-underline max-md:min-h-11">
                  {t('paySettings.items.openPeople')}
                </Link>
              ) : null}
            </InfoMark>
          }
        />
        {tasks.dialog}
      </div>
    </>
  );
}
