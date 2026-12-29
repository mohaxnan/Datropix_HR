import { DownloadIcon } from 'lucide-react';
import { useRef } from 'react';
import { navigate } from '@/app/router';
import { Button } from '@/components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '@/components/ui/dropdown-menu';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { isNobodyToPay } from '../payGroups/PayGroupUi';
import { PAYROLL_PATHS } from '../paths';
import { actionsFor } from '../payrollModel';
import type { PayrollRun } from '../payrollTypes';
import { SummaryPdfFailure, useSummaryPdf } from '../trial/SummaryPdfButton';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { IconHint } from './parts';

/** The files of one run, each under the rule of the run page; nothing at all where the run has none for this reader. */
export function ExportMenu({ run, monthId, onBankFile }: { run: PayrollRun; /** The id of the month beside it, which tells the buttons of two rows apart. */ monthId: string; onBankFile: () => void }) {
  const { t } = usePayrollTranslation();
  const { can } = usePermissions();
  const { busy, failure, languages, download } = useSummaryPdf(run);
  const next = useRef<(() => void) | null>(null);
  const actions = isNobodyToPay(run) ? [] : actionsFor(run.status);
  const summary = run.calculated_at !== null && run.status !== 'SKIPPED' && can(PERMISSION.payrollRunExport);
  const handover = actions.includes('handover') && can(PERMISSION.payrollRunRead) && can(PERMISSION.payrollReportRead);
  const bankFile = actions.includes('wps') && can(PERMISSION.payrollRunExport);
  if (!summary && !handover && !bankFile) return null;
  return (
    <>
      <DropdownMenu>
        <IconHint text={t('landing.group.export')}>
          <DropdownMenuTrigger asChild>
            <Button type="button" variant="ghost" size="icon" className="max-md:size-11" aria-label={t('landing.group.export')} aria-describedby={monthId} aria-busy={busy || undefined}>
              <DownloadIcon aria-hidden="true" />
            </Button>
          </DropdownMenuTrigger>
        </IconHint>
        <DropdownMenuContent
          align="end"
          className="p-1.5"
          onCloseAutoFocus={() => {
            next.current?.();
            next.current = null;
          }}
        >
          {summary
            ? languages.map((language) => (
                <DropdownMenuItem key={language} className="min-h-9 max-md:min-h-11" onSelect={() => void download(language)}>
                  {t('summaryPdf.button')} · {t(`summaryPdf.in.${language}`)}
                </DropdownMenuItem>
              ))
            : null}
          {handover ? (
            <DropdownMenuItem className="min-h-9 max-md:min-h-11" onSelect={() => navigate(PAYROLL_PATHS.handover(run.id))}>
              {t('hs.title')}
            </DropdownMenuItem>
          ) : null}
          {bankFile ? (
            <DropdownMenuItem className="min-h-9 max-md:min-h-11" onSelect={() => { next.current = onBankFile; }}>
              {t('run.wps')}
            </DropdownMenuItem>
          ) : null}
        </DropdownMenuContent>
      </DropdownMenu>
      {failure ? (
        <div className="basis-full whitespace-normal">
          <SummaryPdfFailure failure={failure} />
        </div>
      ) : null}
    </>
  );
}
