import { SaudiRiyalIcon } from 'lucide-react';

/**
 * An amount in riyals with the Saudi riyal symbol. The symbol stands to the left of the number in both languages.
 * No font we ship has the new character, so it is drawn; `unit` (the word of the module's strings) stays in the text
 * for screen readers, search and copy.
 */
export function Riyal({ amount, unit }: { /** The formatted number. */ amount: string; unit: string }) {
  return (
    <span className="inline-flex items-center gap-1 whitespace-nowrap tabular-nums ltr:flex-row-reverse">
      {/* Its line is the line of the text around it, also when the symbol comes first. */}
      <bdi dir="ltr" className="self-baseline">
        {amount}
      </bdi>{' '}
      <SaudiRiyalIcon data-slot="riyal" size="1em" className="shrink-0" aria-hidden="true" />
      <span className="sr-only">{unit}</span>
    </span>
  );
}
