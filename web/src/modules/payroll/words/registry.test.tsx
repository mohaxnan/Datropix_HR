import { render, screen } from '@testing-library/react';
import { I18nextProvider } from 'react-i18next';
import { describe, expect, it, vi } from 'vitest';
import { createI18n } from '@/app/i18n';
import { usePayrollTranslation } from '../usePayrollTranslation';
import { addPayrollWords } from './registry';

function Word({ name }: { name: string }) {
  const { t } = usePayrollTranslation();
  return <p>{t(name)}</p>;
}

describe('the payroll words of one i18next', () => {
  it('are put in once, however many components ask for them, and a later part reaches it by itself', () => {
    const i18n = createI18n();
    const put = vi.fn();
    i18n.store.on('added', put);
    const show = (name: string) => (
      <I18nextProvider i18n={i18n}>
        {Array.from({ length: 20 }, (_, at) => (
          <Word key={at} name={name} />
        ))}
      </I18nextProvider>
    );
    const view = render(show('common.sar'));
    const first = put.mock.calls.length;
    expect(first).toBeGreaterThan(0);
    view.rerender(show('common.sar'));
    expect(put).toHaveBeenCalledTimes(first);
    // Base alone has arrived here: one call for each language.
    expect(first).toBe(2);

    addPayrollWords({ ar: { laterPart: { word: 'كلمة' } }, en: { laterPart: { word: 'word' } } });
    view.rerender(show('laterPart.word'));
    expect(screen.getAllByText('كلمة')).toHaveLength(20);
    expect(i18n.exists('payroll:common.sar')).toBe(true);
  });
});
