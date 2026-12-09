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
    expect(dateElement().className).toMatch(/(^|\s)hidden(\s|$)/);
    expect(dateElement().className).toContain('sm:block');
  });
});

describe('TodayDate in the mobile menu (T-0060)', () => {
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ['Date', 'setInterval', 'clearInterval'] });
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  function renderBoth() {
    const i18n = createI18n();
    render(
      <I18nextProvider i18n={i18n}>
        <TodayDate />
        <TodayDate placement="menu" />
      </I18nextProvider>,
    );
    return { i18n, menu: screen.getByTestId('today-date-menu'), topbar: screen.getByTestId('today-date') };
  }

  it('shows the same date, label and screen-reader text as the top bar (Arabic)', () => {
    vi.setSystemTime(new Date('2025-03-01T09:00:00Z'));
    const { menu, topbar } = renderBoth();
    expect(menu.querySelector('time')).toHaveAttribute('dateTime', '2025-03-01');
    expect(menu.querySelector('time')).toHaveTextContent('1 رمضان 1446 · 01 مارس 2025');
    expect(menu.querySelector('.sr-only')).toHaveTextContent('تاريخ اليوم:');
    expect(menu).toHaveTextContent(topbar.textContent ?? '');
    expect(menu.innerHTML).toBe(topbar.innerHTML);
  });

  it('follows the language switch like the top bar (English)', async () => {
    vi.setSystemTime(new Date('2025-03-01T09:00:00Z'));
    const { i18n, menu, topbar } = renderBoth();
    await act(async () => {
      await i18n.changeLanguage('en');
    });
    expect(menu.querySelector('time')).toHaveTextContent('1 Ramadan 1446 · 01 Mar 2025');
    expect(menu).toHaveTextContent("Today's date:");
    expect(menu.innerHTML).toBe(topbar.innerHTML);
  });

  it('is visible below sm only, so exactly one date shows at any width', () => {
    vi.setSystemTime(new Date('2025-03-01T09:00:00Z'));
    const { menu } = renderBoth();
    expect(menu.className).toContain('sm:hidden');
    expect(menu.className).not.toMatch(/(^|\s)hidden(\s|$)/);
    // Logical CSS only: the separator and padding work in both directions.
    expect(menu.className).toMatch(/\bpx-4\b/);
    expect(menu.className).not.toMatch(/\b(pl|pr|ml|mr)-/);
  });
});
