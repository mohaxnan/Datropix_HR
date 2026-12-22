import { DownloadIcon } from 'lucide-react';
import { useState } from 'react';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { useTodayCivilDate } from '@/lib/date';
import { saveBlob } from '@/modules/letters/lettersModel';
import { type EmployeeFilters, type ListOrder, type ShownColumn, activeFilters, fileColumns, orderQuery } from '../listModel';
import { peopleApi } from '../peopleApi';
import { usePeopleTranslation } from '../usePeopleTranslation';

/** W2: the current view as a file — everybody the filters find, in the order shown, with the shown columns in their order. */
export function ListDownload({
  filters,
  order,
  columns,
  customColumns,
}: {
  filters: EmployeeFilters;
  order: ListOrder;
  columns: readonly ShownColumn[];
  customColumns: string;
}) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const today = useTodayCivilDate();
  const [busy, setBusy] = useState(false);
  const query = { ...activeFilters(filters), ...orderQuery(order), custom_columns: customColumns || undefined };
  const asked = JSON.stringify([query, fileColumns(columns)]);
  const [result, setResult] = useState<{ asked: string; failure: ApiFailure | null } | null>(null);
  // A message about another list would be wrong now.
  const shown = result?.asked === asked ? result : null;
  const tooMany = shown?.failure?.details.some((detail) => detail.code === 'TOO_MANY_ROWS');

  async function download() {
    if (busy) return;
    setBusy(true);
    setResult(null);
    const outcome = await callApi<unknown>(() => peopleApi.downloadEmployees(client, query, fileColumns(columns)));
    setBusy(false);
    if (outcome.ok) saveBlob(`employees-${today}.xlsx`, outcome.data as Blob);
    setResult({ asked, failure: outcome.ok ? null : outcome.failure });
  }
  return (
    <>
      <Button type="button" variant="outline" size="sm" className="max-sm:h-11" aria-disabled={busy} aria-describedby="list-download-hint" onClick={() => void download()}>
        <DownloadIcon aria-hidden="true" />
        {t('list.downloadView')}
      </Button>
      <p id="list-download-hint" className="min-w-0 flex-1 basis-60 self-center text-xs text-muted-foreground">
        {t('list.downloadHint')}
        {customColumns ? ` ${t('fields.list.fileAtEnd')}` : null}
      </p>
      <div role="status" className="basis-full text-sm empty:hidden">
        {busy ? t('list.downloading') : shown && !shown.failure ? t('list.downloaded') : null}
      </div>
      {shown?.failure ? (
        <div className="basis-full">
          {tooMany ? (
            <InlineMessage tone="warning" role="alert">
              {t('list.tooMany')}
            </InlineMessage>
          ) : (
            <SaveFailureMessage failure={shown.failure} />
          )}
        </div>
      ) : null}
    </>
  );
}
