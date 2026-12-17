import { PrinterIcon } from 'lucide-react';
import { useState } from 'react';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { saveBlob } from '@/modules/letters/lettersModel';
import { approvalsApi } from './approvalsApi';
import { shortRef } from './approvalsForms';
import { useApprovalsTranslation } from './useApprovalsTranslation';

const LANGUAGES = ['AR', 'EN'] as const;

/** One request with its decisions as a PDF (T-0206): what its reader sees on the page, in either language. */
export function PrintRequest({ id }: { id: string }) {
  const { t } = useApprovalsTranslation();
  const client = useApiClient();
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);

  async function download(language: (typeof LANGUAGES)[number]) {
    setBusy(true);
    setFailure(null);
    const outcome = await callApi(() => approvalsApi.requestPdf(client, id, language));
    setBusy(false);
    if (outcome.ok) saveBlob(`request-${shortRef(id).replace('#', '')}-${language.toLowerCase()}.pdf`, outcome.data as Blob);
    else setFailure(outcome.failure);
  }

  return (
    <div className="flex flex-col items-end gap-2">
      <DropdownMenu>
        {/* Not `disabled` while busy: the menu gives the focus back to this button. */}
        <DropdownMenuTrigger asChild>
          <Button type="button" variant="outline" aria-busy={busy || undefined}>
            <PrinterIcon aria-hidden="true" />
            {busy ? t('print.busy') : t('print.action')}
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end">
          {LANGUAGES.map((language) => (
            <DropdownMenuItem key={language} disabled={busy} onSelect={() => void download(language)}>
              {t(`print.${language}`)}
            </DropdownMenuItem>
          ))}
        </DropdownMenuContent>
      </DropdownMenu>
      {failure?.details.some((detail) => detail.code === 'TOO_LONG') ? (
        <InlineMessage tone="danger" role="alert">
          {t('print.tooLong')}
        </InlineMessage>
      ) : failure ? (
        <SaveFailureMessage failure={failure} />
      ) : null}
    </div>
  );
}
