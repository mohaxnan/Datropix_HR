import { useId, useRef } from 'react';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import type { LoanPayoutWay } from '@/modules/loans/loanTypes';
import { usePayrollTranslation } from '../../usePayrollTranslation';
import type { TypeValues } from './loanTypeChanges';

const WAYS: readonly LoanPayoutWay[] = ['IN_RUN', 'OUTSIDE'];
type Ways = Pick<TypeValues, 'payout_ways' | 'default_payout'>;

/**
 * How the money of a loan reaches the employee: both ways can be allowed, one of them is the default and stays ticked.
 * It holds for the loans asked for from then on (T-0279 S5), and the card says so.
 */
export function PayoutCard({ values, error, onChange }: { values: Ways; error?: string; onChange: (next: Ways) => void }) {
  const { t } = usePayrollTranslation();
  const id = useId();
  const chosen = useRef<HTMLSpanElement>(null);

  function setDefault(way: LoanPayoutWay) {
    onChange({ payout_ways: WAYS.filter((one) => one === way || values.payout_ways.includes(one)), default_payout: way });
    // The button that was pressed is gone: the focus goes to what stands in its place.
    requestAnimationFrame(() => chosen.current?.focus());
  }

  return (
    <fieldset className="flex min-w-0 flex-col gap-3" aria-describedby={`${id}-note${error ? ` ${id}-error` : ''}`}>
      <legend className="text-sm font-semibold">{t('paySettings.loans.types.payout.title')}</legend>
      <p className="text-sm text-muted-foreground">{t('paySettings.loans.types.payout.question')}</p>
      <div id={`${id}-note`}>
        <InlineMessage>{t('paySettings.loans.types.payout.note')}</InlineMessage>
      </div>
      {WAYS.map((way) => {
        const isDefault = values.default_payout === way;
        const name = t(`paySettings.loans.types.payout.way.${way}`);
        return (
          <div key={way} className="flex flex-wrap items-start justify-between gap-x-3 gap-y-1 rounded-input border border-border p-3">
            <div className="min-w-0 flex-1 basis-48">
              <label className="flex min-h-6 items-center gap-2 text-sm font-medium max-md:min-h-11">
                <input
                  type="checkbox"
                  name={`payout-${way}`}
                  className="size-4 shrink-0 accent-primary"
                  // The default is always allowed: another one is made the default first.
                  disabled={isDefault}
                  aria-describedby={`${id}-${way}`}
                  aria-invalid={error ? true : undefined}
                  checked={values.payout_ways.includes(way)}
                  onChange={({ target }) => onChange({ ...values, payout_ways: WAYS.filter((one) => (one === way ? target.checked : values.payout_ways.includes(one))) })}
                />
                {name}
              </label>
              <p id={`${id}-${way}`} className="ps-6 text-sm text-muted-foreground">
                {t(`paySettings.loans.types.payout.about.${way}`)}
              </p>
            </div>
            {isDefault ? (
              <span ref={chosen} tabIndex={-1} className="rounded-badge outline-none focus-visible:ring-2 focus-visible:ring-ring">
                <Badge tone="info">{t('paySettings.loans.types.payout.isDefault')}</Badge>
              </span>
            ) : (
              <Button type="button" size="sm" variant="outline" className="max-md:h-11" aria-label={t('paySettings.loans.types.payout.setDefaultOf', { way: name })} onClick={() => setDefault(way)}>
                {t('paySettings.loans.types.payout.setDefault')}
              </Button>
            )}
          </div>
        );
      })}
      {error ? (
        <p id={`${id}-error`} className="text-xs font-medium text-danger-fg">
          {error}
        </p>
      ) : null}
    </fieldset>
  );
}
