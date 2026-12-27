import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { useMonthLabel } from '@/modules/time/timeUi';
import { PAYROLL_PATHS } from '../paths';
import { usePayrollTranslation } from '../usePayrollTranslation';
import type { PayGroupUnrunMonth } from './payGroupsModel';
import { useGroupName } from './PayGroupUi';

/**
 * On the month page (T-0250, q852-6): the pay groups of the legal entity that have people for a month they never
 * ran, each with its oldest such month and the way to where that run is opened. The steps and the check of the page
 * read the main group's run only, so without this nobody would see that those people are paid by no run. Nothing is
 * shown when the server names no group.
 */
export function UnrunGroupMonths({ entity, groups }: { entity: string; groups: readonly PayGroupUnrunMonth[] }) {
  const { t } = usePayrollTranslation();
  const groupName = useGroupName();
  const monthLabel = useMonthLabel();
  const mayCreate = usePermissions().can(PERMISSION.payrollRunManage);
  if (groups.length === 0) return null;
  return (
    <section aria-labelledby="unrun-groups" className="mb-8 rounded-card border border-warning-border bg-warning-bg p-4 text-sm text-warning-fg">
      <h2 id="unrun-groups" className="font-semibold">
        {t('groups.unrun.title', { count: groups.length })}
      </h2>
      <p className="mt-1">{t('groups.unrun.about')}</p>
      <ul className="mt-3 divide-y divide-warning-border rounded-input border border-warning-border bg-card text-card-foreground">
        {groups.map((group) => {
          const month = monthLabel(group.month);
          return (
            <li key={group.pay_group_id} className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2 p-3">
              <p className="min-w-0 flex-1 basis-60">
                <bdi className="font-semibold">{groupName(group)}</bdi>
                <span className="block">{t('groups.unrun.oldest', { month })}</span>
              </p>
              {mayCreate ? (
                <Button asChild variant="outline" size="sm" className="max-md:h-11">
                  {/* The main group's run is the run of the legal entity: the dialog offers it first without a group in the address. */}
                  <Link href={PAYROLL_PATHS.newRun(entity, group.month, group.is_default ? null : group.pay_group_id)}>
                    {t('groups.unrun.create', { month })} <span className="sr-only">({groupName(group)})</span>
                  </Link>
                </Button>
              ) : null}
            </li>
          );
        })}
      </ul>
      <p className="mt-3">{t(mayCreate ? 'groups.unrun.next' : 'groups.unrun.nextReader')}</p>
    </section>
  );
}
