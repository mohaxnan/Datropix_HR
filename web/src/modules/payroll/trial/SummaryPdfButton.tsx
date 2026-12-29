import { ChevronDownIcon, FileDownIcon } from 'lucide-react';
import { useState } from 'react';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { InlineMessage } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { saveBlob } from '@/modules/letters/lettersModel';
import { usePdfLanguage } from '@/modules/me/meUi';
import { payrollApi } from '../payrollApi';
import type { PayrollRun } from '../payrollTypes';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { isTrial } from './trialModel';

type Language = 'AR' | 'EN';

/** `payroll-summary-2026-05.pdf`, `payroll-summary-2026-05-trial-en.pdf`: the month, a trial said, the language when not Arabic. */
export function summaryFileName(run: Pick<PayrollRun, 'month' | 'is_trial'>, language: Language): string {
  return `payroll-summary-${run.month}${isTrial(run) ? '-trial' : ''}${language === 'EN' ? '-en' : ''}.pdf`;
}

/** Makes the summary and hands it to the browser; `languages`: the screen's language first. */
export function useSummaryPdf(run: PayrollRun) {
  const client = useApiClient();
  const first = usePdfLanguage();
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const languages: Language[] = first === 'EN' ? ['EN', 'AR'] : ['AR', 'EN'];

  async function download(language: Language) {
    if (busy) return;
    setBusy(true);
    setFailure(null);
    const outcome = await callApi(() => payrollApi.summaryPdf(client, run.id, language));
    setBusy(false);
    if (outcome.ok) saveBlob(summaryFileName(run, language), new Blob([outcome.data as BlobPart], { type: 'application/pdf' }));
    else setFailure(outcome.failure);
  }

  return { busy, failure, languages, download };
}

/** Why there is no summary. */
export function SummaryPdfFailure({ failure }: { failure: ApiFailure }) {
  const { t } = usePayrollTranslation();
  if (failure.details.some(({ field, code }) => field === 'status' && code === 'NOT_CALCULATED')) {
    return (
      <InlineMessage tone="danger" role="alert">
        {t('summaryPdf.notCalculated')}
      </InlineMessage>
    );
  }
  return <SaveFailureMessage failure={failure} denied={t('summaryPdf.denied')} />;
}

/**
 * The run summary as a PDF for approvers and files (T-0244 S9): totals and counts, no employee named; a run not locked
 * says DRAFT on every page, a trial run TRIAL. In Arabic or English, the screen's language first. Its own chunk: only
 * a calculated run and a holder of payroll.run.export load it. Every download is audited by the server.
 */
export function SummaryPdfButton({ run, label }: { run: PayrollRun; /** Its name where the summary is on screen already. */ label?: string }) {
  const { t } = usePayrollTranslation();
  const { busy, failure, languages, download } = useSummaryPdf(run);

  return (
    <>
      <DropdownMenu>
        <DropdownMenuTrigger asChild>
          {/* Not disabled while busy: the menu gives focus back to this button as it closes (WCAG 2.4.3). */}
          <Button type="button" variant="outline" className="max-md:h-11" aria-disabled={busy || undefined} aria-busy={busy || undefined}>
            <FileDownIcon aria-hidden="true" />
            {busy ? t('summaryPdf.busy') : (label ?? t('summaryPdf.button'))}
            <ChevronDownIcon aria-hidden="true" />
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent align="start">
          {languages.map((language) => (
            <DropdownMenuItem key={language} onSelect={() => void download(language)}>
              {t(`summaryPdf.in.${language}`)}
            </DropdownMenuItem>
          ))}
        </DropdownMenuContent>
      </DropdownMenu>
      {failure ? (
        <div className="basis-full">
          <SummaryPdfFailure failure={failure} />
        </div>
      ) : null}
    </>
  );
}
