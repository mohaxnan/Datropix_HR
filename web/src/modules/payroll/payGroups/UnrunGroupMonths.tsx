import { useEffect, useState } from 'react';
import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import { useApiClient } from '@/lib/api';
import { callApi } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { useMonthLabel } from '@/modules/time/timeUi';
import { PAYROLL_PATHS } from '../paths';
import { payrollApi } from '../payrollApi';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { type PayGroupUnrunMonth, hasLaterRun } from './payGroupsModel';
import { useGroupName } from './PayGroupUi';

const keyOf = (group: PayGroupUnrunMonth) => `${group.pay_group_id}/${group.month}`;

/**
 * Whether each group may get the run of its month: true = it has a live run of a later month, so the server refuses
 * it; false = it may; absent = not known (still read, or the read failed), so nothing is offered. Read only for
 * whoever may create a run.
 */
function useBlockedByLaterRun(groups: readonly PayGroupUnrunMonth[], wanted: boolean): ReadonlyMap<string, boolean> {
  const client = useApiClient();
  const [blocked, setBlocked] = useState<ReadonlyMap<string, boolean>>(new Map());
  const asked = wanted ? groups.map(keyOf).join(' ') : '';
  useEffect(() => {
    if (!asked) return;
    let left = false;
    void Promise.all(
      asked.split(' ').map(async (key) => {
        const [id, month] = key.split('/') as [string, string];
        // Newest month first, so the first page answers it.
        const runs = await callApi(() => payrollApi.listRuns(client, { pay_group_id: id }));
        return runs.ok ? ([[key, hasLaterRun(runs.data.items, month)]] as const) : [];
      }),
    ).then((answers) => {
      if (!left) setBlocked(new Map(answers.flat()));
    });
    return () => {
      left = true;
    };
  }, [client, asked]);
  return blocked;
}

/**
 * On the month page (T-0250, q852-6): the pay groups of the legal entity that have people for a month they never
 * ran, each with its oldest such month and the way to where that run is opened. The steps and the check of the page
 * read the main group's run only, so without this nobody would see that those people are paid by no run. Nothing is
 * shown when the server names no group. A group with a run of a later month is told so and offered no button: the
 * server refuses the older month (EARLIER_THAN_LATEST).
 */
export function UnrunGroupMonths({ entity, groups }: { entity: string; groups: readonly PayGroupUnrunMonth[] }) {
  const { t } = usePayrollTranslation();
  const groupName = useGroupName();
  const monthLabel = useMonthLabel();
  const mayCreate = usePermissions().can(PERMISSION.payrollRunManage);
  const blocked = useBlockedByLaterRun(groups, mayCreate);
  if (groups.length === 0) return null;
  const allBlocked = groups.every((group) => blocked.get(keyOf(group)) === true);
  return (
    <section aria-labelledby="unrun-groups" className="mb-8 rounded-card border border-warning-border bg-warning-bg p-4 text-sm text-warning-fg">
      <h2 id="unrun-groups" className="font-semibold">
        {t('groups.unrun.title', { count: groups.length })}
      </h2>
      <p className="mt-1">{t('groups.unrun.about')}</p>
      <ul className="mt-3 divide-y divide-warning-border rounded-input border border-warning-border bg-card text-card-foreground">
        {groups.map((group) => {
          const month = monthLabel(group.month);
          const isBlocked = blocked.get(keyOf(group));
          return (
            <li key={group.pay_group_id} className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2 p-3">
              <div className="min-w-0 flex-1 basis-60">
                <bdi className="font-semibold">{groupName(group)}</bdi>
                <p>{t('groups.unrun.oldest', { month })}</p>
                {mayCreate && isBlocked ? <p className="mt-1">{t('groups.unrun.laterRun', { month })}</p> : null}
              </div>
              {mayCreate && isBlocked === false ? (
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
      {mayCreate && allBlocked ? null : <p className="mt-3">{t(mayCreate ? 'groups.unrun.next' : 'groups.unrun.nextReader')}</p>}
    </section>
  );
}
