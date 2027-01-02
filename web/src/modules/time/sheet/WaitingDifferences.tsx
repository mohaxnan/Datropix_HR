import { Link } from '@/app/router';
import { useApiClient } from '@/lib/api';
import { callApi, useApiLoad } from '@/lib/apiResult';
import { TIME_PATHS } from '../paths';
import { sheetApi } from './sheetApi';
import type { SheetDifference } from './sheetTypes';
import { useSheetText } from './sheetUi';
import { useSheetTranslation } from './useSheetTranslation';

/** Read one by one: as many as a person looks at in a dialog. The rest is counted. */
const NAMED = 10;

/** The differences that stopped a confirmation, oldest first as the server names them, each a link to its line on the sheet that has it (T-0293). */
export function WaitingDifferences({ ids }: { ids: readonly string[] }) {
  const { t } = useSheetTranslation();
  const client = useApiClient();
  const text = useSheetText();
  const { state } = useApiLoad<SheetDifference[]>(async () => {
    const read = await Promise.all(ids.slice(0, NAMED).map((id) => callApi(() => sheetApi.difference(client, id))));
    // One that cannot be read, or was decided meanwhile, is not named; it does not take the others away.
    return { data: read.flatMap((one) => (one.ok && one.data.status === 'PENDING' ? [one.data] : [])), response: new Response() };
  }, [client, ids]);
  if (state.status === 'loading') return <p role="status">{t('confirm.block.readingDifferences')}</p>;
  if (state.status !== 'ready' || state.data.length === 0) return null;
  // Only how many the server named beyond those that were read: one of the ten that is missing here is not "another".
  const more = ids.length - NAMED;
  return (
    <ul aria-label={t('confirm.block.waiting')} className="flex max-h-48 w-full list-disc flex-col gap-1 overflow-y-auto ps-5">
      {state.data.map((item) => (
        <li key={item.id}>
          <Link href={TIME_PATHS.sheet(item.legal_entity_id, item.month, item.pay_group_id, item.id)} className="inline-flex items-center font-medium underline underline-offset-4 max-sm:min-h-11">
            {text.subject(item)}
          </Link>
        </li>
      ))}
      {more > 0 ? <li>{t('confirm.block.moreDifferences', { count: more })}</li> : null}
    </ul>
  );
}
