import type { Schemas } from '@datropix/api-client';
import { normalize } from '@/modules/settings/settingsSearch';

/** The invitation tracker (T-0264 S4): who was invited to sign in, and where that stands. */
export type InvitationRow = Schemas['InvitationRow'];
export type InvitationState = Schemas['InvitationState'];
export type InvitationCounts = Schemas['InvitationCounts'];
export type InvitationResult = Schemas['InvitationResult'];

/** The states in the order of the counters. */
export const STATES = ['ACCEPTED', 'WAITING', 'EXPIRED', 'NEVER_INVITED'] as const satisfies readonly InvitationState[];

export const STATE_COUNT: Record<InvitationState, 'accepted' | 'waiting' | 'expired' | 'never_invited'> = {
  ACCEPTED: 'accepted',
  WAITING: 'waiting',
  EXPIRED: 'expired',
  NEVER_INVITED: 'never_invited',
};

/** The most rows one bulk call takes (`people::invitations::MAX_BULK`). */
export const MAX_BULK = 100;
/** The role everybody gets for his own pages; ready in every company. */
export const BASIC_ROLE = 'employee';

export interface InvitationFilters {
  /** '' = everybody. */
  state: InvitationState | '';
  org_unit_id: string;
  work_location_id: string;
  q: string;
}

export const NO_FILTERS: InvitationFilters = { state: '', org_unit_id: '', work_location_id: '', q: '' };
const UUID = /^[0-9a-f-]{36}$/i;

export function filtersFromUrl(search: string): InvitationFilters {
  const params = new URLSearchParams(search);
  const id = (name: string) => (UUID.test(params.get(name) ?? '') ? params.get(name)! : '');
  return {
    state: STATES.find((state) => state === params.get('state')) ?? '',
    org_unit_id: id('org_unit_id'),
    work_location_id: id('work_location_id'),
    q: params.get('q')?.trim() ?? '',
  };
}

export function filtersToUrl(filters: InvitationFilters): string {
  const text = new URLSearchParams(Object.entries(filters).filter(([, value]) => value !== '')).toString();
  return text ? `?${text}` : '';
}

/** How many filters of the panel are set (the search box stands beside it). */
export const panelCount = ({ state, org_unit_id, work_location_id }: InvitationFilters) =>
  [state, org_unit_id, work_location_id].filter(Boolean).length;

/** Everybody the filters find without the search; the server counts do not know the search. */
export const totalOf = (counts: InvitationCounts, state: InvitationState | '') =>
  state ? counts[STATE_COUNT[state]] : STATES.reduce((sum, one) => sum + counts[STATE_COUNT[one]], 0);

/** What the caller may do; each row is checked by the server again. */
export interface InvitationRights {
  /** `platform.role.assign`: company invitations of employees. */
  members: boolean;
  /** `people.employee.write`: the pre-hire invitations of drafts. */
  drafts: boolean;
}

const mine = (row: InvitationRow, rights: InvitationRights) => (row.subject === 'EMPLOYEE' ? rights.members : rights.drafts);

/** A first or a new invitation, with roles. A draft is invited from its own page. */
export const canSend = (row: InvitationRow, rights: InvitationRights) =>
  row.subject === 'EMPLOYEE' && mine(row, rights) && (row.state === 'NEVER_INVITED' || row.state === 'EXPIRED') && row.work_email !== null;

/** A new link to the same address with the same roles. */
export const canResend = (row: InvitationRow, rights: InvitationRights) =>
  mine(row, rights) && row.invite !== null && (row.subject === 'DRAFT' ? row.state !== 'ACCEPTED' : row.state === 'WAITING' || row.state === 'EXPIRED');

export const canCancel = (row: InvitationRow, rights: InvitationRights) =>
  mine(row, rights) && row.invite !== null && (row.state === 'WAITING' || row.state === 'EXPIRED');

/** First invitations go through the invite dialog; who ran out is sent again, which needs no roles. */
export const offersSend = (row: InvitationRow, rights: InvitationRights) => row.state === 'NEVER_INVITED' && canSend(row, rights);

export const canChoose = (row: InvitationRow, rights: InvitationRights) =>
  offersSend(row, rights) || canResend(row, rights) || canCancel(row, rights);

/** Every word of the search stands in the names, the number or the work e-mail. */
export function matchesSearch(row: InvitationRow, q: string): boolean {
  const words = normalize(q).split(' ').filter(Boolean);
  const text = normalize([row.name_ar, row.name_en, row.employee_code, row.work_email].filter(Boolean).join(' '));
  return words.every((word) => text.includes(word));
}

/** The unit and every unit below it. */
export function unitsBelow(units: ReadonlyArray<{ id: string; parent_id: string | null }>, chosen: Iterable<string>): Set<string> {
  const found = new Set(chosen);
  for (let size = -1; size !== found.size; ) {
    size = found.size;
    for (const unit of units) if (unit.parent_id && found.has(unit.parent_id)) found.add(unit.id);
  }
  return found;
}

/** The reasons the server gives for a row that was left or refused; each has a sentence. */
export const REASONS = [
  'NOT_FOUND',
  'ALREADY_ACCEPTED',
  'ALREADY_WAITING',
  'ALREADY_JOINED',
  'NOT_INVITED',
  'NO_WORK_EMAIL',
  'PREHIRE_FROM_DRAFT',
  'FORBIDDEN',
  'DELIVERY_FAILED',
  'INVITE_OPEN',
  'INVITE_ACCEPTED',
  'INVITE_REVOKED',
  'UNKNOWN_ROLE',
  'INVALID_EMAIL',
] as const;

export const reasonKey = (code: string | null) => REASONS.find((reason) => reason === code) ?? 'OTHER';
