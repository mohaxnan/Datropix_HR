import { useLocationSearch, usePathname } from '@/app/router';
import { NotFoundPage } from '@/modules/home/NotFoundPage';
import { readCalculatorQuery, readExitPath } from '../paths';
import { ExitCasePage } from './ExitCasePage';
import { NewExitCasePage } from './NewExitCasePage';

/** `/eos/exits/new[?employee=<id>]` and `/eos/exits/<id>`. */
export function ExitRoutePage() {
  const path = usePathname();
  const { employee } = readCalculatorQuery(useLocationSearch());
  const id = readExitPath(path);
  if (/^\/eos\/exits\/new\/?$/.test(path)) return <NewExitCasePage key={employee} employeeId={employee} />;
  return id ? <ExitCasePage key={id} id={id} /> : <NotFoundPage />;
}
