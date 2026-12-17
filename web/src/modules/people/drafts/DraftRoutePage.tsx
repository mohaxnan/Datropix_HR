import { useState } from 'react';
import { usePathname } from '@/app/router';
import { NotFoundPage } from '@/modules/home/NotFoundPage';
import { PEOPLE_PATHS, parseDraftRoute } from '../paths';
import { DraftForm, DraftFormPage } from './DraftFormPage';

/**
 * `/people/employee-drafts/new` and `/people/employee-drafts/<id>`. The first save of a new one gives it an
 * address; the open form stays as it is and is not read again.
 */
export function DraftRoutePage() {
  const id = parseDraftRoute(usePathname());
  const [own, setOwn] = useState<{ id: string | null; n: number }>({ id: null, n: 0 });
  if (!id) return <NotFoundPage />;
  if (id !== 'new' && id !== own.id) return <DraftFormPage key={id} id={id} />;
  const n = id === 'new' && own.id !== null ? own.n + 1 : own.n;
  return (
    <DraftForm
      key={n}
      onCreated={(created) => {
        // Only the address: announcing it to the router would render before `own` is known and start the form anew.
        window.history.replaceState(null, '', PEOPLE_PATHS.draft(created));
        setOwn({ id: created, n });
      }}
    />
  );
}
