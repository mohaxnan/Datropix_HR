import { usePathname } from '@/app/router';
import { NotFoundPage } from '@/modules/home/NotFoundPage';
import { RequestTypeDesigner } from './designer/RequestTypeDesigner';
import { NewRequestPage } from './NewRequestPage';
import { parseRequestRoute, parseRequestTypeRoute } from './paths';
import { RequestDetailPage } from './RequestDetailPage';
import { RequestFormPage } from './RequestFormPage';
import '@/modules/payroll/words/run';
import '@/modules/payroll/words/work';

/** `/requests/<id>`, `/requests/new` (picker), `/requests/new/<code>` (the generated form). */
export function RequestRoutePage() {
  const route = parseRequestRoute(usePathname());
  if (!route) return <NotFoundPage />;
  if (route.kind === 'picker') return <NewRequestPage />;
  if (route.kind === 'form') return <RequestFormPage key={route.code} code={route.code} />;
  return <RequestDetailPage key={route.id} id={route.id} />;
}

/** `/admin/request-types/<id>[?tab=]` — the designer (the old "approval paths of a type" link lands here too). */
export function RequestTypeRoutePage() {
  const id = parseRequestTypeRoute(usePathname());
  return id ? <RequestTypeDesigner key={id} id={id} /> : <NotFoundPage />;
}
