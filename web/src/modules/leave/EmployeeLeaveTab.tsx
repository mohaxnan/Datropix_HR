import { EmployeeBalanceYearPanel } from './EmployeeBalanceYearPanel';
import { EmployeeEntitlementPanel, type EntitlementEmployee } from './EmployeeEntitlementPanel';
import { EmployeeLeaveBalances } from './EmployeeLeaveBalances';

/**
 * The «الإجازات» tab of the employee file: the annual and sick balance cards with their breakdown (T-0252 S4), the
 * employee's annual entitlement (T-0252 S1) and leave year with its written year ends (T-0252 S3). Each part reads,
 * fails and is denied on its own.
 */
export function EmployeeLeaveTab({ employee }: { employee: EntitlementEmployee }) {
  return (
    <div className="flex flex-col gap-8">
      <EmployeeLeaveBalances employee={employee} />
      <EmployeeEntitlementPanel employee={employee} />
      <EmployeeBalanceYearPanel employee={employee} />
    </div>
  );
}
