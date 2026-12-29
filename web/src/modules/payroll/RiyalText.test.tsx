import { render } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { createI18n } from '@/app/i18n';
import { AppProviders } from '@/app/providers';
import { type ThemeScope, ThemeScopeProvider } from '@/lib/themeScope';
import { healthyApiClient } from '@/test/apiStub';
import { RiyalText, typed } from './RiyalText';

const show = (text: string, scope: ThemeScope | undefined = 'payroll') =>
  render(
    <AppProviders i18n={createI18n()} apiClient={healthyApiClient()}>
      <ThemeScopeProvider value={scope}>
        <p data-testid="text">
          <RiyalText>{text}</RiyalText>
        </p>
      </ThemeScopeProvider>
    </AppProviders>,
  ).getAllByTestId('text').at(-1)!;
/** What is seen: without the part that only a screen reader has. */
const seen = (element: HTMLElement) => {
  const copy = element.cloneNode(true) as HTMLElement;
  copy.querySelectorAll('.sr-only').forEach((part) => part.remove());
  copy.querySelectorAll('svg').forEach((icon) => icon.replaceWith('#'));
  return copy.textContent!.replace(/\s+/g, ' ').trim();
};

describe('the riyal symbol in a sentence of payroll', () => {
  it.each([
    ['قسط يونيو يصبح 1,300.00 ر.س', 'قسط يونيو يصبح 1,300.00 #', 1],
    ['آخر شهر وقسطه 500.00 ر.س، والمجموع 12,000.00 ر.س.', 'آخر شهر وقسطه 500.00 #، والمجموع 12,000.00 #.', 2],
    ['المبلغ (ر.س)', 'المبلغ (#)', 1],
    ['SAR 1,250.50 will be paid, SAR 6,000.', '1,250.50 # will be paid, 6,000 #.', 2],
    ['It becomes 300.00 SAR.', 'It becomes 300.00 #.', 1],
    ['The SARIE code', 'The SARIE code', 0],
    ['لم يتغيّر شيء', 'لم يتغيّر شيء', 0],
  ])('%s', (text, look, symbols) => {
    const shown = show(text);
    expect(seen(shown)).toBe(look);
    expect(shown.querySelectorAll('[data-slot="riyal"][aria-hidden="true"]')).toHaveLength(symbols);
    // Heard as before.
    expect(shown.querySelectorAll('.sr-only')).toHaveLength(symbols);
  });

  it('typed text keeps its letters, also an amount in it (q977-6)', () => {
    const shown = show(`البند الآن: ${typed('أمر.سابق 50 ر.س')}، 70.00 ر.س`);
    expect(seen(shown)).toBe('البند الآن: أمر.سابق 50 ر.س، 70.00 #');
    expect(shown.textContent).not.toMatch(/[\uE000\uE001]/);
    // Without the marks: letters inside words are no currency.
    expect(seen(show('أمر.سابق'))).toBe('أمر.سابق');
  });

  it('the pages of the other sections keep the letters', () => {
    const shown = render(<RiyalText>{`يبقى 500.00 ر.س ${typed('مصدر')}`}</RiyalText>, { wrapper: ({ children }) => <AppProviders i18n={createI18n()} apiClient={healthyApiClient()}>{children}</AppProviders> }).container;
    expect(shown).toHaveTextContent(/^يبقى 500\.00 ر\.س مصدر$/);
    expect(shown.querySelector('[data-slot="riyal"]')).toBeNull();
  });
});
