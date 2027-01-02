import { useLocationSearch, usePathname } from '@/app/router';
import { NotFoundPage } from '@/modules/home/NotFoundPage';
import { readCalculatorQuery, readExitPath } from '../paths';
import { EditExitCasePage } from './EditExitCasePage';
import { ExitCasePage } from './ExitCasePage';
import { NewExitCasePage } from './NewExitCasePage';

/** `/eos/exits/new[?employee=<id>]`, `/eos/exits/<id>` and `/eos/exits/<id>/edit`. */
export function ExitRoutePage() {
  const path = usePathname();
  const { employee } = readCalculatorQuery(useLocationSearch());
  const found = readExitPath(path);
  if (/^\/eos\/exits\/new\/?$/.test(path)) return <NewExitCasePage key={employee} employeeId={employee} />;
  if (!found) return <NotFoundPage />;
  return found.edit ? <EditExitCasePage key={found.id} id={found.id} /> : <ExitCasePage key={found.id} id={found.id} />;
}
