import { expect, test } from '@playwright/test';

// T-0051 red proof — THROWAWAY, never merged. A seeded failing spec must turn job e2e and ci-gate red.
test('seeded failure: the shell is never served in Klingon', async ({ page }) => {
  await page.goto('/');
  await expect(page.locator('html')).toHaveAttribute('lang', 'tlh', { timeout: 3_000 });
});
