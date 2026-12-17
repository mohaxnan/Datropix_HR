import type { Schemas } from '@datropix/api-client';
import { LockIcon, PrinterIcon } from 'lucide-react';
import { useState } from 'react';
import { SaveFailureMessage } from '@/components/states';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from '@/components/ui/dialog';
import { Field, InlineMessage, Select } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { type ApiFailure, callApi } from '@/lib/apiResult';
import { PERMISSION, usePermissions } from '@/lib/permissions';
import { saveBlob } from '@/modules/letters/lettersModel';
import { useBilingual } from '../peopleUi';
import { usePeopleTranslation } from '../usePeopleTranslation';
import { fileApi } from './fileApi';

export type SummaryPart = Schemas['SummaryPart'];
type Language = Schemas['PayslipLanguage'];

/** In the order of the paper. */
export const SUMMARY_PARTS: readonly SummaryPart[] = [
  'PERSONAL',
  'IDENTITY_NUMBERS',
  'JOB',
  'CONTACT',
  'CONTRACT',
  'PAY',
  'DOCUMENTS',
  'QUALIFICATIONS',
  'HOME',
  'EMERGENCY',
  'DEPENDANTS',
];
/** These need `people.personal.read` as well. */
const PRIVATE: ReadonlySet<SummaryPart> = new Set<SummaryPart>(['HOME', 'EMERGENCY', 'DEPENDANTS']);
/** Pay, identity numbers and private parts stand on the paper only when somebody asks for them. */
const FIRST_CHOICE: ReadonlySet<SummaryPart> = new Set<SummaryPart>(['PERSONAL', 'JOB', 'CONTACT', 'CONTRACT', 'DOCUMENTS', 'QUALIFICATIONS']);

/** Chooses the parts and the language of the printed summary of one file and downloads it (T-0210). */
export function SummaryDialog({
  employee,
  onClose,
  onDone,
}: {
  employee: { id: string; code: string; name: string };
  onClose: () => void;
  onDone: () => void;
}) {
  const { t } = usePeopleTranslation();
  const client = useApiClient();
  const { can } = usePermissions();
  const { locale } = useBilingual();
  const [chosen, setChosen] = useState(FIRST_CHOICE);
  const [language, setLanguage] = useState<Language>(locale === 'ar' ? 'AR' : 'EN');
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<ApiFailure | null>(null);
  const closed = (part: SummaryPart) => PRIVATE.has(part) && !can(PERMISSION.personalRead);

  function toggle(part: SummaryPart, on: boolean) {
    const next = new Set(chosen);
    if (on) next.add(part);
    else next.delete(part);
    setChosen(next);
    setFailure(null);
  }

  async function download() {
    setBusy(true);
    setFailure(null);
    const parts = SUMMARY_PARTS.filter((part) => chosen.has(part));
    const outcome = await callApi<unknown>(() => fileApi.summaryPdf(client, employee.id, { parts, language }));
    setBusy(false);
    if (!outcome.ok) return setFailure(outcome.failure);
    // The number, not the name: a file name travels further than the paper.
    const code = employee.code.replace(/[^\w-]+/g, '_');
    saveBlob(`employee-summary-${code}.pdf`, new Blob([outcome.data as BlobPart], { type: 'application/pdf' }));
    onDone();
  }

  return (
    <Dialog open onOpenChange={(open) => (!open && !busy ? onClose() : undefined)}>
      <DialogContent closeLabel={t('common.cancel')}>
        <DialogTitle>{t('summary.title', { name: employee.name })}</DialogTitle>
        <DialogDescription>{t('summary.text')}</DialogDescription>
        {failure?.kind === 'denied' ? (
          <InlineMessage tone="danger" role="alert">
            {t('summary.refused')}
          </InlineMessage>
        ) : failure ? (
          <SaveFailureMessage failure={failure} />
        ) : null}
        <fieldset className="flex flex-col">
          <legend className="mb-1 text-sm font-medium">{t('summary.parts')}</legend>
          {SUMMARY_PARTS.map((part) => (
            <label key={part} className="inline-flex min-h-8 items-center gap-2 text-sm pointer-coarse:min-h-11">
              <input
                type="checkbox"
                className="size-4 accent-primary"
                disabled={closed(part)}
                checked={chosen.has(part) && !closed(part)}
                onChange={(event) => toggle(part, event.target.checked)}
              />
              <span className={closed(part) ? 'text-muted-foreground' : undefined}>{t(`summary.part.${part}`)}</span>
              {closed(part) ? (
                <span className="inline-flex items-center gap-1 text-xs text-muted-foreground">
                  <LockIcon className="size-3.5" aria-hidden="true" />
                  {t('summary.closed')}
                </span>
              ) : null}
            </label>
          ))}
        </fieldset>
        {chosen.size === 0 ? <p className="text-sm text-muted-foreground">{t('summary.none')}</p> : null}
        <Field label={t('summary.language')}>
          {(control) => (
            <Select {...control} value={language} onChange={(event) => setLanguage(event.target.value as Language)}>
              <option value="AR">{t('summary.AR')}</option>
              <option value="EN">{t('summary.EN')}</option>
            </Select>
          )}
        </Field>
        <InlineMessage>{t('summary.recorded')}</InlineMessage>
        <DialogFooter>
          <Button type="button" variant="outline" disabled={busy} onClick={onClose}>
            {t('common.cancel')}
          </Button>
          <Button type="button" disabled={busy || chosen.size === 0} onClick={() => void download()}>
            <PrinterIcon aria-hidden="true" />
            {busy ? t('summary.busy') : t('summary.download')}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
