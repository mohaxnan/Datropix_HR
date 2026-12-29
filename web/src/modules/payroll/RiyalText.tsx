import { SaudiRiyalIcon } from 'lucide-react';
import { Riyal } from '@/components/common/Riyal';
import { useThemeScope } from '@/lib/themeScope';
import { usePayrollTranslation } from './usePayrollTranslation';

/** "1,250.00 ر.س", "SAR 1,250.00", "1,250.00 SAR", or the letters alone, as in the head of a column. */
const CURRENCY = /([-−+]?\d[\d,]*(?:\.\d+)?)\s*(?:ر\.س|SAR\b)|\bSAR\s([-−+]?\d[\d,]*(?:\.\d+)?)|ر\.س|\bSAR\b/g;

/**
 * A sentence or a heading of the payroll section with the riyal symbol instead of the letters. The letters stay for
 * screen readers, search and copy, and on the pages of the other sections.
 */
export function RiyalText({ children: text }: { children: string }) {
  const { t } = usePayrollTranslation();
  const scope = useThemeScope();
  if (!scope) return text;
  const parts = [];
  let from = 0;
  for (const match of text.matchAll(CURRENCY)) {
    const amount = match[1] ?? match[2];
    parts.push(
      text.slice(from, match.index),
      amount ? (
        <Riyal key={match.index} amount={amount} unit={t('common.sar')} />
      ) : (
        <span key={match.index}>
          <SaudiRiyalIcon data-slot="riyal" size="1em" className="inline align-text-bottom" aria-hidden="true" />
          <span className="sr-only">{t('common.sar')}</span>
        </span>
      ),
    );
    from = match.index + match[0].length;
  }
  return (
    <>
      {parts}
      {text.slice(from)}
    </>
  );
}
