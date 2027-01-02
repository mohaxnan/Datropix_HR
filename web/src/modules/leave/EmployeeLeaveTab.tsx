import { useState } from 'react';
import { EmployeeBalanceYearPanel } from './EmployeeBalanceYearPanel';
import { EmployeeEntitlementPanel, type EntitlementEmployee } from './EmployeeEntitlementPanel';
import { EmployeeLeaveBalances } from './EmployeeLeaveBalances';
import { EmployeeLeaveHistory } from './EmployeeLeaveHistory';

/**
 * The «الإجازات» tab of the employee file: the annual and sick balance cards with their breakdown (T-0252 S4), his
 * leave history (T-0200), his annual entitlement (T-0252 S1) and leave year with its written year ends (T-0252 S3).
 * Each part reads, fails and is denied on its own; the cards are read again when the balance changes further down.
 */
export function EmployeeLeaveTab({ employee }: { employee: EntitlementEmployee }) {
  const [balanceRead, setBalanceRead] = useState(0);
  return (
    <div className="flex flex-col gap-8">
      <EmployeeLeaveBalances key={balanceRead} employee={employee} />
      <EmployeeLeaveHistory employee={employee} />
      <EmployeeEntitlementPanel employee={employee} />
      <EmployeeBalanceYearPanel employee={employee} onBalanceChanged={() => setBalanceRead((n) => n + 1)} />
    </div>
  );
}
