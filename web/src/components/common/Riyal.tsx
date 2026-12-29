import { SaudiRiyalIcon } from 'lucide-react';

/** The symbol alone, on the line of the text around it. No font we ship has the new character, so it is drawn; `unit` (the word of the module's strings) stays in the text for screen readers, search and copy. */
export function RiyalSign({ unit }: { unit: string }) {
  return (
    <>
      <SaudiRiyalIcon data-slot="riyal" size="1em" className="riyal-sign inline" aria-hidden="true" />
      <span className="sr-only">{unit}</span>
    </>
  );
}

/**
 * An amount in riyals with the Saudi riyal symbol, which stands to the left of the number in both languages: hence the
 * direction. All of it is plain inline text, so that a copied sentence stays on one line.
 */
export function Riyal({ amount, unit }: { /** The formatted number. */ amount: string; unit: string }) {
  return (
    <span dir="rtl" className="whitespace-nowrap tabular-nums">
      <bdi dir="ltr">{amount}</bdi> <RiyalSign unit={unit} />
    </span>
  );
}
