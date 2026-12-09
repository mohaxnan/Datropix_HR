import { expect, test, type Page } from '@playwright/test';

// Phase 1 gate G4 (ai-workspace/phases/PHASE1_FOUNDATION.md): the web app shows Arabic RTL by default,
// switches to English LTR, and shows a Hijri + Gregorian date. Review: T-0016.

const LOCALE_STORAGE_KEY = 'datropix.locale';

async function expectDocumentLocale(page: Page, lang: 'ar' | 'en', dir: 'rtl' | 'ltr') {
  const html = page.locator('html');
  await expect(html).toHaveAttribute('lang', lang);
  await expect(html).toHaveAttribute('dir', dir);
}

async function openLanguageMenu(page: Page, currentLabel: RegExp) {
  await page.getByRole('button', { name: currentLabel }).click();
}

test.describe('language and direction', () => {
  test('a first visit with a clean profile is Arabic, right-to-left', async ({ page }) => {
    await page.goto('/');
    await expectDocumentLocale(page, 'ar', 'rtl');
    await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
    await page.screenshot({ path: 'test-results/g4-ar-rtl.png', fullPage: true });
  });

  test('an English browser still starts in Arabic (the product default, not the browser language)', async ({
    browser,
  }) => {
    const context = await browser.newContext({ locale: 'en-US' });
    const page = await context.newPage();
    await page.goto('/');
    await expectDocumentLocale(page, 'ar', 'rtl');
    await context.close();
  });

  test('switching to English gives left-to-right and survives a reload', async ({ page }) => {
    await page.goto('/');
    await openLanguageMenu(page, /اللغة/);
    await page.getByRole('menuitemradio', { name: 'English' }).click();
    await expectDocumentLocale(page, 'en', 'ltr');
    await expect(page.getByRole('button', { name: /Language/ })).toBeVisible();
    await page.screenshot({ path: 'test-results/g4-en-ltr.png', fullPage: true });

    await page.reload();
    await expectDocumentLocale(page, 'en', 'ltr');
    expect(await page.evaluate((key) => window.localStorage.getItem(key), LOCALE_STORAGE_KEY)).toBe('en');
  });

  test('switching back to Arabic restores right-to-left', async ({ page }) => {
    await page.addInitScript((key) => window.localStorage.setItem(key, 'en'), LOCALE_STORAGE_KEY);
    await page.goto('/');
    await expectDocumentLocale(page, 'en', 'ltr');
    await openLanguageMenu(page, /Language/);
    await page.getByRole('menuitemradio', { name: 'العربية' }).click();
    await expectDocumentLocale(page, 'ar', 'rtl');
  });

  test('an unknown stored language falls back to Arabic', async ({ page }) => {
    await page.addInitScript((key) => window.localStorage.setItem(key, 'fr'), LOCALE_STORAGE_KEY);
    await page.goto('/');
    await expectDocumentLocale(page, 'ar', 'rtl');
  });
});

test.describe('Hijri and Gregorian date on screen', () => {
  // G4 needs a date shown in BOTH calendars in the running app. The shell top bar shows today's date since
  // T-0050 (finding F3 in ai-workspace/reports/reviews/2026-12-08_2200_claude-qa_T-0016.md).
  test('the shell shows today in Hijri (Umm al-Qura) and Gregorian', async ({ page }) => {
    await page.clock.setFixedTime(new Date('2025-03-01T09:00:00Z')); // 1 Ramadan 1446 AH (Umm al-Qura)
    await page.goto('/');
    await expect(page.getByText(/1446/)).toBeVisible();
    await expect(page.getByText(/2025/)).toBeVisible();
    await expect(page.locator('time[datetime="2025-03-01"]')).toHaveText('1 رمضان 1446 · 01 مارس 2025');
  });

  test('the date follows the English interface', async ({ page }) => {
    await page.addInitScript((key) => window.localStorage.setItem(key, 'en'), LOCALE_STORAGE_KEY);
    await page.clock.setFixedTime(new Date('2025-03-01T09:00:00Z'));
    await page.goto('/');
    await expect(page.locator('time[datetime="2025-03-01"]')).toHaveText('1 Ramadan 1446 · 01 Mar 2025');
  });
});
