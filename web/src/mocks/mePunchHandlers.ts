import { http, HttpResponse, type RequestHandler } from 'msw';
import type {
  MyPunchReminders,
  NearestPunchPlace,
  PunchReminderMutes,
  PunchStatus,
  SelfPunch,
  SelfPunchInput,
  SelfPunchRefusalCode,
} from '@/modules/me/punch/punchModel';

/**
 * `/v1/me/punch-status`, `POST /v1/me/punches` and the notice acknowledgement (T-0242 S2) for tests and
 * `vite --mode mock`. A simplified server: fence = great-circle distance to each allowed place, the accuracy
 * gate, the five modes, the notice version, per-employee idempotency (same key + same body → the first
 * answer; another body → IDEMPOTENCY_KEY_REUSED). Synthetic places and coordinates only.
 * `seen` keeps what reached the server (keys, bodies) so tests can check what was sent.
 */
export interface MePunchDb {
  status: PunchStatus;
  maxAccuracyM: number;
  /** The next punch answers this instead (tests): a refusal code, 429, 500 or a dropped connection. */
  next: SelfPunchRefusalCode | 429 | 500 | 'drop' | null;
  /** Idempotency key → the body and the punch first stored with it. */
  keys: Map<string, { body: string; punch: SelfPunch }>;
  seen: Array<{ url: string; key: string | null; body: unknown }>;
  acks: Array<{ version: string; channel: string }>;
  seq: number;
  /** `/v1/me/punch-reminders` (T-0265): the company's minutes and his own mutes. */
  reminders: MyPunchReminders;
}

export const MOCK_PLACE_ID = '5a000000-0000-4000-8000-000000000001';
/** A synthetic fence (not a real site). */
export const MOCK_PLACE = { latitude: 24.5, longitude: 46.5, radius_m: 150 };

export function createMePunchDb(overrides: Partial<PunchStatus> = {}): MePunchDb {
  const status: PunchStatus = {
    enabled: true,
    policy: { name: 'سياسة المكتب (مثال)', mode: 'ANYWHERE', channels: ['WEB'] },
    session_channel: 'WEB',
    next_direction: 'IN',
    today: [],
    allowed_locations: [
      {
        id: MOCK_PLACE_ID,
        name_ar: 'المكتب الرئيسي (مثال)',
        name_en: 'Main office (sample)',
        side: 'BOTH',
        latitude: String(MOCK_PLACE.latitude),
        longitude: String(MOCK_PLACE.longitude),
        radius_m: MOCK_PLACE.radius_m,
      },
    ],
    notice: {
      acknowledged: false,
      version: 'v-mock-1',
      retention_days: 180,
      keeps_outside_position: true,
      company_name_ar: 'شركة المثال',
      company_name_en: 'Sample Co',
      privacy_contact: 'privacy@example.test',
      dpo_contact: null,
    },
    ...overrides,
  };
  return { status, maxAccuracyM: 100, next: null, keys: new Map(), seen: [], acks: [], seq: 0, reminders: { before_start_minutes: 15, before_late_minutes: 5, before_end_minutes: 10, after_end_minutes: 20, muted: { before_start: false, before_end: false } } };
}

/** Metres between two points (haversine; mock only — the server uses the `geo` crate). */
function metresBetween(aLat: number, aLng: number, bLat: number, bLng: number): number {
  const rad = (d: number) => (d * Math.PI) / 180;
  const dLat = rad(bLat - aLat);
  const dLng = rad(bLng - aLng);
  const h = Math.sin(dLat / 2) ** 2 + Math.cos(rad(aLat)) * Math.cos(rad(bLat)) * Math.sin(dLng / 2) ** 2;
  return Math.round(2 * 6_371_000 * Math.asin(Math.sqrt(h)));
}

const refuse = (code: SelfPunchRefusalCode, nearest: NearestPunchPlace | null = null) =>
  HttpResponse.json({ code, message: code, nearest }, { status: 422 });

function errorBody(status: number, code: string, details: Array<{ field: string; code: string }> = []) {
  return HttpResponse.json({ error: { code, message: code, request_id: null, details } }, { status });
}

export function createMePunchHandlers(db: MePunchDb): RequestHandler[] {
  return [
    http.get('*/v1/me/punch-status', () => HttpResponse.json(db.status)),
    http.get('*/v1/me/punch-reminders', () => HttpResponse.json(db.reminders)),
    http.put('*/v1/me/punch-reminders', async ({ request }) => {
      const { before_start, before_end, ...unknown } = (await request.json()) as PunchReminderMutes;
      if (typeof before_start !== 'boolean' || typeof before_end !== 'boolean' || Object.keys(unknown).length > 0) return errorBody(400, 'VALIDATION_FAILED');
      db.reminders = { ...db.reminders, muted: { before_start, before_end } };
      return HttpResponse.json(db.reminders);
    }),
    http.post('*/v1/me/privacy-notices/:key/acknowledgements', async ({ request, params }) => {
      if (params.key !== 'time.self_punch') return errorBody(404, 'NOT_FOUND');
      const body = (await request.json()) as { version: string; channel: string };
      if (body.version !== db.status.notice.version) return errorBody(409, 'CONFLICT', [{ field: 'version', code: 'NOTICE_VERSION_CHANGED' }]);
      db.acks.push(body);
      db.status = { ...db.status, notice: { ...db.status.notice, acknowledged: true } };
      return HttpResponse.json(db.status.notice, { status: 201 });
    }),
    http.post('*/v1/me/punches', async ({ request }) => {
      const key = request.headers.get('Idempotency-Key');
      const text = await request.text();
      const body = JSON.parse(text) as SelfPunchInput;
      db.seen.push({ url: request.url, key, body });
      if (!key || !/^[0-9a-f-]{36}$/i.test(key)) return errorBody(400, 'VALIDATION_FAILED', [{ field: 'idempotency_key', code: 'REQUIRED' }]);
      const replay = db.keys.get(key);
      if (replay) return replay.body === text ? HttpResponse.json({ punch: replay.punch }, { status: 201 }) : refuse('IDEMPOTENCY_KEY_REUSED');
      const forced = db.next;
      db.next = null;
      if (forced === 'drop') return HttpResponse.error();
      if (forced === 429) return errorBody(429, 'RATE_LIMITED');
      if (forced === 500) return errorBody(500, 'INTERNAL');
      if (forced) return refuse(forced, forced === 'OUTSIDE_FENCE' ? nearestOf(db, null) : null);
      const { status } = db;
      if (!status.enabled) return refuse('SELF_PUNCH_OFF');
      if (status.policy.mode === 'BLOCKED') return refuse('SELF_PUNCH_BLOCKED');
      if (body.channel !== status.session_channel || !status.policy.channels.includes(body.channel)) return refuse('CHANNEL_NOT_ALLOWED');
      if (!status.notice.acknowledged) return refuse('PRIVACY_NOTICE_REQUIRED');
      const position = body.position;
      if (!position) return refuse('POSITION_REQUIRED');
      const lat = Number(position.latitude);
      const lng = Number(position.longitude);
      if (!Number.isFinite(lat) || !Number.isFinite(lng) || Math.abs(lat) > 90 || Math.abs(lng) > 180) return refuse('INVALID_POSITION');
      const restricted = status.policy.mode !== 'ANYWHERE';
      const lowAccuracy = position.accuracy_m > db.maxAccuracyM;
      if (lowAccuracy && restricted) return refuse('LOW_ACCURACY');
      const near = nearestOf(db, { lat, lng });
      const inside = !lowAccuracy && near !== null && near.distance_m <= placeRadius(db, near.id);
      if (!inside && restricted) return refuse(near ? 'OUTSIDE_FENCE' : 'NO_FENCED_LOCATION', near);
      db.seq += 1;
      const punch: SelfPunch = {
        id: `5b000000-0000-4000-8000-${db.seq.toString(16).padStart(12, '0')}`,
        punched_at: new Date().toISOString(),
        direction: body.direction,
        source: 'SELF_WEB',
        verdict: inside ? 'INSIDE' : 'OUTSIDE',
        location: inside && near ? { id: near.id, name_ar: near.name_ar, name_en: near.name_en } : null,
        distance_m: near ? near.distance_m : null,
        flags: [...(inside ? [] : (['OUTSIDE_FENCE'] as const)), ...(lowAccuracy ? (['LOW_ACCURACY'] as const) : [])],
      };
      db.keys.set(key, { body: text, punch });
      db.status = { ...status, next_direction: body.direction === 'IN' ? 'OUT' : 'IN', today: [...status.today, punch] };
      return HttpResponse.json({ punch }, { status: 201 });
    }),
  ];
}

function placeRadius(db: MePunchDb, id: string): number {
  return db.status.allowed_locations.find((place) => place.id === id)?.radius_m ?? 0;
}

/** The nearest allowed place by name and distance (never coordinates); `at` null = the first place, 3 km. */
function nearestOf(db: MePunchDb, at: { lat: number; lng: number } | null): NearestPunchPlace | null {
  let best: NearestPunchPlace | null = null;
  for (const place of db.status.allowed_locations) {
    const distance = at ? metresBetween(at.lat, at.lng, Number(place.latitude), Number(place.longitude)) : 3000;
    if (!best || distance < best.distance_m) best = { id: place.id, name_ar: place.name_ar, name_en: place.name_en, distance_m: distance };
  }
  return best;
}
