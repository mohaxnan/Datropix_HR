import { useState } from 'react';
import { Link } from '@/app/router';
import { ApiFailureState, LoadingState } from '@/components/states';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { useDateFormatters } from '@/lib/date';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { Ltr, TableRegion, usePick } from '@/modules/approvals/approvalsUi';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { payrollApi } from '../payrollApi';
import type { PayrollRun } from '../payrollTypes';
import { RunDrawer } from '../run/RunDrawer';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { bodyCell, headCell } from './GroupList';
import { FormSwitch } from './parts';
import { ADDED_TABS, type AddedTab, addedIn } from './runActivityModel';

/** Who came to a run since its last calculation (T-0280): the new ones, and those moved here. A run that was sent is not calculated unless it comes back (q1133-6). */
export function AddedPeople({ run, onClose }: { run: PayrollRun; onClose: () => void }) {
  const { t } = usePayrollTranslation();
  const client = useApiClient();
  const dates = useDateFormatters();
  const pick = usePick();
  const mayOpen = usePermissions().can(PERMISSION.employeeRead);
  const [chosen, setChosen] = useState<AddedTab | null>(null);
  const { state, reload } = useApiLoad(() => payrollApi.runAddedPeople(client, run.id), [client, run.id]);
  const all = state.status === 'ready' ? state.data.items : [];
  // Where only people were moved here the panel does not open on an empty list.
  const tab = chosen ?? (addedIn(all, 'new').length === 0 && all.length > 0 ? 'moved' : 'new');
  const shown = addedIn(all, tab);
  // The server's own word first: the page may have read the run before it was sent. A draft counts from its opening, also one whose skip was taken back (q1141-6).
  const status = (state.status === 'ready' ? state.data.run_status : undefined) ?? run.status;
  return (
    <RunDrawer
      title={t('addedPeople.title')}
      description={state.status === 'ready' ? t(status === 'DRAFT' ? 'addedPeople.sinceOpened' : status === 'REVIEWED' || status === 'APPROVED' ? 'addedPeople.sinceSent' : 'addedPeople.sinceCalculated', { at: dates.instant(state.data.since) }) : undefined}
      onClose={onClose}
    >
      {state.status === 'loading' ? (
        <LoadingState lines={4} />
      ) : state.status === 'failed' ? (
        <ApiFailureState failure={state.failure} onRetry={reload} headingLevel={3} />
      ) : all.length === 0 ? (
        <p className="text-sm text-muted-foreground">{t('addedPeople.none')}</p>
      ) : (
        <>
          <div className="self-start">
            <FormSwitch label={t('addedPeople.title')} value={tab} options={ADDED_TABS.map((value) => ({ value, label: t(`addedPeople.tab.${value}`, { n: addedIn(all, value).length }) }))} onChange={setChosen} />
          </div>
          {shown.length === 0 ? (
            <p role="status" className="text-sm text-muted-foreground">{t(`addedPeople.empty.${tab}`)}</p>
          ) : (
            <TableRegion label={t('addedPeople.title')}>
              <table className="w-full text-sm">
                <caption className="sr-only">{t('addedPeople.title')}</caption>
                <thead className="bg-muted">
                  <tr>
                    <th scope="col" className={headCell}>{t('landing.peopleList.name')}</th>
                    <th scope="col" className={headCell}>{t('addedPeople.hired')}</th>
                    {tab === 'moved' ? <th scope="col" className={headCell}>{t('addedPeople.from')}</th> : null}
                  </tr>
                </thead>
                <tbody>
                  {shown.map(({ employee, hire_date: hired, moved_from_group: from }) => {
                    const name = pick(employee.full_name_ar, employee.full_name_en || employee.full_name_ar);
                    return (
                      <tr key={employee.id} className="border-t border-border">
                        <th scope="row" className={`${bodyCell} font-medium wrap-anywhere`}>
                          {mayOpen ? (
                            <Link href={PEOPLE_PATHS.employee(employee.id)} className="underline-offset-4 hover:underline">
                              {name}
                            </Link>
                          ) : (
                            name
                          )}
                          <span className="block text-xs font-normal text-muted-foreground"><Ltr>{employee.employee_code}</Ltr></span>
                        </th>
                        <td className={bodyCell}>{dates.civil(hired)}</td>
                        {tab === 'moved' ? <td className={bodyCell}>{from?.name_ar ? pick(from.name_ar, from.name_en || from.name_ar) : t('addedPeople.otherGroup')}</td> : null}
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </TableRegion>
          )}
        </>
      )}
    </RunDrawer>
  );
}
