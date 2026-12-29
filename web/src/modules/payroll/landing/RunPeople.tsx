import { Link } from '@/app/router';
import { ApiFailureState, LoadingState } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Ltr, TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { useEmployeeDirectory } from '@/modules/time/timeUi';
import { PAYROLL_PATHS } from '../paths';
import type { PayrollRun } from '../payrollTypes';
import { useAllPayslips } from '../run/payslips';
import { RunDrawer } from '../run/RunDrawer';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { bodyCell, headCell } from './GroupList';

/** The people the calculated run pays: name, number and pay group. */
export function RunPeople({ run, group, groupId, settings, onClose }: { run: PayrollRun; group: string; groupId: string | null; /** The settings are worth opening for this reader. */ settings: boolean; onClose: () => void }) {
  const { t } = usePayrollTranslation();
  const pick = usePick();
  const directory = useEmployeeDirectory();
  const { state, reload } = useAllPayslips(run.id, run.calculated_at);
  return (
    <RunDrawer title={t('landing.peopleList.title')} onClose={onClose}>
      {settings ? (
        <Button asChild variant="outline" className="self-start max-md:h-11">
          <Link href={groupId ? PAYROLL_PATHS.payGroup(groupId, 'people') : PAYROLL_PATHS.payGroups}>{t('landing.peopleList.settings')}</Link>
        </Button>
      ) : null}
      {state.status === 'loading' ? (
        <LoadingState lines={5} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} />
      ) : state.data.payslips.length === 0 ? (
        <p className="text-sm text-muted-foreground">{t('groups.nobody.title')}</p>
      ) : (
        <TableRegion label={t('landing.peopleList.title')}>
          <table className="w-full text-sm">
            <caption className="sr-only">{t('landing.peopleList.title')}</caption>
            <thead className="bg-muted">
              <tr>
                <th scope="col" className={headCell}>{t('landing.peopleList.name')}</th>
                <th scope="col" className={headCell}>{t('landing.peopleList.code')}</th>
                <th scope="col" className={headCell}>{t('landing.peopleList.group')}</th>
              </tr>
            </thead>
            <tbody>
              {state.data.payslips.map(({ employee_id: id, employee_code: code }) => {
                // An older server leaves the names out: the list of employees knows them.
                const person = state.data.people.get(id);
                const name = person?.full_name_ar ? pick(person.full_name_ar, person.full_name_en || person.full_name_ar) : directory.name(id) || t('common.unknownEmployee');
                return (
                  <tr key={id} className="border-t border-border">
                    <th scope="row" className={`${bodyCell} font-medium`}>
                      <Link href={PAYROLL_PATHS.payslip(run.id, id)} className="underline-offset-4 hover:underline">
                        {name}
                      </Link>
                    </th>
                    <td className={bodyCell}><Ltr>{code}</Ltr></td>
                    <td className={bodyCell}>{group}</td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </TableRegion>
      )}
    </RunDrawer>
  );
}
