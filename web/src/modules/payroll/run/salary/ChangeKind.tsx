import { useId } from 'react';
import { useDateFormatters } from '@/lib/date';
import { ReasonField } from '@/modules/people/reviews/ReasonField';
import { LATE_REASON as WHY } from '../../lateJoiners/lateJoinersModel';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import type { SalaryChangeKind } from './salaryApi';

// What a salary change is, and what becomes of the closed months it was agreed for (T-0280 S7, #1108).

function Choice({ name, checked, label, about, onChoose }: { name: string; checked: boolean; label: string; about?: string; onChoose: () => void }) {
  const id = useId();
  return (
    <label className="flex cursor-pointer items-start gap-3 py-1.5 max-md:min-h-11">
      <input type="radio" name={name} className="mt-0.5 size-4 shrink-0 accent-primary" checked={checked} onChange={onChoose} aria-labelledby={id} aria-describedby={about ? `${id}-about` : undefined} />
      <span>
        <span id={id}>{label}</span>
        {about ? (
          <span id={`${id}-about`} className="block text-xs text-muted-foreground">
            {about}
          </span>
        ) : null}
      </span>
    </label>
  );
}

const KINDS = ['RAISE', 'CORRECTION'] as const;

/** A raise, or an amount that was entered wrong. Nobody has to say it. */
export function KindChoice({ value, onChange }: { value: SalaryChangeKind | null; onChange: (kind: SalaryChangeKind | null) => void }) {
  const { t } = usePayrollTranslation();
  return (
    <fieldset className="text-sm">
      <legend className="font-medium">{t('editSalary.kind.title')}</legend>
      {KINDS.map((kind) => (
        <Choice key={kind} name="salary-kind" checked={value === kind} label={t(`editSalary.kind.${kind}`)} about={t(`editSalary.kind.about.${kind}`)} onChoose={() => onChange(kind)} />
      ))}
      <Choice name="salary-kind" checked={value === null} label={t('editSalary.kind.unsaid')} onChoose={() => onChange(null)} />
    </fieldset>
  );
}

/** The date lies in closed months: they are paid by the next run, or on purpose not at all, with the reason of it. */
export function PastChoice({
  notPaid,
  opensOn,
  why,
  error,
  onPay,
  onSkip,
  onWhy,
}: {
  notPaid: boolean;
  /** The first day that is paid when the closed months are not. */
  opensOn: string;
  why: string;
  error: string | undefined;
  onPay: () => void;
  onSkip: () => void;
  onWhy: (text: string) => void;
}) {
  const { t } = usePayrollTranslation();
  const dates = useDateFormatters();
  return (
    <div data-past-choice="" className="flex flex-col gap-2 rounded-card border border-border px-3.5 py-3 text-sm">
      <fieldset>
        <legend className="float-start mb-1 font-medium">{t('editSalary.notPaid.title')}</legend>
        <div className="clear-both">
          <Choice name="salary-past" checked={!notPaid} label={t('editSalary.notPaid.PAY')} about={t('editSalary.notPaid.about.PAY')} onChoose={onPay} />
          <Choice name="salary-past" checked={notPaid} label={t('editSalary.notPaid.SKIP')} about={t('editSalary.notPaid.about.SKIP', { date: dates.civil(opensOn) })} onChoose={onSkip} />
        </div>
      </fieldset>
      {notPaid ? <ReasonField label={t('editSalary.notPaid.reason')} hint={t('editSalary.notPaid.reasonHint')} error={error} value={why} maxLength={WHY.max} onChange={onWhy} /> : null}
    </div>
  );
}
