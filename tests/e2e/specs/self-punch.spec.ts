import type { BrowserContext, Page, Request, Route } from '@playwright/test';
import { expect, test } from '../fixtures/session';

// T-0242 W2: the employee's own check-in / check-out card on «صفحتي» (`/me`), in a real browser.
// Browser-level proof of security W2-1 (the position travels in the POST body only: never a URL, a header or
// storage) and W2-2 (one reading, only after the tap and after «اطلعت»; never a watch).
//
// Why the plain dev server + `page.route` and not MOCK mode: the demo client answers inside the page (MSW as
// the client's fetch), so its punch database cannot be told to refuse or to lose an answer, and the request
// never reaches the network where its URL and headers could be checked. Here every `/v1/**` call of the page
// is answered by this file (synthetic data only, no real place, person or company), so each case is decided
// by the test and the request is seen exactly as the browser sends it. The geolocation is Playwright's mocked
// one; an init script counts `getCurrentPosition` / `watchPosition` calls.

const LOCALE_STORAGE_KEY = 'datropix.locale';
/** Synthetic coordinates (not a real site); distinctive digits so a leak anywhere is found by text search. */
const GEO = { latitude: 24.713579, longitude: 46.675291, accuracy: 18 };
const LAT_TEXT = '24.713579';
const LNG_TEXT = '46.675291';
const LEAK_PATTERNS = ['24.7135', '46.6752'];

const PLACE = {
  id: '5a000000-0000-4000-8000-000000000001',
  name_ar: 'المكتب الرئيسي (مثال)',
  name_en: 'Main office (sample)',
};

/** Today in Saudi time, so the home page shows no "data is from another day" notice. */
function saudiToday(): string {
  return new Date(Date.now() + 3 * 60 * 60 * 1000).toISOString().slice(0, 10);
}

function summary() {
  return {
    employee_id: '22222222-2222-4222-8222-222222222222',
    employee_code: 'E-0001',
    full_name_ar: 'موظف تجريبي',
    full_name_en: 'Sample Employee',
    as_of: saudiToday(),
    leave_balances: null,
    attendance_today: null,
    pending_requests: null,
    custody_open: null,
    custody_unacknowledged: null,
    open_violations: null,
    latest_payslip: null,
    recent_letters: null,
  };
}

type PunchStatus = ReturnType<typeof punchStatus>;

/** `GET /v1/me/punch-status` (contract `PunchStatus`): policy ANYWHERE + WEB, notice not yet read. */
function punchStatus(overrides: Record<string, unknown> = {}) {
  return {
    enabled: true,
    policy: { name: 'سياسة المكتب (مثال)', mode: 'ANYWHERE', channels: ['WEB'] },
    session_channel: 'WEB',
    next_direction: 'IN',
    today: [] as unknown[],
    allowed_locations: [
      { ...PLACE, side: 'BOTH', latitude: '24.500000', longitude: '46.500000', radius_m: 150 },
    ],
    notice: {
      acknowledged: false,
      version: 'v-e2e-1',
      retention_days: 180,
      keeps_outside_position: true,
      company_name_ar: 'شركة المثال',
      company_name_en: 'Sample Co',
      privacy_contact: 'privacy@example.test',
      dpo_contact: null,
    },
    ...overrides,
  };
}

interface SeenPunch {
  url: string;
  key: string | null;
  headers: Record<string, string>;
  body: string;
}

/** What the punch answers next: a 201, a refusal, or a dropped connection (the answer is lost). */
type NextAnswer = 'ok' | 'drop' | { refuse: string; nearest?: unknown };

interface FakeApi {
  status: PunchStatus | { fail: number };
  next: NextAnswer[];
  punches: SeenPunch[];
  acks: unknown[];
  /** Every request of the page, for the "no coordinate in a URL or header" check. */
  requests: Request[];
}

function json(route: Route, status: number, body: unknown) {
  return route.fulfill({ status, contentType: 'application/json', body: JSON.stringify(body) });
}

function apiError(route: Route, status: number, code: string) {
  return json(route, status, { error: { code, message: code, request_id: null, details: [] } });
}

/** Answers every `/v1/**` call of the page; the signed-in session stays with fixtures/session.ts. */
async function fakeApi(page: Page, status: FakeApi['status'] = punchStatus()): Promise<FakeApi> {
  const api: FakeApi = { status, next: [], punches: [], acks: [], requests: [] };
  page.on('request', (request) => api.requests.push(request));
  // Registered first = checked last: anything this file does not name is "not found" (no real API in e2e).
  await page.route('**/v1/**', (route) =>
    route.request().url().includes('/v1/auth/session') ? route.fallback() : apiError(route, 404, 'NOT_FOUND'),
  );
  await page.route('**/v1/me/summary', (route) => json(route, 200, summary()));
  await page.route('**/v1/me/punch-status', (route) => {
    if ('fail' in api.status) return apiError(route, api.status.fail, api.status.fail === 403 ? 'FORBIDDEN' : 'NOT_FOUND');
    return json(route, 200, api.status);
  });
  await page.route('**/v1/me/privacy-notices/*/acknowledgements', async (route) => {
    const body = route.request().postDataJSON();
    api.acks.push(body);
    const current = api.status as PunchStatus;
    api.status = { ...current, notice: { ...current.notice, acknowledged: true } };
    return json(route, 201, api.status.notice);
  });
  await page.route('**/v1/me/punches*', async (route) => {
    const request = route.request();
    const headers = await request.allHeaders();
    api.punches.push({ url: request.url(), key: headers['idempotency-key'] ?? null, headers, body: request.postData() ?? '' });
    const next = api.next.shift() ?? 'ok';
    if (next === 'drop') return route.abort('connectionreset');
    if (typeof next === 'object') return json(route, 422, { code: next.refuse, message: next.refuse, nearest: next.nearest ?? null });
    const input = request.postDataJSON() as { direction: 'IN' | 'OUT' };
    const punch = {
      id: `5b000000-0000-4000-8000-${String(api.punches.length).padStart(12, '0')}`,
      punched_at: new Date().toISOString(),
      direction: input.direction,
      source: 'SELF_WEB',
      verdict: 'OUTSIDE',
      location: null,
      distance_m: 24_000,
      flags: ['OUTSIDE_FENCE'],
    };
    const current = api.status as PunchStatus;
    api.status = { ...current, next_direction: input.direction === 'IN' ? 'OUT' : 'IN', today: [...current.today, punch] };
    return json(route, 201, { punch });
  });
  return api;
}

/**
 * Counts `navigator.geolocation` calls (W2-2). With `deny`, the reading fails as a browser refusal (code 1)
 * without asking the real browser, so the "permission denied" path does not depend on headless prompt handling.
 */
async function countGeolocation(page: Page, { deny = false } = {}) {
  await page.addInitScript((denyAll) => {
    const counts = { get: 0, watch: 0 };
    (window as unknown as { __geo: typeof counts }).__geo = counts;
    const geo = navigator.geolocation;
    const realGet = geo.getCurrentPosition.bind(geo);
    const realWatch = geo.watchPosition.bind(geo);
    geo.getCurrentPosition = (success, error, options) => {
      counts.get += 1;
      if (denyAll) {
        error?.({ code: 1, message: 'denied', PERMISSION_DENIED: 1, POSITION_UNAVAILABLE: 2, TIMEOUT: 3 } as GeolocationPositionError);
        return;
      }
      realGet(success, error, options);
    };
    geo.watchPosition = (success, error, options) => {
      counts.watch += 1;
      return realWatch(success, error, options);
    };
  }, deny);
}

const geoCounts = (page: Page) => page.evaluate(() => (window as unknown as { __geo: { get: number; watch: number } }).__geo);

async function allowLocation(context: BrowserContext, baseURL: string | undefined) {
  await context.grantPermissions(['geolocation'], { origin: baseURL });
  await context.setGeolocation(GEO);
}

async function openMyPage(page: Page) {
  await page.goto('/me');
  await expect(page.locator('#main-content')).toBeVisible({ timeout: 15_000 });
}

const punchCard = (page: Page) => page.getByTestId('me-punch');

/** Every value kept by the page in local / session storage and IndexedDB, as one text. */
async function storedText(page: Page): Promise<string> {
  return page.evaluate(async () => {
    const parts: string[] = [];
    for (const store of [localStorage, sessionStorage]) {
      for (let i = 0; i < store.length; i += 1) {
        const key = store.key(i)!;
        parts.push(key, store.getItem(key) ?? '');
      }
    }
    const databases = typeof indexedDB.databases === 'function' ? await indexedDB.databases() : [];
    for (const { name } of databases) {
      if (!name) continue;
      const db = await new Promise<IDBDatabase>((resolve, reject) => {
        const open = indexedDB.open(name);
        open.onsuccess = () => resolve(open.result);
        open.onerror = () => reject(open.error);
      });
      for (const storeName of Array.from(db.objectStoreNames)) {
        const rows = await new Promise<unknown[]>((resolve, reject) => {
          const read = db.transaction(storeName, 'readonly').objectStore(storeName).getAll();
          read.onsuccess = () => resolve(read.result);
          read.onerror = () => reject(read.error);
        });
        parts.push(name, storeName, JSON.stringify(rows));
      }
      db.close();
    }
    return parts.join('\n');
  });
}

test.describe('self-punch card on «صفحتي» (T-0242 W2)', () => {
  test.describe('the card shows or hides', () => {
    test('shows with self-punch on: title, button, places by name only', async ({ page }) => {
      await fakeApi(page);
      await openMyPage(page);
      const card = punchCard(page);
      await expect(card.getByRole('heading', { name: 'تسجيل الحضور' })).toBeVisible();
      await expect(card.getByRole('button', { name: 'سجّل حضورك', exact: true })).toBeVisible();
      await expect(card).toContainText(PLACE.name_ar);
      // O1: places by name, never their coordinates.
      await expect(card).not.toContainText('24.500000');
    });

    test('hides when the company has self-punch off', async ({ page }) => {
      await fakeApi(page, punchStatus({ enabled: false }));
      await openMyPage(page);
      await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
      await expect(punchCard(page)).toHaveCount(0);
    });

    for (const fail of [403, 404]) {
      test(`hides when the status read answers ${fail} (no right / no employee)`, async ({ page }) => {
        await fakeApi(page, { fail });
        await openMyPage(page);
        await expect(page.getByRole('heading', { level: 1 })).toBeVisible();
        await expect(punchCard(page)).toHaveCount(0);
      });
    }
  });

  test.describe('the privacy notice and the single location read', () => {
    test('«ليس الآن»: no location read, no acknowledgement, no punch', async ({ page, context, baseURL }) => {
      await countGeolocation(page);
      await allowLocation(context, baseURL);
      const api = await fakeApi(page);
      await openMyPage(page);
      expect(await geoCounts(page)).toEqual({ get: 0, watch: 0 });

      await punchCard(page).getByRole('button', { name: 'سجّل حضورك', exact: true }).click();
      const dialog = page.getByRole('dialog');
      await expect(dialog.getByRole('heading', { name: 'قبل أول تسجيل حضور: كيف نستخدم موقعك' })).toBeVisible();
      expect(await geoCounts(page)).toEqual({ get: 0, watch: 0 });

      await dialog.getByRole('button', { name: 'ليس الآن', exact: true }).first().click();
      await expect(dialog).toHaveCount(0);
      await expect(punchCard(page)).toContainText('لازم تطّلع على إشعار الخصوصية قبل أول تسجيل.');
      expect(await geoCounts(page)).toEqual({ get: 0, watch: 0 });
      expect(api.acks).toEqual([]);
      expect(api.punches).toEqual([]);
    });

    test('«اطلعت» continues the same tap: exactly one read, no watch, the position in the POST body only', async ({
      page,
      context,
      baseURL,
    }) => {
      await countGeolocation(page);
      await allowLocation(context, baseURL);
      const api = await fakeApi(page);
      await openMyPage(page);

      await punchCard(page).getByRole('button', { name: 'سجّل حضورك', exact: true }).click();
      const dialog = page.getByRole('dialog');
      await expect(dialog).toBeVisible();
      expect(await geoCounts(page)).toEqual({ get: 0, watch: 0 });

      await dialog.getByRole('button', { name: 'اطلعت', exact: true }).click();
      // No second tap: the acknowledgement goes on to the reading and the punch (D7).
      await expect(punchCard(page)).toContainText('تم تسجيل حضورك الساعة');
      expect(await geoCounts(page)).toEqual({ get: 1, watch: 0 });
      expect(api.acks).toEqual([{ version: 'v-e2e-1', channel: 'WEB' }]);

      // The position: in the body, with the mocked reading's digits.
      expect(api.punches).toHaveLength(1);
      const [sent] = api.punches;
      const body = JSON.parse(sent!.body) as { direction: string; channel: string; position: Record<string, unknown> };
      expect(body.direction).toBe('IN');
      expect(body.channel).toBe('WEB');
      expect(body.position).toMatchObject({ latitude: LAT_TEXT, longitude: LNG_TEXT, accuracy_m: 18 });
      expect(sent!.key).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i);

      // ... and nowhere else: the punch URL has no query; no URL or header of any request carries it.
      expect(new URL(sent!.url).search).toBe('');
      for (const request of api.requests) {
        const outside = `${request.url()}\n${JSON.stringify(await request.allHeaders())}`;
        for (const pattern of LEAK_PATTERNS) expect(outside, request.url()).not.toContain(pattern);
        if (!request.url().includes('/v1/me/punches')) {
          for (const pattern of LEAK_PATTERNS) expect(request.postData() ?? '', request.url()).not.toContain(pattern);
        }
      }
      // Not in storage either (local, session, IndexedDB), and not on screen.
      const stored = await storedText(page);
      for (const pattern of LEAK_PATTERNS) expect(stored).not.toContain(pattern);
      for (const pattern of LEAK_PATTERNS) await expect(page.locator('body')).not.toContainText(pattern);
    });

    test('a browser refusal of the location: the sentence shows and nothing is sent', async ({ page }) => {
      await countGeolocation(page, { deny: true });
      const api = await fakeApi(page, punchStatus({ notice: { ...punchStatus().notice, acknowledged: true } }));
      await openMyPage(page);
      await punchCard(page).getByRole('button', { name: 'سجّل حضورك', exact: true }).click();
      await expect(punchCard(page).getByRole('alert')).toContainText('المتصفح ما سمح بقراءة موقعك، فما أُرسل شيء.');
      expect(await geoCounts(page)).toEqual({ get: 1, watch: 0 });
      expect(api.punches).toEqual([]);
    });
  });

  test.describe('refusals and lost answers', () => {
    test('OUTSIDE_FENCE: the nearest place by name and the punch-correction link', async ({ page, context, baseURL }) => {
      await countGeolocation(page);
      await allowLocation(context, baseURL);
      const api = await fakeApi(page, punchStatus({ notice: { ...punchStatus().notice, acknowledged: true } }));
      api.next.push({ refuse: 'OUTSIDE_FENCE', nearest: { ...PLACE, distance_m: 3_000 } });
      await openMyPage(page);

      await punchCard(page).getByRole('button', { name: 'سجّل حضورك', exact: true }).click();
      const alert = punchCard(page).getByRole('alert');
      await expect(alert).toContainText('أنت خارج نطاق الأماكن المسموحة لك.');
      await expect(alert).toContainText(PLACE.name_ar);
      const correction = alert.getByRole('link', { name: 'اطلب تصحيح بصمة' });
      await expect(correction).toBeVisible();
      await expect(correction).toHaveAttribute('href', /\/time\/attendance$/);
      expect(api.punches).toHaveLength(1);
    });

    test('a lost answer: «حاول مرة ثانية» resends the same tap with the same Idempotency-Key, no new reading', async ({
      page,
      context,
      baseURL,
    }) => {
      await countGeolocation(page);
      await allowLocation(context, baseURL);
      const api = await fakeApi(page, punchStatus({ notice: { ...punchStatus().notice, acknowledged: true } }));
      api.next.push('drop');
      await openMyPage(page);

      await punchCard(page).getByRole('button', { name: 'سجّل حضورك', exact: true }).click();
      const alert = punchCard(page).getByRole('alert');
      await expect(alert).toContainText('ما اكتمل التسجيل بسبب انقطاع.');
      expect(api.punches).toHaveLength(1);

      await alert.getByRole('button', { name: 'حاول مرة ثانية' }).click();
      await expect(punchCard(page)).toContainText('تم تسجيل حضورك الساعة');
      expect(api.punches).toHaveLength(2);
      const [lost, resent] = api.punches;
      expect(resent!.key).toBeTruthy();
      expect(resent!.key).toBe(lost!.key);
      expect(resent!.body).toBe(lost!.body);
      // The resend reuses the tap's reading: still one read, never a watch.
      expect(await geoCounts(page)).toEqual({ get: 1, watch: 0 });

      // A new tap is a new punch: a fresh key and a fresh reading.
      await punchCard(page).getByRole('button', { name: 'سجّل انصرافك', exact: true }).click();
      await expect(punchCard(page)).toContainText('تم تسجيل انصرافك الساعة');
      expect(api.punches).toHaveLength(3);
      expect(api.punches[2]!.key).not.toBe(lost!.key);
      expect(await geoCounts(page)).toEqual({ get: 2, watch: 0 });
    });
  });

  test.describe('language and direction', () => {
    test('Arabic, right-to-left (the default)', async ({ page }) => {
      await fakeApi(page);
      await openMyPage(page);
      await expect(page.locator('html')).toHaveAttribute('dir', 'rtl');
      await expect(page.locator('html')).toHaveAttribute('lang', 'ar');
      await expect(punchCard(page).getByRole('heading', { name: 'تسجيل الحضور' })).toBeVisible();
      await expect(punchCard(page)).toContainText('يطلب المتصفح إذن قراءة موقعك مرة واحدة عند الضغط.');
    });

    test('English, left-to-right: the card, the notice and «Not now»', async ({ page, context, baseURL }) => {
      await page.addInitScript((key) => window.localStorage.setItem(key, 'en'), LOCALE_STORAGE_KEY);
      await countGeolocation(page);
      await allowLocation(context, baseURL);
      const api = await fakeApi(page);
      await openMyPage(page);
      await expect(page.locator('html')).toHaveAttribute('dir', 'ltr');
      await expect(page.locator('html')).toHaveAttribute('lang', 'en');
      const card = punchCard(page);
      await expect(card.getByRole('heading', { name: 'Check in / out' })).toBeVisible();
      await expect(card).toContainText(PLACE.name_en);

      await card.getByRole('button', { name: 'Check in', exact: true }).click();
      const dialog = page.getByRole('dialog');
      await expect(dialog.getByRole('heading', { name: 'Before your first check-in: how we use your location' })).toBeVisible();
      await expect(dialog.getByRole('button', { name: 'I have read this', exact: true })).toBeVisible();
      await dialog.getByRole('button', { name: 'Not now', exact: true }).first().click();
      await expect(card).toContainText('You need to read the privacy notice before your first check-in.');
      expect(await geoCounts(page)).toEqual({ get: 0, watch: 0 });
      expect(api.punches).toEqual([]);
    });

    test('English: «I have read this» punches once and says so', async ({ page, context, baseURL }) => {
      await page.addInitScript((key) => window.localStorage.setItem(key, 'en'), LOCALE_STORAGE_KEY);
      await countGeolocation(page);
      await allowLocation(context, baseURL);
      const api = await fakeApi(page);
      await openMyPage(page);
      await punchCard(page).getByRole('button', { name: 'Check in', exact: true }).click();
      await page.getByRole('dialog').getByRole('button', { name: 'I have read this', exact: true }).click();
      await expect(punchCard(page)).toContainText('Checked in at');
      expect(await geoCounts(page)).toEqual({ get: 1, watch: 0 });
      expect(api.punches).toHaveLength(1);
    });
  });
});
