import { useState } from 'react';
import { Field, InlineMessage, Input, Select } from '@/components/ui/field';
import { useTodayCivilDate } from '@/lib/date';
import { FormDialog } from '@/modules/approvals/approvalsUi';
import { useMonthLabel } from '@/modules/time/timeUi';
import { BankFileResult, useBankFile } from '../payments/paymentsUi';
import type { Transfer } from '../payments/transfers/transfersModel';
import type { PayrollRun } from '../payrollTypes';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { FILE_LANGUAGES, type FileLanguage, WAGE_TYPES, type WageType, bankFileServerErrors, valueDateProblem } from './bankFileModel';
import { useRunDirectory } from '../run/runDirectory';

/**
 * The bank file (WPS) of a locked run, with its choices (T-0244 S9a, knowledge §8.1 and §12.2): the day the bank pays,
 * wages or other money, and the one language of the names in it. The file goes to the bank; the bank pays and gives back a
 * stamped file, and only that one is uploaded to Mudad. After it is made the dialog says what is in it, what its header
 * lacks and who was left out. The file text is handed to the browser at once and kept nowhere.
 *
 * `transfer`: only the people of this prepared transfer (T-0261); its planned day is the day of the bank. `leftOut`, `nobody`: what it
 * means for that transfer when the file left people out, or nobody could be in it. `onMade`: a file was made.
 */
export function BankFileDialog({ run, transfer, title, leftOut, nobody, onClose, onMade }: { run: PayrollRun; transfer?: Transfer; title?: string; leftOut?: string; nobody?: string; onClose: () => void; onMade?: () => void }) {
  const { t } = usePayrollTranslation();
  // People left out are named when the reader may see the list of employees, else shown by their number.
  const directory = useRunDirectory();
  const monthLabel = useMonthLabel();
  const today = useTodayCivilDate();
  const bank = useBankFile(run);
  // The pay day of the group while it is not over: the bank takes no earlier day than today.
  const [valueDate, setValueDate] = useState(() => [transfer?.planned_on, run.pay_date].find((day) => day && day >= today) ?? today);
  const [wageType, setWageType] = useState<WageType>('WAGES');
  const [language, setLanguage] = useState<FileLanguage>('AR');
  const [dateError, setDateError] = useState<string | null>(null);

  async function submit(): Promise<boolean> {
    const problem = valueDateProblem(valueDate, today);
    setDateError(problem);
    if (problem) return true;
    const made = await bank.download(undefined, { value_date: valueDate.trim(), wage_type: wageType, language, ...(transfer ? { transfer_id: transfer.id } : {}) });
    if (made) onMade?.();
    // Refused: a value date the server would not take gets the focus (nothing else in the form can be wrong).
    return made === null;
  }

  // A refusal on the value date belongs under the field, not only in the summary.
  const serverDate = bank.failure ? bankFileServerErrors(bank.failure.details).value_date : undefined;
  const shownDateError = dateError ?? serverDate ?? null;
  const done = bank.file !== null;
  const names = new Map(directory.list.map((one) => [one.id, directory.name(one.id)]));
  /** Nobody of the transfer can be in a file (409 `people[<employee>]`, each with his reason). */
  const refused = transfer ? (bank.failure?.details ?? []).flatMap(({ field, code }) => {
    const id = /^people\[([^\]]+)\]$/.exec(field)?.[1];
    return id ? [{ id, code }] : [];
  }) : [];

  return (
    <FormDialog
      title={title ?? t('bankFile.title', { month: monthLabel(run.month) })}
      description={t('bankFile.about')}
      saving={bank.busy}
      savingLabel={t('run.preparing')}
      failure={serverDate || refused.length > 0 ? null : bank.failure}
      hasErrors={shownDateError !== null}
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
          {leftOut && bank.file!.skipped.length > 0 ? <InlineMessage tone="warning">{leftOut}</InlineMessage> : null}
          <InlineMessage tone="info">
            <p className="font-medium">{t('bankFile.next')}</p>
            <p>{t('bankFile.nextText')}</p>
          </InlineMessage>
        </>
      ) : (
        <>
        {refused.length > 0 ? (
          <InlineMessage tone="danger" role="alert">
            <p>{nobody}</p>
            <ul className="mt-1 list-disc ps-5">
              {refused.map(({ id, code }) => (
                <li key={id}>
                  {names.get(id) ?? t('common.unknownEmployee')}: {t(`wps.reason.${code}`, { defaultValue: code })}
                </li>
              ))}
            </ul>
          </InlineMessage>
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
                  setDateError(null);
                  if (bank.failure) bank.reset();
                }}
              />
            )}
          </Field>
          <Field label={t('bankFile.wageType')} hint={t(`bankFile.wageTypeHint.${wageType}`)}>
            {(control) => (
              <Select {...control} name="wage_type" value={wageType} onChange={(event) => setWageType(event.target.value as WageType)}>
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
