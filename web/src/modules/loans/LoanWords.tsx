import { useId, useState } from 'react';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { useApiClient } from '@/lib/api';
import { useDateFormatters } from '@/lib/date';
import { FormDialog, usePick } from '@/modules/approvals/approvalsUi';
import { loansApi } from './loansApi';
import { NOTE_MAX } from './loansModel';
import type { Loan, LoanAddition } from './loanTypes';
import { useLoanSave } from './useLoanSave';
import { useLoansTranslation } from './useLoansTranslation';

/** Who guarantees the loan and what it is for: what the request said, and under it what was added later, by whom and when (K10). */
export function LoanWords({ loan }: { loan: Loan }) {
  const { t } = useLoansTranslation();
  const added = (field: LoanAddition['field']) => (loan.additions ?? []).filter((one) => one.field === field);
  const description = added('DESCRIPTION');
  return (
    <>
      <Said title={t('words.guarantors')} text={loan.guarantor_names ?? null} none={t('words.none')} additions={added('GUARANTORS')} />
      {loan.note || description.length > 0 ? <Said title={t('words.description')} text={loan.note} none={null} additions={description} /> : null}
    </>
  );
}

function Said({ title, text, none, additions }: { title: string; text: string | null; none: string | null; additions: readonly LoanAddition[] }) {
  const { t } = useLoansTranslation();
  const dates = useDateFormatters();
  const pick = usePick();
  const id = useId();
  const box = 'rounded-input border border-border bg-muted px-3.5 py-3 wrap-anywhere';
  return (
    <div className="text-sm">
      <p id={id}>{title}</p>
      <div aria-labelledby={id} role="group" className="mt-1.5 flex flex-col gap-1.5">
        {text ? <p className={box}>{text}</p> : additions.length === 0 && none ? <p className="text-muted-foreground">{none}</p> : null}
        {additions.map((one) => (
          <div key={one.id} className={box}>
            <p>{one.text}</p>
            <p className="mt-1 text-muted-foreground">
              {one.added_by
                ? t('words.addedBy', { name: pick(one.added_by.full_name_ar, one.added_by.full_name_en), date: dates.instant(one.added_at) })
                : t('words.addedOn', { date: dates.instant(one.added_at) })}
            </p>
          </div>
        ))}
      </div>
    </div>
  );
}

/** More guarantors or more description. The request keeps its own words, and nothing added is changed again. */
export function AddToLoanDialog({ loan, onClose, onSaved, onRefused }: { loan: Loan; onClose: () => void; onSaved: (loan: Loan) => void; onRefused: () => void }) {
  const { t } = useLoansTranslation();
  const client = useApiClient();
  const [guarantors, setGuarantors] = useState('');
  const [note, setNote] = useState('');
  const { saving, errors, setErrors, refused, failure, save } = useLoanSave<'guarantor_names' | 'note'>({ fields: ['guarantor_names', 'note'], onRefused });

  function submit() {
    const body = { guarantor_names: guarantors.trim() || null, note: note.trim() || null };
    if (!body.guarantor_names && !body.note) {
      setErrors({ guarantor_names: 'words.one' });
      return true;
    }
    return save(() => loansApi.add(client, loan.id, body), onSaved);
  }

  return (
    <FormDialog title={t('words.addTitle')} description={t('words.addAbout')} saving={saving} failure={failure} hasErrors={Object.values(errors).some(Boolean)} onClose={onClose} onSubmit={submit} submitLabel={t('words.save')}>
      <Field label={t('words.moreGuarantors')} hint={`${t('words.guarantorsHint')} ${t('words.read')}`} error={errors.guarantor_names ? t(errors.guarantor_names) : undefined}>
        {(control) => <Input {...control} name="guarantor_names" maxLength={NOTE_MAX} value={guarantors} onChange={(event) => setGuarantors(event.target.value)} />}
      </Field>
      <Field label={t('words.moreDescription')} hint={`${t('request.noteHint', { max: NOTE_MAX })} ${t('words.read')}`} error={errors.note ? t(errors.note) : undefined}>
        {(control) => <Input {...control} name="note" maxLength={NOTE_MAX} value={note} onChange={(event) => setNote(event.target.value)} />}
      </Field>
      {refused ? (
        <InlineMessage tone="warning" role="alert">
          {t(refused)}
        </InlineMessage>
      ) : null}
    </FormDialog>
  );
}
