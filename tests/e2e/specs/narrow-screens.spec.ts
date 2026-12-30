import { type Page, expect, test } from '@playwright/test';
import { MOCK_BASE_URL } from '../fixtures/mockMode';

// T-0141 (UAT finding L4): on a phone no page may be wider than the screen. The first live run found every
// page 120 px too wide at 390 px (the top bar). This opens the main routes of the menu at 390 px (and the
// shell at 360 px) against the web app in MOCK mode (`vite --mode mock`: synthetic data from the MSW
// handlers, no API, signed in as a synthetic owner) and fails when the DOCUMENT scrolls sideways.
// A wide table may scroll inside its own frame; the page itself may not.

const ROUTES = [
  '/',
  '/me',
  '/me/payslips',
  '/me/violations',
  '/me/access',
  // Tasks (T-0148 W1): list (cards on a phone), board (one column), the record-proven loan task page.
  '/tasks',
  '/tasks?view=board',
  '/tasks?tab=all',
  '/tasks/7a000000-0000-4000-8000-000000000001',
  // Exit plans (T-0258 S1): the plans with the match preview, and the settlement of the demo's confirmed exit
  // (the plan that ran and its tasks).
  '/tasks/rules',
  '/tasks/exit-plans',
  '/eos/settlements/b0000000-0000-4000-8000-000000000001',
  '/notifications',
  '/people/employees',
  '/people/org',
  '/people/positions',
  '/people/expiring-documents',
  '/people/import',
  '/people/file-update',
  '/custody/assets',
  '/custody/mine',
  '/discipline/violations',
  '/discipline/objections',
  '/discipline/table',
  '/letters/mine',
  '/letters/manage',
  '/requests',
  // Request designer (T-0147w): the picker and a generated form (seeded mock types c_seed0001…3).
  '/requests/new',
  '/requests/new/c_seed0002',
  '/approvals',
  '/loans/mine',
  '/loans/manage',
  '/leave/mine',
  '/leave/calendar',
  '/leave/balances',
  '/time/attendance',
  '/time/board',
  '/time/punches',
  '/time/sheet',
  '/payroll/runs',
  '/payroll/names',
  '/payroll/pay-groups',
  '/payroll/calculation-settings',
  '/eos/settlements',
  '/eos/new',
  '/reports',
  '/reports/eos-liability',
  '/admin/company',
  '/admin/settings',
  // Settings hub sections (T-0146w): key pages and rules views.
  '/admin/settings/general',
  '/admin/settings/calendar',
  '/admin/settings/attendance',
  '/admin/settings/leave',
  '/admin/settings/payroll',
  '/admin/settings/pay-components',
  '/admin/settings/eos',
  '/admin/settings/discipline',
  '/admin/settings/security',
  '/admin/settings/alerts',
  '/admin/roles',
  '/admin/request-types',
  '/admin/request-types/1a000000-0000-4000-8000-000000000002',
  '/admin/request-types/1a000000-0000-4000-8000-000000000002?tab=form',
  '/admin/request-types/1a000000-0000-4000-8000-000000000002?tab=audience',
  '/admin/request-types/1a000000-0000-4000-8000-000000000002?tab=paths',
  '/admin/request-types/1a000000-0000-4000-8000-000000000002?tab=test',
  '/admin/leave',
  '/admin/time',
  '/admin/letter-templates',
  '/admin/alerts',
  '/admin/audit',
] as const;

/** Elements whose box ends outside the viewport, deepest first — the failure message names the culprit. */
async function horizontalOverflow(page: Page) {
  return page.evaluate(() => {
    const viewport = document.documentElement.clientWidth;
    const overflow = document.documentElement.scrollWidth - viewport;
    const culprits: string[] = [];
    if (overflow > 0) {
      for (const element of Array.from(document.body.querySelectorAll<HTMLElement>('*'))) {
        const box = element.getBoundingClientRect();
        if (box.width === 0 || (box.left >= -1 && box.right <= viewport + 1)) continue;
        // Inside a scroll box that clips it: allowed (the table scrolls in its own frame).
        let parent = element.parentElement;
        let clipped = false;
        while (parent && parent !== document.body) {
          const style = getComputedStyle(parent);
          if (style.overflowX !== 'visible') {
            const frame = parent.getBoundingClientRect();
            if (frame.left >= -1 && frame.right <= viewport + 1) clipped = true;
            break;
          }
          parent = parent.parentElement;
        }
        if (clipped) continue;
        const name = `${element.tagName.toLowerCase()}${element.id ? `#${element.id}` : ''}.${String(element.className).slice(0, 80)}`;
        culprits.push(`${name} [${Math.round(box.left)}…${Math.round(box.right)}]`);
      }
    }
    return { overflow, culprits: culprits.slice(-8) };
  });
}

async function openAndSettle(page: Page, route: string) {
  await page.goto(route);
  await expect(page.locator('#main-content')).toBeVisible({ timeout: 15_000 });
  await page.waitForLoadState('networkidle');
  // Data loads in the page itself (MSW in the client): wait for the loading skeletons to go.
  await expect(page.locator('main [aria-busy="true"]')).toHaveCount(0, { timeout: 15_000 });
}

test.describe('no page is wider than a phone', () => {
  test.use({ baseURL: MOCK_BASE_URL, viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true });

  for (const route of ROUTES) {
    test(`390 px: ${route}`, async ({ page }) => {
      await openAndSettle(page, route);
      const result = await horizontalOverflow(page);
      expect(result, `${route} is ${result.overflow} px wider than the screen`).toEqual({ overflow: 0, culprits: [] });
    });
  }

  test('360 px: the shell (top bar) fits, in Arabic and English', async ({ page }) => {
    await page.setViewportSize({ width: 360, height: 780 });
    await openAndSettle(page, '/');
    expect(await horizontalOverflow(page)).toEqual({ overflow: 0, culprits: [] });
    await page.evaluate(() => localStorage.setItem('datropix.locale', 'en'));
    await openAndSettle(page, '/');
    await expect(page.locator('html')).toHaveAttribute('dir', 'ltr');
    expect(await horizontalOverflow(page)).toEqual({ overflow: 0, culprits: [] });
  });

  for (const [width, height] of [[375, 667], [390, 844], [640, 360]] as const) {
    test(`${width} x ${height}: the whole menu can be reached`, async ({ page }) => {
      await page.setViewportSize({ width, height });
      await openAndSettle(page, '/');
      await page.locator('header').first().getByRole('button').first().click();
      const drawer = page.getByRole('dialog');
      // Every section open: the list is longer than the window and scrolls above the foot with the settings (T-0281).
      for (const folded = drawer.getByRole('button', { expanded: false }); (await folded.count()) > 0; ) await folded.first().click();
      const lastOfList = drawer.locator('a[href="/reports"]');
      const settings = drawer.locator('a[href="/admin/settings"]');
      await expect(lastOfList).not.toBeInViewport();
      await drawer.locator('a[href="/tasks"]').hover();
      await page.mouse.wheel(0, 5_000);
      await expect(lastOfList).toBeInViewport({ ratio: 1 });
      // Not under the foot either: this click lands on the link.
      await lastOfList.click({ trial: true });
      await expect(settings).toBeInViewport({ ratio: 1 });
      await settings.click();
      await expect(page).toHaveURL(/\/admin\/settings/);
    });
  }

  test('390 px: every top-bar control keeps a 44 px touch target', async ({ page }) => {
    await openAndSettle(page, '/');
    const header = page.locator('header').first();
    for (const button of await header.getByRole('button').all()) {
      const box = await button.boundingBox();
      expect(box, await button.getAttribute('aria-label')).not.toBeNull();
      expect(Math.round(box!.height)).toBeGreaterThanOrEqual(44);
      expect(Math.round(box!.width)).toBeGreaterThanOrEqual(44);
    }
  });
});
