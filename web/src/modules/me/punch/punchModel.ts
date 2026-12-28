import type { Schemas } from '@datropix/api-client';

/**
 * The employee's own punch (T-0242 W2, spec ux/18 §2–§3): aliases of the generated contract types and the
 * pure rules of the punch card. Nothing here stores, logs or shows a coordinate: the position exists only
 * between the browser's answer and the POST body (security W2-1).
 */
export type MyPunchReminders = Schemas['MyPunchReminders'];
export type PunchReminderMutes = Schemas['PunchReminderMutes'];
export type PunchStatus = Schemas['PunchStatus'];
export type PunchNotice = Schemas['PunchNotice'];
export type PunchNoticeAckInput = Schemas['PunchNoticeAckInput'];
export type SelfPunch = Schemas['SelfPunch'];
export type SelfPunchInput = Schemas['SelfPunchInput'];
export type SelfPunchPositionInput = Schemas['SelfPunchPositionInput'];
export type SelfPunchRefused = Schemas['SelfPunchRefused'];
export type SelfPunchRefusalCode = Schemas['SelfPunchRefusalCode'];
export type NearestPunchPlace = Schemas['NearestPunchPlace'];
export type PunchDirection = Schemas['PunchDirection'];

/** What the card shows for a loaded status (spec ux/18 §2.1). `hidden` = no card at all. */
export type CardView = 'hidden' | 'blocked' | 'webNotAllowed' | 'allowed';

export function cardView(status: PunchStatus): CardView {
  if (!status.enabled) return 'hidden';
  if (status.policy.mode === 'BLOCKED') return 'blocked';
  // The web never offers MOBILE: the server decides the channel from the session (card §1, F1).
  if (status.session_channel !== 'WEB' || !status.policy.channels.includes('WEB')) return 'webNotAllowed';
  return 'allowed';
}

/** A failed status read that means "no card": no right (403) or no employee behind the account (404). */
export function hidesCard(failure: { kind: string; code: string }): boolean {
  return failure.kind === 'denied' || failure.code === 'NOT_FOUND';
}

export const otherDirection = (direction: PunchDirection): PunchDirection => (direction === 'IN' ? 'OUT' : 'IN');

/** `navigator.geolocation` options (card W2-2): one fresh reading, 15 s, never a cached one. */
export const GEO_OPTIONS: PositionOptions = { enableHighAccuracy: true, timeout: 15_000, maximumAge: 0 };

export type GeoFailure = 'PERMISSION_DENIED' | 'POSITION_UNAVAILABLE' | 'TIMEOUT' | 'UNSUPPORTED';

/** The browser's error code (1 / 2 / 3) → our sentence key. */
export function geoFailureOf(code: number): GeoFailure {
  if (code === 1) return 'PERMISSION_DENIED';
  if (code === 3) return 'TIMEOUT';
  return 'POSITION_UNAVAILABLE';
}

/**
 * The browser's reading → the POST body's position. Degrees as text (the contract keeps them out of
 * floating-point JSON numbers), accuracy in whole metres rounded up (at least 1). `mocked` is left out:
 * a browser gives no such signal (card §3).
 */
export function toPositionInput(position: Pick<GeolocationPosition, 'coords' | 'timestamp'>): SelfPunchPositionInput {
  const { latitude, longitude, accuracy } = position.coords;
  return {
    latitude: latitude.toFixed(6),
    longitude: longitude.toFixed(6),
    accuracy_m: Math.max(1, Math.ceil(Number.isFinite(accuracy) ? accuracy : 1)),
    captured_at: new Date(position.timestamp).toISOString(),
  };
}

export const REFUSAL_CODES: readonly SelfPunchRefusalCode[] = [
  'SELF_PUNCH_OFF',
  'SELF_PUNCH_BLOCKED',
  'CHANNEL_NOT_ALLOWED',
  'PRIVACY_NOTICE_REQUIRED',
  'POSITION_REQUIRED',
  'INVALID_POSITION',
  'LOW_ACCURACY',
  'STALE_POSITION',
  'MOCKED_POSITION',
  'OUTSIDE_FENCE',
  'NO_PLACE_TODAY',
  'NO_FENCED_LOCATION',
  'DEVICE_NOT_BOUND',
  'DEVICE_BOUND_TO_OTHER',
  'IDEMPOTENCY_KEY_REUSED',
];

export function isRefusalCode(code: unknown): code is SelfPunchRefusalCode {
  return typeof code === 'string' && (REFUSAL_CODES as readonly string[]).includes(code);
}

/**
 * A punch answer that is not a 201, read into one outcome. The 422 body is `SelfPunchRefused`
 * (`{code, message, nearest}`); a refusal code may also come in the standard error format.
 */
export type PunchFailure =
  | { kind: 'refused'; code: SelfPunchRefusalCode; nearest: NearestPunchPlace | null }
  | { kind: 'rateLimited' }
  | { kind: 'network' }
  | { kind: 'unknown' };

export function punchFailureOf(status: number | null, body: unknown): PunchFailure {
  if (status === null || status < 100 || status >= 500) return { kind: 'network' };
  if (status === 429) return { kind: 'rateLimited' };
  const flat = body && typeof body === 'object' ? (body as { code?: unknown; nearest?: unknown }) : null;
  if (flat && isRefusalCode(flat.code)) {
    const nearest = flat.nearest && typeof flat.nearest === 'object' ? (flat.nearest as NearestPunchPlace) : null;
    return { kind: 'refused', code: flat.code, nearest };
  }
  const wrapped = body && typeof body === 'object' ? (body as { error?: { code?: unknown } }).error : undefined;
  if (wrapped && isRefusalCode(wrapped.code)) return { kind: 'refused', code: wrapped.code, nearest: null };
  return { kind: 'unknown' };
}

/** Refusals about the place or the rule: the employee is offered a punch-correction request (never stuck). */
const CORRECTION_CODES: ReadonlySet<SelfPunchRefusalCode> = new Set(['OUTSIDE_FENCE', 'NO_PLACE_TODAY', 'NO_FENCED_LOCATION']);
/** Refusals that end self-punch on this screen: the button goes away (spec ux/18 §2.5). */
const STOP_CODES: ReadonlySet<SelfPunchRefusalCode> = new Set(['SELF_PUNCH_BLOCKED', 'SELF_PUNCH_OFF', 'CHANNEL_NOT_ALLOWED']);
/** Phone-only codes (M1) and the stop codes offer no retry. */
const NO_RETRY_CODES: ReadonlySet<SelfPunchRefusalCode> = new Set([...STOP_CODES, 'DEVICE_NOT_BOUND', 'DEVICE_BOUND_TO_OTHER']);

export const offersCorrection = (code: SelfPunchRefusalCode) => CORRECTION_CODES.has(code);
export const stopsPunching = (code: SelfPunchRefusalCode) => STOP_CODES.has(code);
export const offersRetry = (code: SelfPunchRefusalCode) => !NO_RETRY_CODES.has(code) && code !== 'PRIVACY_NOTICE_REQUIRED';

/** A distance in words: under 1000 m in metres (plural forms), else km with one decimal. Western digits. */
export function distanceWords(metres: number): { key: 'punch.unit.metres' | 'punch.unit.km'; n: string; count?: number } {
  const value = Math.max(0, Math.round(metres));
  if (value < 1000) return { key: 'punch.unit.metres', n: String(value), count: value };
  return { key: 'punch.unit.km', n: (value / 1000).toFixed(1) };
}

/** The last answer the card shows under the button. */
export type PunchResult =
  | { kind: 'done'; punch: SelfPunch }
  | { kind: 'geo'; failure: GeoFailure }
  | { kind: 'later' }
  | { kind: 'failed'; failure: PunchFailure };

/** The four reminders in the order of the day; `mutable`: he may switch it off for himself (the server knows no mute of the others). */
const REMINDERS = [
  { key: 'before_start', mutable: true },
  { key: 'before_late', mutable: false },
  { key: 'before_end', mutable: true },
  { key: 'after_end', mutable: false },
] as const;

export type ReminderLine = { minutes: number } & (
  | { key: keyof PunchReminderMutes; mutable: true; on: boolean }
  | { key: 'before_late' | 'after_end'; mutable: false }
);

/** The reminders the company sends (one it switched off is left out: there is nothing to mute). */
export function reminderLines(reminders: MyPunchReminders): ReminderLine[] {
  return REMINDERS.flatMap((one): ReminderLine[] => {
    const minutes = reminders[`${one.key}_minutes`];
    if (minutes === null) return [];
    return [one.mutable ? { key: one.key, mutable: true, on: !reminders.muted[one.key], minutes } : { key: one.key, mutable: false, minutes }];
  });
}
