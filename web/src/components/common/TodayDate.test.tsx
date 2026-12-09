import { act, render, screen } from '@testing-library/react';
import { I18nextProvider } from 'react-i18next';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createI18n } from '@/app/i18n';
import { TODAY_REFRESH_MS } from '@/lib/date';
import { TodayDate } from './TodayDate';

function renderTodayDate() {
  const i18n = createI18n();
  render(
    <I18nextProvider i18n={i18n}>
      <TodayDate />
    </I18nextProvider>,
  );
  return { i18n };
}

const dateElement = () => screen.getByTestId('today-date');
const timeElement = () => dateElement().querySelector('time');

describe('TodayDate (shell)', () => {
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ['Date', 'setInterval', 'clearInterval'] });
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it('shows today in Hijri (Umm al-Qura) and Gregorian, Arabic by default', () => {
    vi.setSystemTime(new Date('2025-03-01T09:00:00Z')); // 1 Ramadan 1446
    renderTodayDate();
    expect(timeElement()).toHaveAttribute('dateTime', '2025-03-01');
    expect(timeElement()).toHaveTextContent('1 رمضان 1446 · 01 مارس 2025');
    expect(dateElement()).toHaveTextContent('تاريخ اليوم:');
    expect(dateElement().querySelector('.sr-only')).toHaveTextContent('تاريخ اليوم:');
  });

  it('follows the language switch (English)', async () => {
    vi.setSystemTime(new Date('2025-03-01T09:00:00Z'));
    const { i18n } = renderTodayDate();
    await act(async () => {
      await i18n.changeLanguage('en');
    });
    expect(timeElement()).toHaveTextContent('1 Ramadan 1446 · 01 Mar 2025');
    expect(dateElement()).toHaveTextContent("Today's date:");
  });

  it('uses Saudi time, not UTC: 22:30 UTC is already the next day in Riyadh', () => {
    vi.setSystemTime(new Date('2025-02-28T22:30:00Z')); // 01:30 on 1 March in Riyadh (UTC+3)
    renderTodayDate();
    expect(timeElement()).toHaveAttribute('dateTime', '2025-03-01');
  });

  it('turns over at midnight without a reload', () => {
    vi.setSystemTime(new Date('2025-03-01T20:59:30Z')); // 23:59:30 Riyadh
    renderTodayDate();
    expect(timeElement()).toHaveAttribute('dateTime', '2025-03-01');
    act(() => {
      vi.advanceTimersByTime(TODAY_REFRESH_MS);
    });
    expect(timeElement()).toHaveAttribute('dateTime', '2025-03-02');
    expect(timeElement()).toHaveTextContent('2 رمضان 1446 · 02 مارس 2025');
  });

  it('is hidden on narrow screens only (visible from sm up)', () => {
    vi.setSystemTime(new Date('2025-03-01T09:00:00Z'));
    renderTodayDate();
    expect(dateElement().className).toContain('hidden');
    expect(dateElement().className).toContain('sm:block');
  });
});
