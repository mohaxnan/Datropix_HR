import { UserRoundMinusIcon } from 'lucide-react';
import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { EOS_PATHS } from '../paths';
import { useEosTranslation } from '../useEosTranslation';

/**
 * The way to the list of exit cases for who may read it; nothing for the rest. The menu has no entry of its own. `missing`:
 * only for who has no other way, because the settlements page, where the button always stands, is closed to him.
 */
export function ExitCasesLink({ missing = false }: { missing?: boolean }) {
  const { t } = useEosTranslation();
  const { can } = usePermissions();
  if (!can(PERMISSION.eosExitRead) || (missing && can(PERMISSION.eosRead))) return null;
  return (
    <Button asChild variant="outline">
      <Link href={EOS_PATHS.exits}>
        <UserRoundMinusIcon aria-hidden="true" />
        {t('exit.list.wayIn')}
      </Link>
    </Button>
  );
}
