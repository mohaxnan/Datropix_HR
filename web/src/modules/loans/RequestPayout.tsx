import { Field, Input } from '@/components/ui/field';
import { Choice } from './ChangeFields';
import type { LoanPayoutChoice, LoanPayoutWay } from './loanTypes';
import { useLoansTranslation } from './useLoansTranslation';

/**
 * How a requested loan is to be paid out, and when if by hand (T-0279 S3): only for who may say it, which the preview
 * answers. The payment itself is recorded after the approval, so no day of payment is asked for here.
 */
export function RequestPayout({ choice, way, due, errors, onWay, onDue }: { choice: LoanPayoutChoice; way: LoanPayoutWay; due: string; errors: { way?: string; due?: string }; onWay: (way: LoanPayoutWay) => void; onDue: (day: string) => void }) {
  const { t } = useLoansTranslation();
  return (
    <>
      {choice.payout_ways.length > 1 ? (
        <div>
          <Choice
            label={t('payout.way.label')}
            name="payout_way"
            options={choice.payout_ways.map((key) => ({ key, label: key === choice.default_payout ? t('request.payout.usual', { way: t(`payout.way.${key}`) }) : t(`payout.way.${key}`), about: t(`payout.way.about.${key}`) }))}
            value={way}
            onChange={onWay}
          />
          {errors.way ? (
            <p role="alert" className="text-xs font-medium text-danger-fg">
              {errors.way}
            </p>
          ) : null}
        </div>
      ) : (
        <dl className="text-sm">
          <dt className="font-medium">{t('payout.way.label')}</dt>
          <dd>
            {t(`payout.way.${way}`)}
            <span className="block text-muted-foreground">{t(`payout.way.about.${way}`)}</span>
          </dd>
        </dl>
      )}
      {way === 'OUTSIDE' ? (
        <Field label={t('payout.due')} hint={t('request.payout.dueHint')} required error={errors.due}>
          {(control) => <Input {...control} type="date" name="payout_due_on" value={due} onChange={(event) => onDue(event.target.value)} />}
        </Field>
      ) : null}
    </>
  );
}
