import { createContext, useContext, useMemo } from 'react';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import type { DirectoryEmployee } from '@/modules/people/employeeDirectory';
import { usePick } from '@/modules/approvals/approvalsUi';
import { useEmployeeDirectory } from '@/modules/time/timeUi';
import type { PayslipEmployee } from '../payrollTypes';

const NOBODY: ReadonlyMap<string, PayslipEmployee> = new Map();

/** The people of the run on this page, as its payslips name them. */
export const RunPeopleContext = createContext<ReadonlyMap<string, PayslipEmployee> | undefined>(undefined);

/** An older server leaves the names out. */
const fromRun = ({ employee_id: id, employee_code, full_name_ar, full_name_en, hire_date }: PayslipEmployee): DirectoryEmployee[] =>
  full_name_ar ? [{ id, employee_code, full_name_ar, full_name_en: full_name_en ?? '', ...(hire_date ? { hire_date } : {}) }] : [];

/**
 * The employee list, and everybody of this run whom it does not hold: a payroll manager of a pay group may read the run
 * and not the employee files (T-0280 S1c), and the list stops at 200 people.
 */
export function useRunDirectory(options: Parameters<typeof useEmployeeDirectory>[0] = {}) {
  const pick = usePick();
  const directory = useEmployeeDirectory(options);
  const people = useContext(RunPeopleContext) ?? NOBODY;
  const { list: known } = directory;
  const list = useMemo(() => {
    const ids = new Set(known.map(({ id }) => id));
    return [...known, ...[...people.values()].filter((person) => !ids.has(person.employee_id)).flatMap(fromRun)];
  }, [known, people]);
  const byId = useMemo(() => new Map(list.map((one) => [one.id, one])), [list]);
  const name = (id: string): string => {
    const one = byId.get(id);
    return one ? pick(one.full_name_ar, one.full_name_en) : '';
  };
  // Without the employee list the directory holds his own team, who need not be in the group: he chooses from the run.
  const company = usePermissions().can(PERMISSION.employeeRead);
  const pickable = useMemo(() => (company ? list : [...people.values()].flatMap(fromRun)), [company, list, people]);
  return { ...directory, list, pickable, byId, name };
}
