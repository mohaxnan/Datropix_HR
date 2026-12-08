import { act, renderHook } from '@testing-library/react';
import type { ReactNode } from 'react';
import { I18nextProvider } from 'react-i18next';
import { describe, expect, it } from 'vitest';
import { createI18n } from '@/app/i18n';
import { useDateFormatters } from './date';

function setup(settings?: Parameters<typeof useDateFormatters>[0]) {
  const i18n = createI18n();
  const wrapper = ({ children }: { children: ReactNode }) => <I18nextProvider i18n={i18n}>{children}</I18nextProvider>;
  const hook = renderHook(() => useDateFormatters(settings), { wrapper });
  return { i18n, hook };
}

describe('useDateFormatters', () => {
  it('defaults to Arabic, both calendars, Western digits', () => {
    const { hook } = setup();
    expect(hook.result.current.civil('2026-12-03')).toBe('23 جمادى الآخرة 1448 · 03 ديسمبر 2026');
  });

  it('follows a language switch', async () => {
    const { i18n, hook } = setup();
    await act(async () => {
      await i18n.changeLanguage('en');
    });
    expect(hook.result.current.civil('2026-12-03')).toBe('23 Jumada II 1448 · 03 Dec 2026');
  });

  it('applies the display settings and keeps a Hijri document value as written', () => {
    const { hook } = setup({ calendar: 'hijri', numerals: 'arab' });
    const recorded = { gregorian: '2024-05-09', hijri: '1445-10-30', calendar_source: 'HIJRI' } as const;
    expect(hook.result.current.recorded(recorded)).toBe('٣٠ شوال ١٤٤٥ هـ');
    expect(hook.result.current.instant('2026-12-03T09:05:00.000Z')).toBe('٢٣ جمادى الآخرة ١٤٤٨ هـ، ١٢:٠٥ م');
  });
});
