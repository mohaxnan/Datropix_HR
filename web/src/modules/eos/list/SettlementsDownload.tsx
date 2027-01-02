import { DownloadIcon } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useTodayCivilDate } from '@/lib/date';
import { saveBlob } from '@/modules/letters/lettersModel';
import { eosApi } from '../eosApi';
import { useEosTranslation } from '../useEosTranslation';
import type { ListQuery } from './settlementFilters';

/** The settlements the filters find, in the order shown, as an Excel file. */
export function useSettlementsDownload(query: ListQuery) {
  const { t } = useEosTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const [busy, setBusy] = useState(false);
  const asked = JSON.stringify(query);
  const now = useRef(asked);
  useEffect(() => {
    now.current = asked;
  }, [asked]);
  /** `earlier`: the filters changed while the file was prepared, so it holds what was asked before. */
  const [result, setResult] = useState<{ asked: string; failure: ApiFailure | null; earlier?: boolean } | null>(null);
  // A message about another list would be wrong now.
  const shown = result?.asked === asked ? result : null;
  const tooMany = shown?.failure?.details.some((detail) => detail.code === 'TOO_MANY_ROWS');

  async function download() {
    if (busy) return;
    setBusy(true);
    setResult(null);
    const outcome = await callApi<unknown>(() => eosApi.download(client, query));
    setBusy(false);
    if (outcome.ok) saveBlob(`settlements-${today}.xlsx`, outcome.data as Blob);
    // A failure for the earlier filters says nothing about the list of now.
    setResult(outcome.ok ? { asked: now.current, failure: null, earlier: now.current !== asked } : { asked, failure: outcome.failure });
  }
  return {
    button: (
      <Button type="button" variant="outline" className="max-md:h-11" aria-disabled={busy} onClick={() => void download()}>
        <DownloadIcon aria-hidden="true" />
        {t('list.download')}
      </Button>
    ),
    message: (
      <div className="mb-2 flex flex-col gap-2 text-sm empty:hidden">
        <p role="status" className="empty:hidden">
          {busy ? t('list.downloading') : shown && !shown.failure ? t(shown.earlier ? 'list.earlier' : 'list.downloaded') : null}
        </p>
        {shown?.failure ? (
          tooMany ? (
            <InlineMessage tone="warning" role="alert">
              {t('list.tooMany')}
            </InlineMessage>
          ) : (
            <SaveFailureMessage failure={shown.failure} />
          )
        ) : null}
      </div>
    ),
  };
}
