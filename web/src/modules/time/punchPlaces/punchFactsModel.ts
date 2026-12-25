import type { Schemas } from '@datropix/api-client';
import { saudiDateOf } from '../timeModel';
import type { PunchRecord } from '../timeTypes';

/**
 * How HR reads the place facts of a punch (T-0242 W3): the verdict, the matched place by name, the distance to the
 * nearest fence, the accuracy and the flags. Never coordinates: those are read one punch at a time through the
 * position endpoint, on demand, by the holder of `time.punch_position.read`.
 */

/** The filters of a punch list: every punch, the ones outside the fence, the ones whose device said "not real". */
export const PUNCH_FILTERS = ['all', 'outside', 'mocked'] as const;
export type PunchFilter = (typeof PUNCH_FILTERS)[number];

export const isSelfPunch = (punch: PunchRecord) => punch.source === 'SELF_WEB' || punch.source === 'SELF_MOBILE';
export const isOutside = (punch: PunchRecord) => punch.verdict === 'OUTSIDE';
export const isMocked = (punch: PunchRecord) => punch.flags.includes('MOCKED_POSITION');

export function matchesPunchFilter(punch: PunchRecord, filter: PunchFilter): boolean {
  if (filter === 'outside') return isOutside(punch);
  if (filter === 'mocked') return isMocked(punch);
  return true;
}

/**
 * Whether the server may keep coordinates for this punch (card §4): only a self-punch that is not plainly inside a
 * fence (outside, low accuracy or a mocked position). Inside punches, hand entries and imports keep none, so they
 * never offer "show position" (the answer would always be "none kept").
 */
export function mayHavePosition(punch: PunchRecord): boolean {
  return isSelfPunch(punch) && (punch.verdict !== 'INSIDE' || punch.flags.length > 0);
}

/** The i18n key (under `punchView.verdict.*`) and values of the place line; `pick` chooses the place name. */
export function placeLine(
  punch: PunchRecord,
  pick: (ar: string, en: string) => string,
): { key: string; values: Record<string, string | number> } {
  if (punch.verdict === 'INSIDE') {
    return punch.location
      ? { key: 'punchView.verdict.INSIDE', values: { place: pick(punch.location.name_ar, punch.location.name_en) } }
      : { key: 'punchView.verdict.INSIDE_UNNAMED', values: {} };
  }
  if (punch.verdict === 'OUTSIDE') {
    return punch.distance_m === null
      ? { key: 'punchView.verdict.OUTSIDE', values: {} }
      : { key: 'punchView.verdict.OUTSIDE_DISTANCE', values: { n: punch.distance_m } };
  }
  return { key: 'punchView.verdict.NOT_CHECKED', values: {} };
}

/** Saudi days with at least one punch outside the fence, oldest first, with their count. */
export function outsideByDay(punches: readonly PunchRecord[]): Array<{ date: string; count: number }> {
  const counts = new Map<string, number>();
  for (const punch of punches) {
    if (!isOutside(punch)) continue;
    const date = saudiDateOf(punch.punched_at);
    counts.set(date, (counts.get(date) ?? 0) + 1);
  }
  return [...counts.entries()].sort(([a], [b]) => (a < b ? -1 : 1)).map(([date, count]) => ({ date, count }));
}

/** A device row HR may release: only the bound one (the server answers 409 NOT_ACTIVE otherwise). */
export const isReleasable = (status: Schemas['DeviceStatus']) => status === 'ACTIVE';

/** Release reason limits (contract `DeviceReleaseInput.reason`: 3–300 characters). */
export const RELEASE_REASON = { min: 3, max: 300 } as const;

/** The client check of a release reason: an i18n key under `punchPlaces.employeeDevices.*`, or null when fine. */
export function releaseReasonError(reason: string): string | null {
  const length = reason.trim().length;
  if (length === 0) return 'reasonError';
  if (length < RELEASE_REASON.min || length > RELEASE_REASON.max) return 'reasonLength';
  return null;
}
