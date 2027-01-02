import { useId, useRef } from 'react';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { InlineMessage } from '@/components/ui/field';
import { usePayrollTranslation } from '../../usePayrollTranslation';

/** The ways that are allowed, in the order of the page, and the one that counts when nobody chooses. */
export interface Ways<W extends string> {
  ways: readonly W[];
  default: W;
}

/**
 * How money reaches the employee, for a type of loan (T-0279 S5) and for an addition (T-0280 S3f): several ways can be allowed, one of
 * them is the default and stays ticked. Where the server offers one way only, that one is shown and nothing can be chosen.
 */
export function WaysFields<W extends string>({
  offered,
  value,
  text,
  error,
  disabled = false,
  onChange,
}: {
  offered: readonly W[];
  value: Ways<W>;
  text: { title: string; question?: string; /** For what it counts from now on. */ note: string; name: (way: W) => string; about: (way: W) => string };
  error?: string;
  disabled?: boolean;
  onChange: (next: Ways<W>) => void;
}) {
  const { t } = usePayrollTranslation();
  const id = useId();
  const chosen = useRef<HTMLSpanElement>(null);

  function setDefault(way: W) {
    onChange({ ways: offered.filter((one) => one === way || value.ways.includes(one)), default: way });
    // The button that was pressed is gone: the focus goes to what stands in its place.
    requestAnimationFrame(() => chosen.current?.focus());
  }

  return (
    <fieldset className="flex min-w-0 flex-col gap-3" aria-describedby={`${id}-note${error ? ` ${id}-error` : ''}`}>
      <legend className="text-sm font-semibold">{text.title}</legend>
      {text.question ? <p className="text-sm text-muted-foreground">{text.question}</p> : null}
      <div id={`${id}-note`}>
        <InlineMessage>{text.note}</InlineMessage>
      </div>
      {offered.map((way) => {
        const isDefault = value.default === way;
        const name = text.name(way);
        return (
          <div key={way} className="flex flex-wrap items-start justify-between gap-x-3 gap-y-1 rounded-input border border-border p-3">
            <div className="min-w-0 flex-1 basis-48">
              <label className="flex min-h-6 items-center gap-2 text-sm font-medium max-md:min-h-11">
                <input
                  type="checkbox"
                  name={`way-${way}`}
                  className="size-4 shrink-0 accent-primary"
                  // The default is always allowed: another one is made the default first.
                  disabled={disabled || isDefault}
                  aria-describedby={`${id}-${way}`}
                  aria-invalid={error ? true : undefined}
                  checked={value.ways.includes(way)}
                  onChange={({ target }) => onChange({ ...value, ways: offered.filter((one) => (one === way ? target.checked : value.ways.includes(one))) })}
                />
                {name}
              </label>
              <p id={`${id}-${way}`} className="ps-6 text-sm text-muted-foreground">
                {text.about(way)}
              </p>
            </div>
            {offered.length === 1 ? null : isDefault ? (
              <span ref={chosen} tabIndex={-1} className="rounded-badge outline-none focus-visible:ring-2 focus-visible:ring-ring">
                <Badge tone="info">{t('paySettings.loans.types.payout.isDefault')}</Badge>
              </span>
            ) : (
              <Button type="button" size="sm" variant="outline" className="max-md:h-11" disabled={disabled} aria-label={t('paySettings.loans.types.payout.setDefaultOf', { way: name })} onClick={() => setDefault(way)}>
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
