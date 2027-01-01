import type { ReactNode } from 'react';
import { Link } from '@/app/router';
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
        <ItemsCard tasks={tasks} kind="ALLOWANCE" section="REMAINING" add>
          <p className="max-w-prose text-sm text-muted-foreground">
            {t('paySettings.items.giveAllowance')}{' '}
            {mayPeople ? (
              <Link href="/people/employees" className="inline-flex items-center underline underline-offset-4 hover:no-underline max-md:min-h-11">
                {t('paySettings.items.openPeople')}
              </Link>
            ) : null}
          </p>
        </ItemsCard>
        {tasks.dialog}
      </div>
    </>
  );
}
