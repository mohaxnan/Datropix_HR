import { useEffect, useRef, useState } from 'react';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useTodayCivilDate } from '@/lib/date';
import { CheckboxField, FormDialog } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { BankFileResult, useBankFile } from '../payments/paymentsUi';
import type { Transfer } from '../payments/transfers/transfersModel';
import type { PayrollRun } from '../payrollTypes';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { FILE_LANGUAGES, type FileLanguage, WAGE_TYPES, type WageType, bankFileServerErrors, valueDateProblem } from './bankFileModel';
import { useRunDirectory } from '../run/runDirectory';
import '@/modules/payroll/words/work';

export interface TransferFileWords {
  /** The file left people out, or nobody could be in it, or it was made before with somebody who cannot be in it now. */
  leftOut: string;
  nobody: string;
  repeated: string;
  /** When the file was made before and for which day; null when it was not, or its day is not known. */
  same: string | null;
  sameKind: string;
  /** Another file while the bank may have the one before, its box, and what is said when the box is empty. */
  ask: string;
  acknowledge: string;
  tick: string;
}

/**
 * The bank file (WPS) of a locked run, with its choices (T-0244 S9a, knowledge §8.1 and §12.2): the day the bank pays,
 * wages or other money, and the one language of the names in it. The file goes to the bank; the bank pays and gives back a
 * stamped file, and only that one is uploaded to Mudad. After it is made the dialog says what is in it, what its header
 * lacks and who was left out. The file text is handed to the browser at once and kept nowhere.
 *
 * `transfer`: only the people of this prepared transfer (T-0261); its planned day is the day of the bank. A file of it that was made
 * before is made again as it was, unless another day or kind is chosen: that is a second file for the bank, and is confirmed first.
 * `words`: what is said of that transfer. `onMade`: a file was made. `onAsked`: the server asked about a file made before.
 */
export function BankFileDialog({ run, transfer, title, words, onClose, onMade, onAsked }: { run: PayrollRun; transfer?: Transfer; title?: string; words?: TransferFileWords; onClose: () => void; onMade?: () => void; onAsked?: () => void }) {
  const { t } = usePayrollTranslation();
  // People left out are named when the reader may see the list of employees, else shown by their number.
  const directory = useRunDirectory();
  const monthLabel = useMonthLabel();
  const today = useTodayCivilDate();
  const bank = useBankFile(run);
  // The pay day of the group while it is not over: the bank takes no earlier day than today.
  const [valueDate, setValueDate] = useState(() => transfer?.file_value_date ?? [transfer?.planned_on, run.pay_date].find((day) => day && day >= today) ?? today);
  /** The day of the file made before: while it stands, the server makes that file again, also when the day is over. */
  const sameDay = !!transfer?.file_value_date && valueDate === transfer.file_value_date;
  // Empty: the kind of the file made before, which only the server knows.
  const [wageType, setWageType] = useState<WageType | ''>(words?.same ? '' : 'WAGES');
  const [knowsFile, setKnowsFile] = useState(false);
  const [asked, setAsked] = useState(false);
  const [language, setLanguage] = useState<FileLanguage>('AR');
  const [dateError, setDateError] = useState<string | null>(null);

  /** The server asks: this is another file, and the bank may have the one before. */
  const asks = bank.failure?.details.some(({ field }) => field === 'acknowledge_bank_file') ?? false;
  const told = useRef(onAsked);
  useEffect(() => {
    if (asks) told.current?.();
  }, [asks]);
  /** Another day or kind is another question. */
  function changed() {
    setDateError(null);
    setKnowsFile(false);
    setAsked(false);
    if (bank.failure) bank.reset();
  }

  async function submit(): Promise<boolean> {
    const problem = sameDay ? null : valueDateProblem(valueDate, today);
    setDateError(problem);
    if (problem) return true;
    if (asks) {
      setAsked(true);
      if (!knowsFile) return true;
    }
    const made = await bank.download(undefined, {
      // The day that is shown is sent, so that the server asks when somebody made a file for another one meanwhile. A day that is
      // over is refused when it is sent: then the last file is made again, whichever it is.
      ...(sameDay && valueDate < today ? {} : { value_date: valueDate.trim() }),
      ...(wageType ? { wage_type: wageType } : {}),
      language,
      ...(transfer ? { transfer_id: transfer.id } : {}),
      ...(asks ? { acknowledge_bank_file: true } : {}),
    });
    if (made) onMade?.();
    // Refused: a value date the server would not take gets the focus (nothing else in the form can be wrong).
    return made === null;
  }

  // A refusal on the value date belongs under the field, not only in the summary.
  const serverDate = bank.failure ? bankFileServerErrors(bank.failure.details).value_date : undefined;
  const shownDateError = dateError ?? serverDate ?? null;
  const done = bank.file !== null;
  const names = new Map(directory.list.map((one) => [one.id, directory.name(one.id)]));
  /** Who cannot be in the file (409 `people[<employee>]`, each with his reason): nobody can, or it was made before with them. */
  const refused = transfer ? (bank.failure?.details ?? []).flatMap(({ field, code }) => {
    const id = /^people\[([^\]]+)\]$/.exec(field)?.[1];
    return id ? [{ id, code }] : [];
  }) : [];
  const madeBefore = bank.failure?.details.some(({ field, code }) => field === 'transfer_id' && code === 'BANK_FILE_EXPORTED');

  return (
    <FormDialog
      title={title ?? t('bankFile.title', { month: monthLabel(run.month) })}
      description={t('bankFile.about')}
      saving={bank.busy}
      savingLabel={t('run.preparing')}
      failure={serverDate || asks || refused.length > 0 ? null : bank.failure}
      hasErrors={shownDateError !== null || (asks && asked && !knowsFile)}
      onClose={onClose}
      onSubmit={submit}
      submitLabel={t('bankFile.make')}
      hideSubmit={done}
      dismissLabel={done ? t('bankFile.close') : undefined}
      wide
    >
      {done ? (
        <>
          <BankFileResult file={bank.file!} names={names} runId={run.id} />
          {words && bank.file!.skipped.length > 0 ? <InlineMessage tone="warning">{words.leftOut}</InlineMessage> : null}
          <InlineMessage tone="info">
            <p className="font-medium">{t('bankFile.next')}</p>
            <p>{t('bankFile.nextText')}</p>
          </InlineMessage>
        </>
      ) : (
        <>
        {refused.length > 0 ? (
          <InlineMessage tone="danger" role="alert">
            <p>{madeBefore ? words?.repeated : words?.nobody}</p>
            <ul className="mt-1 list-disc ps-5">
              {refused.map(({ id, code }) => (
                <li key={id}>
                  {names.get(id) ?? t('common.unknownEmployee')}: {t(`wps.reason.${code}`, { defaultValue: code })}
                </li>
              ))}
            </ul>
          </InlineMessage>
        ) : null}
        {words && asks ? (
          <div className="flex flex-col gap-2">
            <InlineMessage tone="warning" role="alert">{words.ask}</InlineMessage>
            <CheckboxField name="acknowledge_bank_file" label={words.acknowledge} checked={knowsFile} onChange={setKnowsFile} />
            {asked && !knowsFile ? <p role="alert" className="text-xs font-medium text-danger-fg">{words.tick}</p> : null}
          </div>
        ) : words?.same ? (
          <InlineMessage tone="info">{words.same}</InlineMessage>
        ) : null}
        <div className="grid grid-cols-1 gap-4 sm:grid-cols-3">
          <Field label={t('bankFile.valueDate')} hint={t('bankFile.valueDateHint')} error={shownDateError ? t(shownDateError) : undefined} required>
            {(control) => (
              <Input
                {...control}
                name="value_date"
                type="date"
                dir="ltr"
                min={today}
                value={valueDate}
                onChange={(event) => {
                  setValueDate(event.target.value);
                  changed();
                }}
              />
            )}
          </Field>
          <Field label={t('bankFile.wageType')} hint={wageType ? t(`bankFile.wageTypeHint.${wageType}`) : undefined}>
            {(control) => (
              <Select {...control} name="wage_type" value={wageType} onChange={(event) => { setWageType(event.target.value as WageType | ''); changed(); }}>
                {words?.same ? <option value="">{words.sameKind}</option> : null}
                {WAGE_TYPES.map((type) => (
                  <option key={type} value={type}>
                    {t(`bankFile.wage.${type}`)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
          <Field label={t('bankFile.language')} hint={t('bankFile.languageHint')}>
            {(control) => (
              <Select {...control} name="language" value={language} onChange={(event) => setLanguage(event.target.value as FileLanguage)}>
                {FILE_LANGUAGES.map((one) => (
                  <option key={one} value={one}>
                    {t(`bankFile.lang.${one}`)}
                  </option>
                ))}
              </Select>
            )}
          </Field>
        </div>
        </>
      )}
    </FormDialog>
  );
}
