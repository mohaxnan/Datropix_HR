import { usePathname } from '@/app/router';
import { NotFoundPage } from '@/modules/home/NotFoundPage';
import { AttendancePage } from './attendance/AttendancePage';
import { EosSettlementPage } from './EosSettlementPage';
import { readSettlementPath } from './paths';

/** `/eos/settlements/<id>` and its attendance review: the id comes from the path. */
export function EosRoutePage() {
  const path = readSettlementPath(usePathname());
  if (!path) return <NotFoundPage />;
  return path.attendance ? <AttendancePage key={path.id} id={path.id} /> : <EosSettlementPage id={path.id} />;
}
