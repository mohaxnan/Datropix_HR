import { usePathname } from '@/app/router';
import { NotFoundPage } from '@/modules/home/NotFoundPage';
import { EosSettlementPage } from './EosSettlementPage';
import { readSettlementPath } from './paths';

/** `/eos/settlements/<id>`: the id comes from the path. */
export function EosRoutePage() {
  const id = readSettlementPath(usePathname());
  return id ? <EosSettlementPage id={id} /> : <NotFoundPage />;
}
