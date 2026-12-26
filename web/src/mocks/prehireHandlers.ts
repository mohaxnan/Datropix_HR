import { http, HttpResponse, type RequestHandler } from 'msw';
import { CATALOGUE, MAX_PAPERS, PAPER_NAME_MAX } from '@/modules/prehire/prehireModel';
import {
  type InviteView,
  PAPER_OWNER_TYPE,
  type PrehireData,
  type PrehireForm,
  type PrehireFormInput,
  type PrehirePaperType,
  type PrehireSection,
  type PrehireSpace,
} from '@/modules/prehire/prehireApi';
import { errorBody } from './employeeFileHandlers';
import type { FilesDb } from './filesHandlers';

/**
 * The pre-hire space (T-0264 S1: `people::prehire`, `routes/prehire.rs`) with the server's rules and refusals in its
 * order. The person's session is `db.me` (the space he joined); `joinSpace` is what accepting the invitation does.
 * Synthetic data only.
 */
export interface PrehireDb {
  form: PrehireForm;
  spaces: Array<{ space: PrehireSpace; data: PrehireData; inviteIds: string[] }>;
  invites: InviteView[];
  /** The space of the signed-in new hire; null = not a pre-hire session (404 on his routes). */
  me: string | null;
  /** Addresses with another open invitation of the company (409 `email` INVITE_OPEN). */
  otherOpen: Set<string>;
  /** The identity service does not answer (503 on invite / resend). */
  identityDown: boolean;
  /** Drafts that exist (404 otherwise). */
  draftIds: () => readonly string[];
  files: FilesDb | null;
  /** Today in Saudi time (birth date in the future). */
  today: string;
  seq: number;
}

/** The notice version the server shows (backend `prehire::PRIVACY_NOTICE_VERSION`). */
export const MOCK_NOTICE_VERSION = 'prehire-2026-12-26';
const DEFAULT_REQUIRED = ['first_name_ar', 'family_name_ar', 'first_name_en', 'family_name_en', 'nationality', 'gender', 'birth_date'];
const MS_48_HOURS = 48 * 3_600_000;
const ME_MEMBERSHIP = '44444444-4444-4444-8444-444444444444';

export function builtInForm(): PrehireForm {
  return {
    fields: CATALOGUE.map(({ code, section }) => ({ code, section, required: DEFAULT_REQUIRED.includes(code) })),
    papers: [],
    built_in: true,
  };
}

export function createPrehireDb(overrides: Partial<PrehireDb> = {}): PrehireDb {
  return {
    form: builtInForm(),
    spaces: [],
    invites: [],
    me: null,
    otherOpen: new Set(),
    identityDown: false,
    draftIds: () => [],
    files: null,
    today: '2026-12-26',
    seq: 0,
    ...overrides,
  };
}

const uuid = (prefix: string, n: number) => `${prefix}-0000-4000-8000-${n.toString(16).padStart(12, '0')}`;
const now = () => new Date().toISOString();
const isLive = (space: PrehireSpace) => space.status === 'OPEN' || space.status === 'SUBMITTED';
const asciiEmail = (raw: string) => {
  const email = raw.trim().toLowerCase();
  return /^[\x21-\x7e]+@[\x21-\x7e]+\.[\x21-\x7e]+$/.test(email) && email.length <= 254 ? email : null;
};

function refuse(status: number, code: string, field: string, reason: string) {
  return errorBody(status, code, [{ field, code: reason }]);
}

/** The paper counts as the files module has them now. */
function present(db: PrehireDb, space: PrehireSpace): PrehireSpace {
  const files = db.files?.files ?? [];
  const papers = space.papers.map((paper) => {
    const states = files.filter(({ record }) => record.owner_type === PAPER_OWNER_TYPE && record.owner_id === paper.id).map(({ record }) => record.status);
    const count = (...which: string[]) => states.filter((state) => which.includes(state)).length;
    return { ...paper, files: { usable: count('CLEAN', 'QUARANTINED'), being_checked: count('QUARANTINED'), refused: count('INFECTED', 'SCAN_FAILED') } };
  });
  return { ...space, papers };
}

function liveOf(db: PrehireDb, draftId: string) {
  return db.spaces.find(({ space }) => space.draft_id === draftId && isLive(space)) ?? null;
}

function newestOf(db: PrehireDb, draftId: string) {
  return [...db.spaces].reverse().find(({ space }) => space.draft_id === draftId) ?? null;
}

function inviteOf(db: PrehireDb, entry: { inviteIds: string[] } | null): InviteView | null {
  const id = entry?.inviteIds.at(-1);
  return db.invites.find((invite) => invite.id === id) ?? null;
}

function sendInvite(db: PrehireDb, entry: { inviteIds: string[] }, email: string): InviteView {
  for (const id of entry.inviteIds) {
    const open = db.invites.find((invite) => invite.id === id && invite.state === 'PENDING');
    if (open) Object.assign(open, { state: 'REVOKED', revoked_at: now() });
  }
  const created = new Date();
  const invite: InviteView = {
    id: uuid('0a640000', ++db.seq),
    kind: 'PREHIRE',
    email,
    role_codes: [],
    state: 'PENDING',
    created_at: created.toISOString(),
    expires_at: new Date(created.getTime() + MS_48_HOURS).toISOString(),
    accepted_at: null,
    revoked_at: null,
    invited_by_membership_id: ME_MEMBERSHIP,
  };
  db.invites.push(invite);
  entry.inviteIds.push(invite.id);
  return invite;
}

/** The fields and papers of the chosen sections, copied from the company's form at the time of the invitation. */
function copyForm(db: PrehireDb, sections: readonly PrehireSection[]) {
  const ordered = (['PERSONAL', 'ADDRESS', 'BANK', 'EMERGENCY_CONTACTS', 'DEPENDANTS', 'EDUCATION', 'PAPERS'] as const).filter((one) => sections.includes(one));
  return {
    sections: ordered,
    fields: db.form.fields.filter((field) => ordered.includes(field.section)),
    papers: ordered.includes('PAPERS')
      ? db.form.papers.map((paper) => ({ id: uuid('0a650000', ++db.seq), ...paper, files: { usable: 0, being_checked: 0, refused: 0 } }))
      : [],
  };
}

/** A space as `invitePrehire` opens it (tests and the demo). */
export function openSpace(db: PrehireDb, draftId: string, email: string, sections: readonly PrehireSection[]) {
  const created = now();
  const entry: PrehireDb['spaces'][number] = {
    space: {
      id: uuid('0a660000', ++db.seq),
      draft_id: draftId,
      employee_id: null,
      status: 'OPEN',
      ...copyForm(db, sections),
      joined: false,
      privacy_notice_version: MOCK_NOTICE_VERSION,
      privacy_accepted_version: null,
      privacy_accepted_at: null,
      submitted_at: null,
      version: 0,
      created_at: created,
      updated_at: created,
    },
    data: {},
    inviteIds: [],
  };
  db.spaces.push(entry);
  sendInvite(db, entry, email);
  return entry;
}

/** What accepting the invitation does: he joins, and his session is this space. */
export function joinSpace(db: PrehireDb, spaceId: string): void {
  const entry = db.spaces.find(({ space }) => space.id === spaceId);
  if (!entry) return;
  entry.space.joined = true;
  const invite = inviteOf(db, entry);
  if (invite) Object.assign(invite, { state: 'ACCEPTED', accepted_at: now() });
  db.me = spaceId;
}

function validForm(input: PrehireFormInput): Array<{ field: string; code: string }> {
  const problems: Array<{ field: string; code: string }> = [];
  if (input.fields.length === 0) problems.push({ field: 'fields', code: 'REQUIRED' });
  const seen = new Set<string>();
  input.fields.forEach((field, index) => {
    if (!CATALOGUE.some(({ code }) => code === field.code)) problems.push({ field: `fields[${index}].code`, code: 'UNKNOWN' });
    else if (seen.has(field.code)) problems.push({ field: `fields[${index}].code`, code: 'DUPLICATE' });
    seen.add(field.code);
  });
  if (input.papers.length > MAX_PAPERS) problems.push({ field: 'papers', code: 'TOO_MANY' });
  input.papers.forEach((paper: PrehirePaperType, index) => {
    for (const name of ['name_ar', 'name_en'] as const) {
      const value = paper[name].trim();
      if (!value) problems.push({ field: `papers[${index}].${name}`, code: 'REQUIRED' });
      else if (value.length > PAPER_NAME_MAX) problems.push({ field: `papers[${index}].${name}`, code: 'TOO_LONG' });
    }
  });
  return problems;
}

const filled = (value: unknown) => value !== null && value !== undefined && !(typeof value === 'string' && value.trim() === '') && !(Array.isArray(value) && value.length === 0);

/** The person's change rules (`own::may_change`), in the server's order. */
function mayChange(entry: { space: PrehireSpace }, version: number) {
  if (entry.space.status !== 'OPEN') return refuse(409, 'CONFLICT', 'space', 'SUBMITTED');
  if (entry.space.privacy_accepted_version !== MOCK_NOTICE_VERSION) return refuse(409, 'CONFLICT', 'privacy', 'NOT_ACCEPTED');
  if (entry.space.version !== version) return refuse(409, 'CONFLICT', 'version', 'CHANGED');
  return null;
}

function checkData(db: PrehireDb, data: PrehireData, codes: readonly string[]): Array<{ field: string; code: string }> {
  const offForm = Object.entries(data)
    .filter(([code, value]) => filled(value) && !codes.includes(code))
    .map(([code]) => ({ field: code, code: 'NOT_ON_FORM' }));
  if (offForm.length > 0) return offForm;
  const problems: Array<{ field: string; code: string }> = [];
  if (data.national_id && !/^1[0-9]{9}$/.test(data.national_id)) problems.push({ field: 'national_id', code: 'INVALID_FORMAT' });
  if (data.iqama_number && !/^2[0-9]{9}$/.test(data.iqama_number)) problems.push({ field: 'iqama_number', code: 'INVALID_FORMAT' });
  if (data.iban && !/^SA[0-9]{22}$/.test(data.iban)) problems.push({ field: 'iban', code: 'INVALID_FORMAT' });
  if (data.birth_date && data.birth_date.gregorian >= db.today) problems.push({ field: 'birth_date', code: 'IN_FUTURE' });
  if ((data.emergency_contacts?.length ?? 0) > 5) problems.push({ field: 'emergency_contacts', code: 'TOO_MANY' });
  data.emergency_contacts?.forEach((contact, index) => {
    if (!/^\+?[0-9]{8,15}$/.test(contact.phone)) problems.push({ field: `emergency_contacts[${index}].phone`, code: 'INVALID_FORMAT' });
  });
  return problems;
}

export function createPrehireHandlers(db: PrehireDb): RequestHandler[] {
  if (db.files) {
    // The person may add or remove while OPEN and after the notice; HR only opens (`papers::PrehirePapers`).
    db.files.modules[PAPER_OWNER_TYPE] = (ownerId, action) => {
      const entry = db.spaces.find(({ space }) => space.papers.some((paper) => paper.id === ownerId));
      if (!entry || !isLive(entry.space)) return { status: 404 };
      if (action === 'open' || action === 'check') return null;
      if (db.me !== entry.space.id) return { status: 403 };
      if (entry.space.status !== 'OPEN') return { status: 409, field: 'space', code: 'SUBMITTED' };
      if (entry.space.privacy_accepted_version !== MOCK_NOTICE_VERSION) return { status: 409, field: 'privacy', code: 'NOT_ACCEPTED' };
      return null;
    };
  }
  const draftKnown = (id: string) => db.draftIds().includes(id);
  const mine = () => db.spaces.find(({ space }) => space.id === db.me && isLive(space)) ?? null;
  const own = (entry: { space: PrehireSpace; data: PrehireData }) => HttpResponse.json({ space: present(db, entry.space), data: entry.data });
  const answer = (entry: { space: PrehireSpace; inviteIds: string[] }, status = 200) =>
    HttpResponse.json({ space: present(db, entry.space), invite: inviteOf(db, entry) }, { status });

  return [
    http.get('*/v1/people/prehire-form', () => HttpResponse.json(db.form)),
    http.put('*/v1/people/prehire-form', async ({ request }) => {
      const input = (await request.json()) as PrehireFormInput;
      const problems = validForm(input);
      if (problems.length > 0) return errorBody(400, 'VALIDATION_FAILED', problems);
      const order = CATALOGUE.map(({ code }) => code as string);
      db.form = {
        fields: [...input.fields]
          .sort((a, b) => order.indexOf(a.code) - order.indexOf(b.code))
          .map((field) => ({ ...field, section: CATALOGUE.find(({ code }) => code === field.code)!.section })),
        papers: input.papers.map((paper) => ({ name_ar: paper.name_ar.trim(), name_en: paper.name_en.trim(), required: paper.required })),
        built_in: false,
      };
      return HttpResponse.json(db.form);
    }),

    http.get('*/v1/people/employee-drafts/:id/prehire', ({ params }) => {
      const id = String(params.id);
      if (!draftKnown(id)) return errorBody(404, 'NOT_FOUND');
      const entry = liveOf(db, id) ?? newestOf(db, id);
      return HttpResponse.json({ space: entry ? present(db, entry.space) : null, invite: inviteOf(db, entry) });
    }),
    http.post('*/v1/people/employee-drafts/:id/prehire/invite', async ({ params, request }) => {
      const id = String(params.id);
      const input = (await request.json()) as { email: string; sections: PrehireSection[] };
      if (input.sections.length === 0) return refuse(400, 'VALIDATION_FAILED', 'sections', 'REQUIRED');
      if (!draftKnown(id)) return errorBody(404, 'NOT_FOUND');
      const live = liveOf(db, id);
      if (live?.space.joined) return refuse(409, 'CONFLICT', 'space', 'ALREADY_JOINED');
      const email = asciiEmail(input.email);
      if (!email) return refuse(400, 'VALIDATION_FAILED', 'email', 'INVALID_EMAIL');
      if (db.otherOpen.has(email)) return refuse(409, 'CONFLICT', 'email', 'INVITE_OPEN');
      if (db.identityDown) return errorBody(503, 'SERVICE_UNAVAILABLE');
      if (live) {
        Object.assign(live.space, copyForm(db, input.sections), { updated_at: now() });
        sendInvite(db, live, email);
        return answer(live, 201);
      }
      return answer(openSpace(db, id, email, input.sections), 201);
    }),
    http.post('*/v1/people/employee-drafts/:id/prehire/resend', ({ params }) => {
      const id = String(params.id);
      if (!draftKnown(id)) return errorBody(404, 'NOT_FOUND');
      const live = liveOf(db, id);
      const last = inviteOf(db, live);
      if (!live || !last) return errorBody(404, 'NOT_FOUND');
      if (last.state === 'ACCEPTED') return refuse(409, 'CONFLICT', 'state', 'INVITE_ACCEPTED');
      if (db.identityDown) return errorBody(503, 'SERVICE_UNAVAILABLE');
      sendInvite(db, live, last.email);
      return answer(live, 201);
    }),
    http.post('*/v1/people/employee-drafts/:id/prehire/cancel', ({ params }) => {
      const id = String(params.id);
      if (!draftKnown(id)) return errorBody(404, 'NOT_FOUND');
      const live = liveOf(db, id);
      if (!live) return errorBody(404, 'NOT_FOUND');
      for (const inviteId of live.inviteIds) {
        const open = db.invites.find((invite) => invite.id === inviteId && invite.state === 'PENDING');
        if (open) Object.assign(open, { state: 'REVOKED', revoked_at: now() });
      }
      Object.assign(live.space, { status: 'CLOSED', updated_at: now() });
      if (db.me === live.space.id) db.me = null;
      return answer(live);
    }),

    http.get('*/v1/prehire/me', () => {
      const entry = mine();
      return entry ? own(entry) : errorBody(404, 'NOT_FOUND');
    }),
    http.post('*/v1/prehire/me/privacy', async ({ request }) => {
      const entry = mine();
      if (!entry) return errorBody(404, 'NOT_FOUND');
      const { version } = (await request.json()) as { version: string };
      if (version !== MOCK_NOTICE_VERSION) return refuse(409, 'CONFLICT', 'version', 'NOTICE_CHANGED');
      Object.assign(entry.space, { privacy_accepted_version: version, privacy_accepted_at: now() });
      return own(entry);
    }),
    http.put('*/v1/prehire/me/submission', async ({ request }) => {
      const entry = mine();
      if (!entry) return errorBody(404, 'NOT_FOUND');
      const { version, data } = (await request.json()) as { version: number; data: PrehireData };
      const no = mayChange(entry, version);
      if (no) return no;
      const problems = checkData(db, data, entry.space.fields.map(({ code }) => code));
      if (problems.length > 0) return errorBody(400, 'VALIDATION_FAILED', problems);
      entry.data = Object.fromEntries(Object.entries(data).filter(([, value]) => filled(value)));
      Object.assign(entry.space, { version: entry.space.version + 1, updated_at: now() });
      return own(entry);
    }),
    http.post('*/v1/prehire/me/submit', async ({ request }) => {
      const entry = mine();
      if (!entry) return errorBody(404, 'NOT_FOUND');
      const { version } = (await request.json()) as { version: number };
      const no = mayChange(entry, version);
      if (no) return no;
      const data = entry.data as Record<string, unknown>;
      const problems = [
        ...entry.space.fields.filter((field) => field.required && !filled(data[field.code])).map((field) => ({ field: field.code, code: 'REQUIRED' })),
        ...present(db, entry.space).papers.flatMap((paper) => {
          if (!paper.required || paper.files.usable - paper.files.being_checked > 0) return [];
          return [{ field: `papers.${paper.id}`, code: paper.files.being_checked > 0 ? 'BEING_CHECKED' : 'REQUIRED' }];
        }),
      ];
      if (problems.length > 0) return errorBody(400, 'VALIDATION_FAILED', problems);
      Object.assign(entry.space, { status: 'SUBMITTED', submitted_at: now(), updated_at: now() });
      return own(entry);
    }),
  ];
}
