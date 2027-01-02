import { Link } from '@/app/router';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { Ltr, TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { PAYROLL_PATHS } from '../paths';
import { PeopleSearch } from '../payGroups/peopleUi';
import { useMemberPages } from '../payGroups/useMemberPages';
import { RunDrawer } from '../run/RunDrawer';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { usePayrunTranslation } from '../usePayrunTranslation';
import { bodyCell, headCell } from './GroupList';

/** Whom the group has in a month that has no calculated run yet: the people its run will pay (T-0278). */
export function GroupMembers({ groupId, name, month, settings, onClose }: { groupId: string; name: string; month: string; /** The settings are worth opening for this reader. */ settings: boolean; onClose: () => void }) {
  const { t } = usePayrollTranslation();
  const { t: words } = usePayrunTranslation();
  const pick = usePick();
  const monthLabel = useMonthLabel();
  const list = useMemberPages(groupId, { month, who: 'MEMBERS' });
  const title = words('timeline.people.title', { group: name, month: monthLabel(month) });
  return (
    <RunDrawer title={title} description={words('timeline.people.about')} onClose={onClose}>
      <div className="flex flex-wrap items-center justify-between gap-3">
        <PeopleSearch value={list.typed} onChange={list.setTyped} />
        {settings ? (
          <Button asChild variant="outline" className="max-md:h-11">
            <Link href={PAYROLL_PATHS.payGroup(groupId, 'people')}>{t('landing.peopleList.settings')}</Link>
          </Button>
        ) : null}
      </div>
      {list.state.status === 'loading' ? (
        <LoadingState lines={5} />
      ) : list.state.status === 'failed' ? (
        <ApiFailureState failure={list.state.failure} onRetry={list.reload} />
      ) : list.people.length === 0 ? (
        <p role="status" className="text-sm text-muted-foreground">{words(list.searched ? 'timeline.people.notFound' : 'timeline.people.none')}</p>
      ) : (
        <>
          <p aria-live="polite" className="text-sm text-muted-foreground tabular-nums">{words('timeline.people.count', { n: list.total })}</p>
          <TableRegion label={title}>
            <table className="w-full text-sm">
              <caption className="sr-only">{title}</caption>
              <thead className="bg-muted">
                <tr>
                  <th scope="col" className={headCell}>{words('timeline.people.name')}</th>
                  <th scope="col" className={headCell}>{words('timeline.people.code')}</th>
                  <th scope="col" className={headCell}>{words('timeline.people.unit')}</th>
                </tr>
              </thead>
              <tbody>
                {list.people.map(({ employee, org_unit_name_ar: unitAr, org_unit_name_en: unitEn }) => (
                  <tr key={employee.id} className="border-t border-border">
                    <th scope="row" className={`${bodyCell} font-medium`}>{pick(employee.full_name_ar, employee.full_name_en)}</th>
                    <td className={bodyCell}><Ltr>{employee.employee_code}</Ltr></td>
                    <td className={bodyCell}>{unitAr ? pick(unitAr, unitEn ?? '') : '—'}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </TableRegion>
          {list.more ? (
            <div className="flex flex-col items-center gap-2">
              {list.more.state === 'failed' ? <InlineMessage tone="warning" role="alert">{words('timeline.people.moreFailed')}</InlineMessage> : null}
              <Button type="button" variant="outline" className="max-md:h-11" disabled={list.more.state === 'loading'} onClick={list.more.show}>
                {words(list.more.state === 'loading' ? 'timeline.people.moreLoading' : 'timeline.people.more')}
              </Button>
            </div>
          ) : null}
        </>
      )}
    </RunDrawer>
  );
}
