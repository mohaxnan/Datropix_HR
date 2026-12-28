import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { MOCK_PLACE, type MePunchDb, createMePunchDb, createMePunchHandlers } from '@/mocks/mePunchHandlers';
import { createMockApiClient } from '@/mocks/mockApiClient';
import { renderScreen } from '@/test/fakeApi';
import { PunchCard } from './PunchCard';
import { cardView, distanceWords, GEO_OPTIONS, punchFailureOf, reminderLines, toPositionInput } from './punchModel';

vi.setConfig({ testTimeout: 20_000 });

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
/** About 3.3 km north of the synthetic fence. */
const FAR = { latitude: MOCK_PLACE.latitude + 0.03, longitude: MOCK_PLACE.longitude, accuracy: 12 };
const INSIDE = { latitude: MOCK_PLACE.latitude, longitude: MOCK_PLACE.longitude, accuracy: 8 };

type Reading = { latitude: number; longitude: number; accuracy: number } | { error: 1 | 2 | 3 };

/** A fake `navigator.geolocation`: answers each call with the next reading; counts every call. */
function stubGeolocation(...readings: Reading[]) {
  const queue = [...readings];
  const getCurrentPosition = vi.fn<(ok: PositionCallback, fail?: PositionErrorCallback | null, options?: PositionOptions) => void>((ok, fail) => {
    const next = queue.shift() ?? readings[readings.length - 1]!;
    if ('error' in next) {
      fail?.({ code: next.error, message: 'x', PERMISSION_DENIED: 1, POSITION_UNAVAILABLE: 2, TIMEOUT: 3 } as GeolocationPositionError);
      return;
    }
    ok({ coords: { ...next, altitude: null, altitudeAccuracy: null, heading: null, speed: null }, timestamp: Date.now() } as GeolocationPosition);
  });
  const watchPosition = vi.fn();
  Object.defineProperty(navigator, 'geolocation', { value: { getCurrentPosition, watchPosition, clearWatch: vi.fn() }, configurable: true });
  return { getCurrentPosition, watchPosition };
}

function setup(db: MePunchDb = createMePunchDb(), locale: 'ar' | 'en' = 'ar') {
  const client = createMockApiClient(createMePunchHandlers(db));
  const view = renderScreen(<PunchCard />, { client, locale });
  return { ...view, db };
}

/** Every value kept in the browser's storages, as one text. */
function storedText(): string {
  const all: string[] = [];
  for (const store of [localStorage, sessionStorage]) {
    for (let i = 0; i < store.length; i += 1) {
      const key = store.key(i)!;
      all.push(key, store.getItem(key) ?? '');
    }
  }
  return all.join('\n');
}

beforeEach(() => {
  localStorage.clear();
  sessionStorage.clear();
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe('punch card — when it shows', () => {
  it('shows no card when the company has self-punch off, without the right, or with no employee', async () => {
    const off = setup(createMePunchDb({ enabled: false }));
    await waitFor(() => expect(screen.queryByRole('region', { name: 'تسجيل الحضور' })).toBeNull());
    off.unmount();
    for (const [status, code] of [
      [403, 'FORBIDDEN'],
      [404, 'NOT_FOUND'],
    ] as const) {
      const client = createMockApiClient([
        http.get('*/v1/me/punch-status', () => HttpResponse.json({ error: { code, message: 'x', request_id: null, details: [] } }, { status })),
      ]);
      const view = renderScreen(<PunchCard />, { client });
      await waitFor(() => expect(screen.queryByRole('region', { name: 'تسجيل الحضور' })).toBeNull());
      view.unmount();
    }
  });

  it('says why there is no button when the rule blocks him or allows the phone only', async () => {
    const blocked = setup(createMePunchDb({ policy: { name: 'الافتراضية', mode: 'BLOCKED', channels: ['MOBILE'] } }));
    const card = await screen.findByRole('region', { name: 'تسجيل الحضور' });
    expect(within(card).getByText(/التسجيل بنفسك غير متاح لك/)).toBeInTheDocument();
    expect(within(card).queryByRole('button', { name: 'سجّل حضورك' })).toBeNull();
    blocked.unmount();
    setup(createMePunchDb({ policy: { name: 'الميدان', mode: 'ANYWHERE', channels: ['MOBILE'] } }));
    const phoneOnly = await screen.findByRole('region', { name: 'تسجيل الحضور' });
    expect(within(phoneOnly).getByText('سياستك تسمح بالتسجيل من تطبيق الجوال فقط، لا من المتصفح.')).toBeInTheDocument();
    expect(within(phoneOnly).queryByRole('button', { name: 'سجّل حضورك' })).toBeNull();
  });

  it('shows a load failure with a retry', async () => {
    const client = createMockApiClient([
      http.get('*/v1/me/punch-status', () => HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: null, details: [] } }, { status: 500 })),
    ]);
    renderScreen(<PunchCard />, { client });
    expect(await screen.findByText('تعذّر تحميل حالة التسجيل.')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'حاول مرة ثانية' })).toBeInTheDocument();
  });

  it('names the direction, the rule and the places by name only — never a coordinate', async () => {
    const geo = stubGeolocation(FAR);
    setup(createMePunchDb({ next_direction: 'OUT' }));
    const card = await screen.findByRole('region', { name: 'تسجيل الحضور' });
    expect(within(card).getByRole('button', { name: 'سجّل انصرافك' })).toBeInTheDocument();
    expect(within(card).getByRole('button', { name: 'نسيت تسجيل حضورك؟ سجّل حضور بدلاً من ذلك' })).toBeInTheDocument();
    expect(within(card).getByText('سياستك: سياسة المكتب (مثال) · من أي مكان')).toBeInTheDocument();
    expect(within(card).getByText('الأماكن المسموحة لك: المكتب الرئيسي (مثال)')).toBeInTheDocument();
    expect(card.textContent).not.toContain(String(MOCK_PLACE.latitude));
    expect(card.textContent).not.toContain(String(MOCK_PLACE.longitude));
    // Opening the page reads no position (W2-2).
    expect(geo.getCurrentPosition).not.toHaveBeenCalled();
    expect(geo.watchPosition).not.toHaveBeenCalled();
  });
});

describe('punch card — the privacy notice (a notice, not consent)', () => {
  it('shows every line with the company values before the first punch, and reads no position before «اطلعت»', async () => {
    const geo = stubGeolocation(FAR);
    const db = createMePunchDb();
    db.status.notice = { ...db.status.notice, retention_days: 30, dpo_contact: 'dpo@example.test' };
    const { user } = setup(db);
    await user.click(await screen.findByRole('button', { name: 'سجّل حضورك' }));
    const dialog = await screen.findByRole('dialog', { name: 'قبل أول تسجيل حضور: كيف نستخدم موقعك' });
    expect(within(dialog).getByText('الجهة المسؤولة عن بياناتك: شركة المثال')).toBeInTheDocument();
    expect(within(dialog).getByText(/نقرأ موقعك مرة واحدة فقط/)).toBeInTheDocument();
    expect(within(dialog).getByText(/مصلحة مشروعة لصاحب العمل/)).toBeInTheDocument();
    expect(within(dialog).getByText(/لمدة 30 يوماً ثم تُحذف/)).toBeInTheDocument();
    expect(within(dialog).getByText(/موظفو الموارد البشرية المخوّلون في شركة المثال فقط/)).toBeInTheDocument();
    expect(within(dialog).getByText(/الموقع شرط لتسجيل الحضور بنفسك/)).toBeInTheDocument();
    expect(within(dialog).getByText('privacy@example.test')).toBeInTheDocument();
    expect(within(dialog).getByText('dpo@example.test')).toBeInTheDocument();
    expect(dialog.textContent).not.toMatch(/أوافق|موافقة|موثّق|سحب/);
    expect(within(dialog).getByRole('button', { name: 'اطلعت' })).toBeInTheDocument();
    expect(geo.getCurrentPosition).not.toHaveBeenCalled();
    expect(db.seen).toHaveLength(0);
  });

  it('«ليس الآن»: no punch, no position read, one line under the button', async () => {
    const geo = stubGeolocation(FAR);
    const { user, db } = setup();
    await user.click(await screen.findByRole('button', { name: 'سجّل حضورك' }));
    const dialog = await screen.findByRole('dialog');
    // The footer button (the × carries the same name: Esc and × = «ليس الآن»).
    await user.click(within(dialog).getAllByRole('button', { name: 'ليس الآن' })[0]!);
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(screen.getByText('لازم تطّلع على إشعار الخصوصية قبل أول تسجيل.')).toBeInTheDocument();
    expect(geo.getCurrentPosition).not.toHaveBeenCalled();
    expect(db.seen).toHaveLength(0);
    expect(db.acks).toHaveLength(0);
  });

  it('says "none kept" when the rule keeps no coordinates, hides the DPO line when unset, and has a contact fallback', async () => {
    stubGeolocation(FAR);
    const db = createMePunchDb();
    db.status.notice = { ...db.status.notice, acknowledged: true, keeps_outside_position: false, privacy_contact: null, dpo_contact: null };
    const { user } = setup(db);
    // Reopened from the link: the same lines, «إغلاق» only.
    await user.click(await screen.findByRole('button', { name: 'كيف نستخدم موقعك' }));
    const dialog = await screen.findByRole('dialog');
    expect(within(dialog).getByText(/ما نحفظ إحداثيات أبداً/)).toBeInTheDocument();
    expect(within(dialog).queryByText(/لمدة/)).toBeNull();
    expect(within(dialog).queryByText(/مسؤول حماية البيانات/)).toBeNull();
    expect(within(dialog).getByText('الموارد البشرية في شركة المثال')).toBeInTheDocument();
    expect(within(dialog).queryByRole('button', { name: 'اطلعت' })).toBeNull();
    expect(within(dialog).getAllByRole('button', { name: 'إغلاق' }).length).toBeGreaterThan(0);
  });

  it('a notice changed meanwhile (409): says so and keeps the button', async () => {
    stubGeolocation(FAR);
    const db = createMePunchDb();
    const { user } = setup(db);
    await user.click(await screen.findByRole('button', { name: 'سجّل حضورك' }));
    db.status.notice = { ...db.status.notice, version: 'v-mock-2' };
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'اطلعت' }));
    expect(await screen.findByText('تغيّر نص الإشعار قبل لحظات. اقرأه من جديد.')).toBeInTheDocument();
    expect(db.seen).toHaveLength(0);
    // The text reloaded: the next «اطلعت» sends the new version.
    await user.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'اطلعت' }));
    await waitFor(() => expect(db.acks).toEqual([{ version: 'v-mock-2', channel: 'WEB' }]));
  });
});

describe('punch card — the punch', () => {
  it('after «اطلعت» the same tap goes on: one position read, the POST carries it in the body only, nothing stored', async () => {
    const geo = stubGeolocation(FAR);
    const { user, db } = setup();
    await user.click(await screen.findByRole('button', { name: 'سجّل حضورك' }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'اطلعت' }));
    expect(await screen.findByText(/^تم تسجيل حضورك الساعة/)).toBeInTheDocument();
    expect(screen.getByText('سُجّلت بصمتك، وتظهر للموارد البشرية أنها خارج النطاق.')).toBeInTheDocument();
    expect(db.acks).toEqual([{ version: 'v-mock-1', channel: 'WEB' }]);

    expect(geo.getCurrentPosition).toHaveBeenCalledTimes(1);
    expect(geo.getCurrentPosition.mock.calls[0]![2]).toEqual(GEO_OPTIONS);
    expect(GEO_OPTIONS).toMatchObject({ maximumAge: 0, timeout: 15_000, enableHighAccuracy: true });
    expect(geo.watchPosition).not.toHaveBeenCalled();

    expect(db.seen).toHaveLength(1);
    const sent = db.seen[0]!;
    expect(sent.key).toMatch(UUID);
    const url = new URL(sent.url);
    expect(url.pathname).toBe('/v1/me/punches');
    expect(url.search).toBe('');
    expect(sent.body).toMatchObject({ direction: 'IN', channel: 'WEB', position: { latitude: FAR.latitude.toFixed(6), accuracy_m: 12 } });
    expect(storedText()).not.toContain(FAR.latitude.toFixed(4));

    // Today's list: the punch with its verdict as text (never "verified").
    const today = screen.getByRole('list', { name: 'بصمات اليوم' });
    expect(within(today).getByText(/خارج النطاق/)).toBeInTheDocument();
    expect(within(today).getByText('من المتصفح')).toBeInTheDocument();
    expect(today.textContent).not.toMatch(/موثّق|تم التحقق/);
    // The server proposes the next direction.
    expect(await screen.findByRole('button', { name: 'سجّل انصرافك' })).toBeInTheDocument();
  });

  it('inside the fence: the chip names the place', async () => {
    stubGeolocation(INSIDE);
    const db = createMePunchDb({ policy: { name: null, mode: 'ANY_COMPANY_LOCATION', channels: ['WEB'] } });
    db.status.notice = { ...db.status.notice, acknowledged: true };
    const { user } = setup(db);
    expect(await screen.findByText('سياستك: من داخل نطاق أي موقع للشركة')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'سجّل حضورك' }));
    const today = await screen.findByRole('list', { name: 'بصمات اليوم' });
    expect(within(today).getByText('داخل نطاق المكتب الرئيسي (مثال)')).toBeInTheDocument();
  });

  it('browser said no: nothing is sent, the sentence says how to allow it', async () => {
    stubGeolocation({ error: 1 });
    const db = createMePunchDb();
    db.status.notice = { ...db.status.notice, acknowledged: true };
    const { user } = setup(db);
    await user.click(await screen.findByRole('button', { name: 'سجّل حضورك' }));
    expect(await screen.findByText(/المتصفح ما سمح بقراءة موقعك، فما أُرسل شيء/)).toBeInTheDocument();
    expect(db.seen).toHaveLength(0);
  });

  it('a browser without geolocation: says so and sends nothing', async () => {
    Object.defineProperty(navigator, 'geolocation', { value: undefined, configurable: true });
    const db = createMePunchDb();
    db.status.notice = { ...db.status.notice, acknowledged: true };
    const { user } = setup(db);
    await user.click(await screen.findByRole('button', { name: 'سجّل حضورك' }));
    expect(await screen.findByText(/متصفحك ما يدعم قراءة الموقع/)).toBeInTheDocument();
    expect(db.seen).toHaveLength(0);
  });

  it('outside the fence in a restricted rule: nearest place by name and distance, a correction link, never stuck', async () => {
    stubGeolocation(FAR);
    const db = createMePunchDb({ policy: { name: 'المكتب', mode: 'ANY_COMPANY_LOCATION', channels: ['WEB'] } });
    db.status.notice = { ...db.status.notice, acknowledged: true };
    const { user } = setup(db);
    await user.click(await screen.findByRole('button', { name: 'سجّل حضورك' }));
    const alert = await screen.findByText(/أنت خارج نطاق الأماكن المسموحة لك. أقرب مكان: المكتب الرئيسي \(مثال\) على بُعد 3\.\d كم/);
    const box = alert.closest('div')!;
    expect(within(box).getByRole('link', { name: 'اطلب تصحيح بصمة' })).toHaveAttribute('href', '/time/attendance');
    expect(within(box).getByRole('button', { name: 'حاول مرة ثانية' })).toBeInTheDocument();
    expect(db.status.today).toHaveLength(0);
  });

  it('a lost answer: «حاول مرة ثانية» resends the same tap with the same key; a new tap gets a new key', async () => {
    stubGeolocation(FAR);
    const db = createMePunchDb();
    db.status.notice = { ...db.status.notice, acknowledged: true };
    db.next = 'drop';
    const { user } = setup(db);
    await user.click(await screen.findByRole('button', { name: 'سجّل حضورك' }));
    expect(await screen.findByText(/لن تُسجَّل البصمة مرتين/)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'حاول مرة ثانية' }));
    expect(await screen.findByText(/^تم تسجيل حضورك الساعة/)).toBeInTheDocument();
    expect(db.seen).toHaveLength(2);
    expect(db.seen[1]!.key).toBe(db.seen[0]!.key);
    expect(db.seen[1]!.body).toEqual(db.seen[0]!.body);
    await user.click(await screen.findByRole('button', { name: 'سجّل انصرافك' }));
    await waitFor(() => expect(db.seen).toHaveLength(3));
    expect(db.seen[2]!.key).not.toBe(db.seen[0]!.key);
  });

  it('every refusal code reads as a sentence; stop codes remove the button; the notice code reopens the notice', async () => {
    stubGeolocation(FAR);
    const db = createMePunchDb();
    db.status.notice = { ...db.status.notice, acknowledged: true };
    db.next = 'LOW_ACCURACY';
    const { user } = setup(db);
    await user.click(await screen.findByRole('button', { name: 'سجّل حضورك' }));
    expect(await screen.findByText(/دقة موقعك ضعيفة الآن/)).toBeInTheDocument();

    db.next = 'PRIVACY_NOTICE_REQUIRED';
    db.status.notice = { ...db.status.notice, acknowledged: false, version: 'v-mock-2' };
    await user.click(screen.getByRole('button', { name: 'سجّل حضورك' }));
    expect(await screen.findByRole('dialog', { name: 'تحدّث إشعار استخدام موقعك' })).toBeInTheDocument();
    await user.click(within(screen.getByRole('dialog')).getAllByRole('button', { name: 'ليس الآن' })[0]!);

    db.next = 'SELF_PUNCH_BLOCKED';
    db.status.notice = { ...db.status.notice, acknowledged: true };
    await user.click(screen.getByRole('button', { name: 'سجّل حضورك' }));
    // The card still holds the unread new version, so it asks first; «اطلعت» continues the same tap.
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'اطلعت' }));
    expect(await screen.findByText(/التسجيل بنفسك غير متاح لك/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'سجّل حضورك' })).toBeNull();
  });

  it('429: says wait a minute and rests the button', async () => {
    stubGeolocation(FAR);
    const db = createMePunchDb();
    db.status.notice = { ...db.status.notice, acknowledged: true };
    db.next = 429;
    const { user } = setup(db);
    await user.click(await screen.findByRole('button', { name: 'سجّل حضورك' }));
    expect(await screen.findByText('حاولت كثيراً خلال دقيقة. انتظر دقيقة ثم حاول.')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'سجّل حضورك' })).toHaveAttribute('aria-disabled', 'true');
  });

  it('reads in English too', async () => {
    stubGeolocation(FAR);
    setup(createMePunchDb(), 'en');
    const card = await screen.findByRole('region', { name: 'Check in / out' });
    expect(within(card).getByRole('button', { name: 'Check in' })).toBeInTheDocument();
    expect(within(card).getByText('Your rule: سياسة المكتب (مثال) · from anywhere')).toBeInTheDocument();
  });
});

describe('punch model', () => {
  it('decides the card view from the status', () => {
    const base = createMePunchDb().status;
    expect(cardView(base)).toBe('allowed');
    expect(cardView({ ...base, enabled: false })).toBe('hidden');
    expect(cardView({ ...base, policy: { ...base.policy, mode: 'BLOCKED' } })).toBe('blocked');
    expect(cardView({ ...base, session_channel: 'MOBILE' })).toBe('webNotAllowed');
    expect(cardView({ ...base, policy: { ...base.policy, channels: ['MOBILE'] } })).toBe('webNotAllowed');
  });

  it('turns a reading into the body position: text degrees, whole metres rounded up, no mocked flag', () => {
    const body = toPositionInput({
      coords: { latitude: 24.1234567, longitude: 46.7654321, accuracy: 0.4 } as GeolocationCoordinates,
      timestamp: Date.UTC(2026, 11, 25, 5, 0, 0),
    });
    expect(body).toEqual({ latitude: '24.123457', longitude: '46.765432', accuracy_m: 1, captured_at: '2026-12-25T05:00:00.000Z' });
    expect(toPositionInput({ coords: { latitude: 0, longitude: 0, accuracy: 12.2 } as GeolocationCoordinates, timestamp: 0 }).accuracy_m).toBe(13);
  });

  it('reads every failed answer', () => {
    expect(punchFailureOf(422, { code: 'OUTSIDE_FENCE', message: 'x', nearest: { id: 'a', name_ar: 'أ', name_en: 'A', distance_m: 40 } })).toEqual({
      kind: 'refused',
      code: 'OUTSIDE_FENCE',
      nearest: { id: 'a', name_ar: 'أ', name_en: 'A', distance_m: 40 },
    });
    expect(punchFailureOf(422, { error: { code: 'INVALID_POSITION' } })).toEqual({ kind: 'refused', code: 'INVALID_POSITION', nearest: null });
    expect(punchFailureOf(429, null)).toEqual({ kind: 'rateLimited' });
    expect(punchFailureOf(503, null)).toEqual({ kind: 'network' });
    expect(punchFailureOf(0, null)).toEqual({ kind: 'network' });
    expect(punchFailureOf(400, { error: { code: 'VALIDATION_FAILED' } })).toEqual({ kind: 'unknown' });
  });

  it('says distances in metres under 1 km, else km with one decimal', () => {
    expect(distanceWords(40)).toEqual({ key: 'punch.unit.metres', n: '40', count: 40 });
    expect(distanceWords(999.6)).toEqual({ key: 'punch.unit.km', n: '1.0' });
    expect(distanceWords(2430)).toEqual({ key: 'punch.unit.km', n: '2.4' });
  });
});

describe('punch card — his own reminders (T-0265)', () => {
  const NAME = 'تذكيرات الحضور والانصراف';
  const START = 'قبل بداية دوامك بـ15 دقيقة، إن لم تسجّل حضورك';
  const END = 'قبل نهاية دوامك بـ10 دقائق';

  it('leaves out what the company switched off, and only two can be muted', () => {
    const muted = { before_start: true, before_end: false };
    expect(reminderLines({ before_start_minutes: 15, before_late_minutes: 5, before_end_minutes: null, after_end_minutes: 20, muted })).toEqual([
      { key: 'before_start', mutable: true, on: false, minutes: 15 },
      { key: 'before_late', mutable: false, minutes: 5 },
      { key: 'after_end', mutable: false, minutes: 20 },
    ]);
    expect(reminderLines({ before_start_minutes: null, before_late_minutes: null, before_end_minutes: null, after_end_minutes: null, muted })).toEqual([]);
  });

  it('gives a switch for the two, says the other two cannot be switched off, and saves one without touching the other', async () => {
    const { db, user } = setup();
    const section = await screen.findByRole('region', { name: NAME });
    expect(within(section).getAllByRole('switch')).toHaveLength(2);
    const locked = within(section).getAllByRole('listitem').filter((item) => item.textContent?.includes('تحدّده الشركة ولا يمكنك إيقافه.'));
    expect(locked.map((item) => item.textContent)).toEqual([
      expect.stringContaining('قبل انتهاء مهلة السماح للتأخير بـ5 دقائق'),
      expect.stringContaining('بعد نهاية دوامك بـ20 دقيقة، إن لم تسجّل انصرافك'),
    ]);
    const start = within(section).getByRole('switch', { name: START });
    expect(start).toBeChecked();
    await user.click(start);
    expect(await within(section).findByText('أُوقف التذكير.')).toBeInTheDocument();
    expect(start).not.toBeChecked();
    expect(start).toHaveFocus();
    expect(db.reminders.muted).toEqual({ before_start: true, before_end: false });
    await user.click(within(section).getByRole('switch', { name: END }));
    await waitFor(() => expect(db.reminders.muted).toEqual({ before_start: true, before_end: true }));
    await user.click(start);
    expect(await within(section).findByText('شُغّل التذكير.')).toBeInTheDocument();
    expect(db.reminders.muted).toEqual({ before_start: false, before_end: true });
  });

  it('puts the switch back and says so when the save fails (English)', async () => {
    const db = createMePunchDb();
    const client = createMockApiClient([
      http.put('*/v1/me/punch-reminders', () => HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: null, details: [] } }, { status: 500 })),
      ...createMePunchHandlers(db),
    ]);
    const { user } = renderScreen(<PunchCard />, { client, locale: 'en' });
    const end = await screen.findByRole('switch', { name: '10 minutes before your shift ends' });
    await user.click(end);
    expect(await screen.findByText('Your choice was not saved and the reminder stays as it was. Try again.')).toBeInTheDocument();
    expect(end).toBeChecked();
    expect(screen.getAllByText('Set by the company; you cannot switch it off.')).toHaveLength(2);
  });

  it('shows nothing when the company sends none, or when he may not check in himself; a load failure has a retry', async () => {
    const none = createMePunchDb();
    none.reminders = { before_start_minutes: null, before_late_minutes: null, before_end_minutes: null, after_end_minutes: null, muted: { before_start: true, before_end: false } };
    const calls: string[] = [];
    const spy = (db: MePunchDb) =>
      createMockApiClient([
        http.get('*/v1/me/punch-reminders', () => {
          calls.push('read');
          return undefined;
        }),
        ...createMePunchHandlers(db),
      ]);
    const off = renderScreen(<PunchCard />, { client: spy(none) });
    await screen.findByRole('button', { name: 'سجّل حضورك' });
    await waitFor(() => expect(calls).toHaveLength(1));
    expect(screen.queryByText(NAME)).toBeNull();
    off.unmount();
    const blocked = renderScreen(<PunchCard />, { client: spy(createMePunchDb({ policy: { name: 'x', mode: 'BLOCKED', channels: ['WEB'] } })) });
    await screen.findByText(/التسجيل بنفسك غير متاح لك/);
    expect(screen.queryByText(NAME)).toBeNull();
    expect(calls).toHaveLength(1);
    blocked.unmount();

    let failing = true;
    const client = createMockApiClient([
      http.get('*/v1/me/punch-reminders', () => (failing ? HttpResponse.json({ error: { code: 'INTERNAL', message: 'x', request_id: null, details: [] } }, { status: 500 }) : undefined)),
      ...createMePunchHandlers(createMePunchDb()),
    ]);
    const { user } = renderScreen(<PunchCard />, { client });
    expect(await screen.findByText('تعذّر تحميل تذكيراتك.')).toBeInTheDocument();
    failing = false;
    await user.click(screen.getByRole('button', { name: 'حاول مرة ثانية' }));
    expect(await screen.findByRole('region', { name: NAME })).toBeInTheDocument();
  });
});
