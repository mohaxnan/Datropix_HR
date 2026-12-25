import { EmployeeBalanceYearPanel } from './EmployeeBalanceYearPanel';
import { EmployeeEntitlementPanel, type EntitlementEmployee } from './EmployeeEntitlementPanel';

/**
 * The «الإجازات» tab of the employee file: his annual entitlement (T-0252 S1) and his leave year with its written year
 * ends (T-0252 S3). Each part reads, fails and is denied on its own.
 */
export function EmployeeLeaveTab({ employee }: { employee: EntitlementEmployee }) {
  return (
    <div className="flex flex-col gap-8">
      <EmployeeEntitlementPanel employee={employee} />
      <EmployeeBalanceYearPanel employee={employee} />
    </div>
  );
}
