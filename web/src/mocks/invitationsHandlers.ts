import type { Schemas } from '@datropix/api-client';
import { getResponse, http, HttpResponse, type RequestHandler } from 'msw';
import { MAX_BULK, type InvitationRow, type InvitationState, STATE_COUNT, unitsBelow } from '@/modules/people/invitations/invitationsModel';
import { errorBody } from './employeeFileHandlers';
import type { PeopleDb } from './peopleData';
import { createPrehireHandlers } from './prehireHandlers';
import { type UsersDb, createUsersHandlers, inviteState } from './usersHandlers';

/**
 * The invitation tracker (T-0264 S4) with the server's rules (`people::invitations`, `routes/invitations.rs`): the live drafts,
 * then the active employees by code; a row is found by the newest invitation to its work e-mail or of its pre-hire space.
 * Each row of a bulk action goes through the mock of the route for one invitation, as on the server.
 */
export interface InvitationsDb {
  people: PeopleDb;
  users: UsersDb;
  /** The reader: may he enter employees (drafts), and does he see only some employees? */
  writes: boolean;
  limited: boolean;
}

type Row = { row: InvitationRow; inviteId: string | null };
type Step = { code: string } | { path: string; body?: unknown };
type Action = 'send' | 'resend' | 'cancel';

const standing = (state: InvitationState) => (state === 'WAITING' ? 'PENDING' : state === 'NEVER_INVITED' ? 'REVOKED' : state) as Schemas['InvitationStanding'];
const unitFields = (db: PeopleDb, id: string | null) => {
  const unit = db.orgUnits.find((one) => one.id === id);
  return { org_unit_id: unit?.id ?? null, org_unit_name_ar: unit?.name_ar ?? null, org_unit_name_en: unit?.name_en ?? null };
};

function draftRows({ people, writes }: InvitationsDb): Row[] {
  if (!writes) return [];
  const short = (...parts: Array<string | null | undefined>) => parts.filter((part) => part?.trim()).join(' ') || null;
  return [...people.drafts.drafts]
    .sort((a, b) => b.updated_at.localeCompare(a.updated_at))
    .map(({ id, data }) => {
      const live = people.prehire?.spaces.find(({ space }) => space.draft_id === id && ['OPEN', 'SUBMITTED'].includes(space.status));
      const invite = people.prehire?.invites.find((one) => one.id === live?.inviteIds.at(-1)) ?? null;
      const expired = invite?.state === 'PENDING' && Date.parse(invite.expires_at) <= Date.now();
      const state: InvitationState = live?.space.joined ? 'ACCEPTED' : !invite || invite.state === 'REVOKED' ? 'NEVER_INVITED' : expired || invite.state === 'EXPIRED' ? 'EXPIRED' : 'WAITING';
      return {
        inviteId: invite?.id ?? null,
        row: {
          subject: 'DRAFT',
          id,
          employee_code: data.employee_code || null,
          name_ar: short(data.first_name_ar, data.family_name_ar),
          name_en: short(data.first_name_en, data.family_name_en),
          ...unitFields(people, data.org_unit_id ?? null),
          work_location_id: null,
          work_location_name_ar: null,
          work_location_name_en: null,
          state,
          linked: live?.space.joined ?? false,
          invite: invite ? { id: invite.id, kind: 'PREHIRE', standing: standing(state), sent_at: invite.created_at, expires_at: invite.expires_at } : null,
          work_email: null,
          has_personal_email: false,
        },
      };
    });
}

function employeeRows({ people, users }: InvitationsDb): Row[] {
  return people.employees
    .filter((employee) => employee.status === 'ACTIVE')
    .sort((a, b) => a.employee_code.localeCompare(b.employee_code))
    .map((employee) => {
      const email = people.file.contacts.get(employee.id)?.work_email ?? null;
      // Newest first.
      const invite = email ? (users.invites.find((one) => one.email === email) ?? null) : null;
      const stands = invite ? inviteState(invite, users.now()) : null;
      const linked = people.memberships.has(employee.id);
      const place = people.job.locations.find((one) => one.id === people.job.places.get(employee.id));
      return {
        inviteId: invite?.id ?? null,
        row: {
          subject: 'EMPLOYEE',
          id: employee.id,
          employee_code: employee.employee_code,
          name_ar: employee.full_name_ar,
          name_en: employee.full_name_en,
          ...unitFields(people, employee.org_unit_id),
          work_location_id: place?.id ?? null,
          work_location_name_ar: place?.name_ar ?? null,
          work_location_name_en: place?.name_en ?? null,
          state: linked || stands === 'ACCEPTED' ? 'ACCEPTED' : stands === 'PENDING' ? 'WAITING' : stands === 'EXPIRED' ? 'EXPIRED' : 'NEVER_INVITED',
          linked,
          invite: invite && stands ? { id: invite.id, kind: 'MEMBER', standing: stands, sent_at: invite.created_at, expires_at: invite.expires_at } : null,
          work_email: email,
          has_personal_email: Boolean(people.file.homes.get(employee.id)?.personal_email),
        },
      };
    });
}

/** `step_of`: what an action does with a row, or why it leaves it. */
function stepOf(action: Action, found: Row | undefined, roleCodes: readonly string[]): Step {
  if (!found) return { code: 'NOT_FOUND' };
  const { row, inviteId } = found;
  const open = row.state === 'WAITING' || row.state === 'EXPIRED';
  if (row.state === 'ACCEPTED') return { code: 'ALREADY_ACCEPTED' };
  if (row.subject === 'DRAFT') {
    if (action === 'send') return { code: 'PREHIRE_FROM_DRAFT' };
    if (action === 'resend' ? !inviteId : !open) return { code: 'NOT_INVITED' };
    return { path: `/v1/people/employee-drafts/${row.id}/prehire/${action}` };
  }
  if (action !== 'send') return open && inviteId ? { path: `/v1/access/invites/${inviteId}/${action === 'resend' ? 'resend' : 'revoke'}` } : { code: 'NOT_INVITED' };
  if (row.state === 'WAITING') return { code: 'ALREADY_WAITING' };
  if (!row.work_email) return { code: 'NO_WORK_EMAIL' };
  return { path: '/v1/access/invites', body: { email: row.work_email, role_codes: roleCodes } };
}

export function createInvitationsHandlers(db: InvitationsDb): RequestHandler[] {
  const everybody = () => [...draftRows(db), ...employeeRows(db)];
  const inFilter = (url: URL) => {
    const unit = url.searchParams.get('org_unit_id');
    const place = url.searchParams.get('work_location_id');
    const units = unit ? unitsBelow(db.people.orgUnits, [unit]) : null;
    return everybody().filter(({ row }) => (!units || (row.org_unit_id !== null && units.has(row.org_unit_id))) && (!place || row.work_location_id === place));
  };
  const routes = () => [...createUsersHandlers(db.users), ...(db.people.prehire ? createPrehireHandlers(db.people.prehire) : [])];

  async function bulk(action: Action, request: Request) {
    if (!db.users.reader.assign && !db.writes) return errorBody(403, 'FORBIDDEN');
    const body = (await request.json()) as Schemas['InvitationSendInput'];
    const ids = [...new Set(body.ids)];
    if (ids.length === 0 || ids.length > MAX_BULK) return errorBody(400, 'VALIDATION_FAILED', [{ field: 'ids', code: 'COUNT_OUT_OF_RANGE' }]);
    const rows = everybody();
    const results: Schemas['InvitationResult'][] = [];
    for (const id of ids) {
      const step = stepOf(action, rows.find(({ row }) => row.id === id), body.role_codes ?? []);
      if ('code' in step) {
        results.push({ id, outcome: 'SKIPPED', code: step.code });
        continue;
      }
      const answer = await getResponse(routes(), new Request(`http://api.test${step.path}`, { method: 'POST', body: JSON.stringify(step.body ?? {}) }));
      if (answer?.ok) results.push({ id, outcome: 'DONE', code: null });
      else {
        const detail = answer?.status === 403 ? 'FORBIDDEN' : answer?.status === 503 ? 'DELIVERY_FAILED' : ((await answer?.json()) as Schemas['ErrorResponse'] | undefined)?.error.details[0]?.code;
        results.push({ id, outcome: 'FAILED', code: detail ?? 'FAILED' });
      }
    }
    const count = (outcome: Schemas['InvitationOutcome']) => results.filter((one) => one.outcome === outcome).length;
    return HttpResponse.json({ results, done: count('DONE'), skipped: count('SKIPPED'), failed: count('FAILED') } satisfies Schemas['InvitationBulkResult']);
  }

  return [
    http.get('*/v1/people/invitations', ({ request }) => {
      const url = new URL(request.url);
      const state = url.searchParams.get('state');
      const found = inFilter(url).filter(({ row }) => (state ? row.state === state : row.state !== 'ACCEPTED'));
      const limit = Number(url.searchParams.get('limit') ?? 50);
      const start = Number(url.searchParams.get('cursor') ?? 0);
      const more = start + limit < found.length;
      return HttpResponse.json({
        items: found.slice(start, start + limit).map(({ row }) => row),
        page: { has_more: more, next_cursor: more ? String(start + limit) : null },
        limited: db.limited,
      } satisfies Schemas['InvitationPage']);
    }),
    http.get('*/v1/people/invitations/counts', ({ request }) => {
      const counts: Schemas['InvitationCounts'] = { never_invited: 0, waiting: 0, accepted: 0, expired: 0, limited: db.limited };
      for (const { row } of inFilter(new URL(request.url))) counts[STATE_COUNT[row.state]] += 1;
      return HttpResponse.json(counts);
    }),
    http.post('*/v1/people/invitations/send', ({ request }) => bulk('send', request)),
    http.post('*/v1/people/invitations/resend', ({ request }) => bulk('resend', request)),
    http.post('*/v1/people/invitations/cancel', ({ request }) => bulk('cancel', request)),
  ];
}

/**
 * Every state for the demo and the tests, by employee number in the list: 9 waits, 13 ran out, 14 was cancelled, 15 and 19 were
 * never invited, 20 has no work e-mail. The others have a user.
 */
export function seedInvitations({ people, users }: Pick<InvitationsDb, 'people' | 'users'>): void {
  const hours = (n: number) => new Date(users.now().getTime() + n * 3_600_000).toISOString();
  people.employees.forEach((employee, i) => {
    const contact = people.file.contacts.get(employee.id);
    people.file.contacts.set(employee.id, {
      work_phone: null,
      work_phone_extension: null,
      ...contact,
      work_email: i === 20 ? null : (contact?.work_email ?? `${employee.employee_code.toLowerCase()}@example.test`),
    });
    if (![9, 13, 14, 15, 19, 20].includes(i)) {
      if (!people.memberships.has(employee.id)) people.memberships.set(employee.id, `0a200000-0000-4000-8000-${String(900 + i).padStart(12, '0')}`);
      return;
    }
    people.memberships.delete(employee.id);
    const sent = { 9: -6, 13: -90, 14: -30 }[i];
    if (sent === undefined) return;
    users.invites.push({
      id: `0e960000-0000-4000-8000-${String(100 + i).padStart(12, '0')}`,
      email: people.file.contacts.get(employee.id)!.work_email!,
      role_codes: ['employee'],
      kind: 'MEMBER',
      created_at: hours(sent),
      expires_at: hours(sent + 48),
      accepted_at: null,
      revoked_at: i === 14 ? hours(-20) : null,
      invited_by_membership_id: users.me,
    });
  });
}
