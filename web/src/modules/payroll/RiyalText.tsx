import { Fragment } from 'react';
import { Riyal, RiyalSign } from '@/components/common/Riyal';
import { useThemeScope } from '@/lib/themeScope';
import { usePayrollTranslation } from './usePayrollTranslation';

/** "1,250.00 ر.س", "SAR 1,250.00", "1,250.00 SAR", or the letters alone, as in the head of a column. */
const CURRENCY = /([-−+]?\d[\d,]*(?:\.\d+)?)\s*(?:ر\.س(?!\p{L})|SAR\b)|\bSAR\s([-−+]?\d[\d,]*(?:\.\d+)?)|(?<!\p{L})ر\.س(?!\p{L})|\bSAR\b/gu;

/** Around text that somebody typed (private-use characters, never shown): its letters are his, not a currency (q977-6). */
const OPEN = '\uE000';
const CLOSE = '\uE001';
const TYPED = /\uE000([^\uE001]*)\uE001/;
/** A name, a note or any other typed text inside a sentence for {@link RiyalText}. Only for that: nothing else takes the marks off. */
export const typed = (text: string) => `${OPEN}${text.replaceAll(OPEN, '').replaceAll(CLOSE, '')}${CLOSE}`;

/**
 * A sentence or a heading of the payroll section with the riyal symbol instead of the letters. The letters stay for
 * screen readers, search and copy, and on the pages of the other sections.
 */
export function RiyalText({ children: text }: { children: string }) {
  const { t } = usePayrollTranslation();
  const scope = useThemeScope();
  // Odd parts were typed.
  const pieces = text.split(TYPED);
  if (!scope) return pieces.join('');
  return pieces.map((piece, index) => <Fragment key={index}>{index % 2 === 1 ? piece : withSymbol(piece, t('common.sar'))}</Fragment>);
}

function withSymbol(text: string, unit: string) {
  const parts = [];
  let from = 0;
  for (const match of text.matchAll(CURRENCY)) {
    const amount = match[1] ?? match[2];
    parts.push(
      text.slice(from, match.index),
      amount ? (
        <Riyal key={match.index} amount={amount} unit={unit} />
      ) : (
        <RiyalSign key={match.index} unit={unit} />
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
