import { Link } from '@/app/router';
import { APPROVALS_PATHS } from '@/modules/approvals/paths';
import { useCompanyTasksTranslation } from './useCompanyTasksWords';

/** Beside the tasks of the whole type: each approval path has tasks of its own. */
export function PathTasksNote({ typeId }: { typeId: string }) {
  const { t } = useCompanyTasksTranslation();
  return (
    <p className="text-sm text-muted-foreground">
      {t('path.from_after')}{' '}
      <Link href={APPROVALS_PATHS.type(typeId, 'paths')} className="text-primary underline-offset-4 hover:underline">
        {t('path.from_after_link')}
      </Link>
    </p>
  );
}
