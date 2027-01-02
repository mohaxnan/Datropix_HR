import { InfoIcon } from 'lucide-react';
import { type ReactNode, createContext, useContext, useMemo } from 'react';
import { Link } from '@/app/router';
import { Button } from '@/components/ui/button';
import { takenLine } from './entryName';
import { PAYROLL_PATHS } from './paths';
import { formatSar } from './payrollModel';
import type { EntryLegalWarning, RunEntry } from './payrollTypes';
import { RiyalText } from './RiyalText';
import { usePayrollTranslation } from './usePayrollTranslation';

// What to check for the lawfulness of a deduction that HR typed (T-0170, D19 to D23). Always a hint in quiet
// colours: it refuses nothing, changes no amount and never looks like an error.

/** A gap that a newer server sends and this page does not know is left out: there would be nothing to say. */
const GAPS: Record<EntryLegalWarning['gap'], true> = {
  BASIS_MISSING: true,
  CONSENT_FILE_MISSING: true,
  LOAN_ABOVE_TENTH: true,
  COURT_DEBT_ABOVE_QUARTER: true,
  DAMAGE_ABOVE_FIVE_DAYS: true,
};

const Hints = createContext<ReadonlyMap<string, EntryLegalWarning>>(new Map());

/** The hints of one run, for every list of its entries below. The server sends at most one per entry. */
export function LegalHintsProvider({ warnings, children }: { warnings: readonly EntryLegalWarning[] | undefined; children: ReactNode }) {
  const hints = useMemo(() => new Map((warnings ?? []).filter(({ gap }) => GAPS[gap]).map((warning) => [warning.entry_id, warning])), [warnings]);
  return <Hints value={hints}>{children}</Hints>;
}

const linkClasses = 'text-primary underline underline-offset-4 outline-none focus-visible:ring-2 focus-visible:ring-ring';

/** The hint under one entry, if it has one. */
export function LegalHint({ entry }: { entry: RunEntry }) {
  const { t } = usePayrollTranslation();
  const hint = useContext(Hints).get(entry.id);
  if (!hint) return null;
  const sums = { amount: formatSar(hint.amount ?? 0), limit: formatSar(hint.limit ?? 0) };
  return (
    <p className="mt-1 flex min-w-52 items-start gap-1.5 text-xs text-muted-foreground">
      <InfoIcon className="mt-0.5 size-3.5 shrink-0" aria-hidden="true" />
      <span>
        <RiyalText>{t(`legal.gap.${hint.gap}`, sums)}</RiyalText>
        {hint.gap === 'BASIS_MISSING' ? (
          <>
            {' '}
            <Link href={PAYROLL_PATHS.names} target="_blank" rel="noopener" className={linkClasses}>
              {t('legal.record')} <span className="sr-only">{t('names.linkNew')}</span>
            </Link>
          </>
        ) : null}
      </span>
    </p>
  );
}

/** An addition typed for a business trip or flight tickets of somebody whose approved request comes into a run by itself: he could be paid twice. */
export function TripTwiceHint({ entry }: { entry: RunEntry }) {
  const { t } = usePayrollTranslation();
  const twice = entry.kind === 'ADDITION' ? takenLine(entry.also_taken_by_system) : null;
  return twice ? <p className="mt-1 min-w-52 text-xs text-warning-fg">{t(`names.twice.${twice}`)}</p> : null;
}

/** One quiet line above the run's tabs, with the way to the entries. */
export function LegalHintsNote({ items, onShow }: { items: readonly RunEntry[]; onShow: (() => void) | null }) {
  const { t } = usePayrollTranslation();
  const hints = useContext(Hints);
  // An entry that was deleted a moment ago counts no more.
  const count = items.filter((entry) => hints.has(entry.id)).length;
  if (count === 0) return null;
  return (
    <div className="mb-4 flex flex-wrap items-center gap-x-3 gap-y-1 text-sm text-muted-foreground">
      <InfoIcon className="size-4 shrink-0" aria-hidden="true" />
      <p className="min-w-0 flex-1 basis-56">{t('legal.summary', { count })}</p>
      {onShow ? (
        <Button type="button" variant="outline" size="sm" className="max-sm:h-11" onClick={onShow}>
          {t('legal.show')}
        </Button>
      ) : null}
    </div>
  );
}
