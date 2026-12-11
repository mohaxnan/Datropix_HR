import { usePathname } from '@/app/router';
import { NotFoundPage } from '@/modules/home/NotFoundPage';
import { EmployeeFormPage } from './EmployeeFormPage';
import { EmployeeProfilePage } from './EmployeeProfilePage';
import { parseEmployeeRoute } from './paths';

/** `/people/employees/new`, `/people/employees/<id>` and `/people/employees/<id>/edit` (one lazy chunk). */
export function EmployeeRoutePage() {
  const route = parseEmployeeRoute(usePathname());
  if (!route) return <NotFoundPage />;
  if (route.kind === 'new') return <EmployeeFormPage />;
  if (route.kind === 'edit') return <EmployeeFormPage key={route.id} id={route.id} />;
  return <EmployeeProfilePage key={route.id} id={route.id} />;
}
