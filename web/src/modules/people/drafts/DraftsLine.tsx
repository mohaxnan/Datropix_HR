import { Link } from '@/app/router';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useApiLoad } from '@/lib/apiResult';
import { PEOPLE_PATHS } from '../paths';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { draftsApi } from './draftsApi';

/** On the employee list, for whoever may enter people: how many are not finished yet. Nothing when there are none. */
export function DraftsLine() {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { state } = useApiLoad(() => draftsApi.list(client), [client]);
  if (state.status === 'loading' || (state.status === 'failed' && state.failure.kind === 'denied')) return null;
  const count = state.status === 'ready' ? state.data.items.length : null;
  if (count === 0) return null;
  return (
    <InlineMessage className="mb-6">
      <Link href={PEOPLE_PATHS.drafts} className="font-medium underline">
        {count === null ? t('draft.lineUnknown') : t('draft.line', { count })}
      </Link>
    </InlineMessage>
  );
}
