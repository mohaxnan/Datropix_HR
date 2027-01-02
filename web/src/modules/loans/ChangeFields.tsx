import { type ReactNode, useEffect, useId, useRef } from 'react';
import { Button } from '@/components/ui/button';
import { Field, InlineMessage, Input } from '@/components/ui/field';
import { CONSENT_MISSING, REASON_MAX, freeInstallments } from './loansModel';
import { Money, useMonthLabel } from './loansUi';
import type { Loan } from './loanTypes';
import type { Doubt } from './lostAnswer';
import { useLoansTranslation } from './useLoansTranslation';

/** One choice of a few, as radio buttons. */
export function Choice<K extends string>({
  label,
  name,
  options,
  value,
  onChange,
}: {
  label: string;
  name: string;
  options: ReadonlyArray<{ key: K; label: string; /** What it means, under it. */ about?: string }>;
  value: K;
  onChange: (key: K) => void;
}) {
  const id = useId();
  return (
    <fieldset className="flex flex-col gap-1">
      <legend className="mb-1 text-sm font-medium">{label}</legend>
      {options.map((option) => (
        <div key={option.key}>
          <label className="flex min-h-(--control-height) items-center gap-2 text-sm max-md:min-h-11">
            <input type="radio" name={name} className="size-4 accent-primary" aria-describedby={option.about ? `${id}-${option.key}` : undefined} checked={value === option.key} onChange={() => onChange(option.key)} />
            {option.label}
          </label>
          {option.about ? (
            <p id={`${id}-${option.key}`} className="ps-6 text-sm text-muted-foreground">
              {option.about}
            </p>
          ) : null}
        </div>
      ))}
    </fieldset>
  );
}

/** What is known after an answer that never came. */
export function DoubtNote({ of: doubt, busy }: { of: Doubt | null; busy: boolean }) {
  const { t } = useLoansTranslation();
  return doubt ? <InSight busy={busy}>{t(`lost.${doubt}`)}</InSight> : null;
}

/** A long form would hide what is known after a lost answer: it is brought into sight, after every look again (`busy` ends). */
export function InSight({ busy, children }: { busy: boolean; children: ReactNode }) {
  const note = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!busy) note.current?.scrollIntoView({ block: 'center' });
  }, [busy, children]);
  return (
    <div ref={note}>
      <InlineMessage tone="warning" role="alert">
        {children}
      </InlineMessage>
    </div>
  );
}

/** Why the loan is changed. HR must say it; the employee may. */
export function ReasonField({
  value,
  error,
  required,
  onChange,
}: {
  value: string;
  error?: string;
  required: boolean;
  onChange: (value: string) => void;
}) {
  const { t } = useLoansTranslation();
  return (
    <Field
      label={t('change.reason')}
      hint={required ? t('change.reasonHint', { max: REASON_MAX }) : t('payment.noteHint', { max: REASON_MAX })}
      required={required}
      error={error ? t(error) : undefined}
    >
      {(control) => <Input {...control} name="reason" value={value} onChange={(event) => onChange(event.target.value)} />}
    </Field>
  );
}

/** The installments that no payroll run holds, to choose from. */
export function InstallmentPicker({
  loan,
  value,
  error,
  onChange,
}: {
  loan: Loan;
  value: readonly number[];
  error?: string;
  onChange: (seqs: number[]) => void;
}) {
  const { t } = useLoansTranslation();
  const monthLabel = useMonthLabel();
  const errorId = useId();
  return (
    <fieldset className="flex flex-col gap-1" aria-describedby={error ? errorId : undefined}>
      <legend className="mb-1 text-sm font-medium">{t('postpone.pick')}</legend>
      {freeInstallments(loan).map((item) => (
        <label key={item.seq} className="flex min-h-(--control-height) items-center gap-2 text-sm">
          <input
            type="checkbox"
            name="installment_seqs"
            className="size-4 accent-primary"
            aria-invalid={error ? true : undefined}
            checked={value.includes(item.seq)}
            onChange={(event) => onChange(event.target.checked ? [...value, item.seq] : value.filter((seq) => seq !== item.seq))}
          />
          <span>
            {t('postpone.item', { seq: item.seq, month: monthLabel(item.due_month) })} · <Money halalas={item.amount} unit />
          </span>
        </label>
      ))}
      {error ? (
        <p id={errorId} className="text-xs font-medium text-danger-fg">
          {t(error)}
        </p>
      ) : null}
    </fieldset>
  );
}

/** The sentence of a refusal (`useLoanSave`), said at once. */
export function Refused({ text, onPapers }: { text: string | null; /** The way to the signed paper, when it is the consent that is missing. */ onPapers?: () => void }) {
  const { t } = useLoansTranslation();
  return text ? (
    <InlineMessage tone="warning" role="alert" className="flex flex-wrap items-center gap-3">
      <span className="flex-1 basis-48">{t(text)}</span>
      {text === CONSENT_MISSING && onPapers ? (
        <Button type="button" size="sm" variant="outline" onClick={onPapers}>
          {t('consent.toPapers')}
        </Button>
      ) : null}
    </InlineMessage>
  ) : null;
}
