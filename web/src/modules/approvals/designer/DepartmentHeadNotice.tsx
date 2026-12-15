import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { PEOPLE_PATHS } from '@/modules/people/paths';
import { peopleApi } from '@/modules/people/peopleApi';
import { useApprovalsTranslation } from '../useApprovalsTranslation';

/**
 * Shown wherever a path uses the «department head» step (T-0171): how many units have no head who can
 * approve, and how many of them nobody above covers. Nothing when every unit has one.
 */
export function DepartmentHeadNotice({
  paths = [],
  newTab = false,
}: {
  /** Names of the paths that use the step. */
  paths?: readonly string[];
  /** Inside a form: the link must not throw away what was typed. */
  newTab?: boolean;
}) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const { state, reload } = useApiLoad(() => peopleApi.listOrgUnitsWithoutHead(client), [client]);
  if (state.status === 'loading') {
    return (
      <p role="status" className="text-xs text-muted-foreground">
        {t('chains.heads.checking')}
      </p>
    );
  }
  if (state.status === 'failed') {
    return (
      <InlineMessage tone="info" role="status">
        {state.failure.kind === 'denied' ? t('chains.heads.denied') : t('chains.heads.failed')}{' '}
        {state.failure.kind === 'denied' ? null : (
          <Button type="button" size="sm" variant="outline" onClick={reload}>
            {t('chains.heads.retry')}
          </Button>
        )}
      </InlineMessage>
    );
  }
  const { items } = state.data;
  if (items.length === 0) return null;
  const uncovered = items.filter((unit) => !unit.covered_by_org_unit_id).length;
  const covered = items.length - uncovered;
  const linkClasses = 'font-medium underline underline-offset-4';
  return (
    <InlineMessage tone="warning" role="status">
      <span className="flex flex-col gap-1">
        {paths.length > 0 ? <span>{t('chains.heads.usedIn', { names: paths.join('، ') })}</span> : null}
        <span className="font-medium">{t('chains.heads.without', { n: items.length })}</span>
        {covered > 0 ? <span>{t('chains.heads.covered', { n: covered })}</span> : null}
        {uncovered > 0 ? <span>{t('chains.heads.uncovered', { n: uncovered })}</span> : null}
        {newTab ? (
          <a href={PEOPLE_PATHS.org} target="_blank" rel="noreferrer" className={linkClasses}>
            {t('chains.heads.openNewTab')}
          </a>
        ) : (
          <Link href={PEOPLE_PATHS.org} className={linkClasses}>
            {t('chains.heads.open')}
          </Link>
        )}
      </span>
    </InlineMessage>
  );
}
