import { DoorOpenIcon } from 'lucide-react';
import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import { useApiClient } from '@/lib/api';
import { type ClientResult, useApiLoad } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { usePeopleTranslation } from '@/modules/people/usePeopleTranslation';
import { EOS_PATHS } from '../paths';
import { exitApi } from './exitApi';

const NONE: ClientResult<null> = { data: null, response: new Response() };

/**
 * In the head of an employee's file: his open exit case for who may read it, or the way to open one for who may. `self`: the
 * reader's own file, or not known yet: nobody opens his own case.
 */
export function ExitFileAction({ employeeId, active, self }: { employeeId: string; active: boolean; self: boolean }) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const mayRead = can(PERMISSION.eosExitRead);
  const { state } = useApiLoad(() => (mayRead ? exitApi.openOf(client, employeeId) : Promise.resolve(NONE)), [client, employeeId, mayRead]);
  if (state.status === 'loading') return null;
  const found = state.status === 'ready' ? state.data : null;
  if (!found && (self || !active || !can(PERMISSION.eosExitManage))) return null;
  return (
    <Button asChild variant="outline">
      <Link href={found ? EOS_PATHS.exitCase(found.id) : EOS_PATHS.newExitCase(employeeId)}>
        <DoorOpenIcon aria-hidden="true" />
        {t(found ? 'profile.exitCase.show' : 'profile.exitCase.open')}
      </Link>
    </Button>
  );
}
