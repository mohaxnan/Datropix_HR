import { usePathname } from '@/app/router';
import { NotFoundPage } from '@/modules/home/NotFoundPage';
import { readPayrollPath } from './paths';
import { PayrollRunPage } from './PayrollRunPage';
import { PayslipPage } from './PayslipPage';

/** `/payroll/runs/<run>` and `/payroll/runs/<run>/payslips/<employee>`: the ids come from the path. */
export function PayrollRoutePage() {
  const ids = readPayrollPath(usePathname());
  if (!ids) return <NotFoundPage />;
  return ids.employeeId ? (
    <PayslipPage runId={ids.runId} employeeId={ids.employeeId} />
  ) : (
    <PayrollRunPage runId={ids.runId} />
  );
}
