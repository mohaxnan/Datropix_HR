import { usePathname } from '@/app/router';
import { NotFoundPage } from '@/modules/home/NotFoundPage';
import { parseRequestRoute, parseRequestTypeRoute } from './paths';
import { RequestDetailPage } from './RequestDetailPage';
import { RequestTypeChainsPage } from './RequestTypeChainsPage';

/** `/requests/<id>`. */
export function RequestRoutePage() {
  const id = parseRequestRoute(usePathname());
  return id ? <RequestDetailPage key={id} id={id} /> : <NotFoundPage />;
}

/** `/admin/request-types/<id>`. */
export function RequestTypeRoutePage() {
  const id = parseRequestTypeRoute(usePathname());
  return id ? <RequestTypeChainsPage key={id} id={id} /> : <NotFoundPage />;
}
